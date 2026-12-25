//! Which MCP server config values are literal, and what a config says about
//! the environment variables its values refer to.
//!
//! A literal value is one that would put its own text into an agent's config
//! file. Sync never writes one: it writes a stub that names the server, and
//! Automatic adds the values when the agent starts the server
//! (`mcp_run` for local servers, `proxy` for remote ones). Every place that
//! asks "is this value literal" asks here, so the file writer, the at-rest
//! encryption, the discovery filter and the problem check always agree.
//!
//! Everything in this module is pure.

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use crate::agent::{parse_header_value, HeaderValuePart};
use crate::core::mcp_value_fields::{misplaced_value_field, use_standard_value_fields};

/// Where a config value sits. Headers have one extra form that is not
/// literal: an auth scheme followed by a reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ValueField {
    Env,
    Header,
}

/// The auth schemes that may stand before a reference in a header without
/// making it literal, in lower case. The list is closed on purpose. A word
/// that is not on it may be part of a secret, so the value counts as literal.
const AUTH_SCHEMES: [&str; 7] = ["basic", "bearer", "digest", "token", "apikey", "api-key", "dpop"];

/// Whether `value` holds text of its own, not only a pointer to the
/// environment. These are not literal:
///
/// - an empty value, the "inherit from the environment" marker;
/// - a value that is one `${NAME}` reference and nothing else;
/// - a header that is an auth scheme and one reference, as `Bearer ${TOKEN}`.
///
/// Everything else is literal, a mixed value such as
/// `postgres://user:password@${HOST}` included. The key is never consulted:
/// a guess from its name would miss secrets under unusual names.
pub(crate) fn is_literal(value: &str, field: ValueField) -> bool {
    match parse_header_value(value).as_slice() {
        [] | [HeaderValuePart::EnvReference(_)] => false,
        [HeaderValuePart::Literal(scheme), HeaderValuePart::EnvReference(_)] => {
            !(field == ValueField::Header && is_auth_scheme(scheme))
        }
        _ => true,
    }
}

/// Whether `text` is one known auth scheme followed by spaces.
fn is_auth_scheme(text: &str) -> bool {
    let word = text.trim_end_matches(' ');
    word.len() < text.len() && AUTH_SCHEMES.contains(&word.to_ascii_lowercase().as_str())
}

/// [`is_literal`] for a JSON value. A number or a boolean has no reference
/// form, so it is literal. `null` holds nothing.
pub(crate) fn is_literal_json(value: &Value, field: ValueField) -> bool {
    match value {
        Value::Null => false,
        Value::String(text) => is_literal(text, field),
        Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => true,
    }
}

/// Whether the server's config holds any literal `env` or header value, under
/// any field name in [`use_standard_value_fields`]. The values must be
/// decrypted.
pub(crate) fn has_literal_value(config: &Value) -> bool {
    any_value(config, is_literal_json)
}

/// Whether `matches` accepts any `env` or header value of `config`. Values
/// Automatic cannot place always count.
fn any_value(config: &Value, matches: impl Fn(&Value, ValueField) -> bool) -> bool {
    let mut config = config.clone();
    use_standard_value_fields(&mut config);
    misplaced_value_field(&config).is_some()
        || [("env", ValueField::Env), ("headers", ValueField::Header)]
            .into_iter()
            .any(|(key, field)| entries(&config, key).any(|(_, value)| matches(value, field)))
}

/// Whether an entry read back from an agent's config file still holds a value
/// that sync would now keep out of it. Unlike [`has_literal_value`], this
/// knows the placeholders agents write for an inherited variable, such as
/// Cursor's `${env:NAME}`, and does not count them.
pub(crate) fn holds_value_in_agent_file(entry: &Value) -> bool {
    any_value(entry, |value, field| match value.as_str() {
        Some(text) if is_literal(text, field) => match pieces(text).as_slice() {
            [Piece::Reference { default, .. }] => default.is_some_and(|text| !text.is_empty()),
            [Piece::Text(scheme), Piece::Reference { default: None, .. }] => {
                !(field == ValueField::Header && is_auth_scheme(scheme))
            }
            _ => true,
        },
        Some(_) => false,
        None => !value.is_null(),
    })
}

/// The address of a remote server. Other tools call the field `serverUrl` or
/// `httpUrl`, and an imported config can still have one of those.
pub(crate) fn remote_url(config: &Value) -> Option<&str> {
    ["url", "serverUrl", "httpUrl"]
        .into_iter()
        .filter_map(|key| config.get(key).and_then(Value::as_str))
        .find(|url| !url.trim().is_empty())
}

/// Whether the server is reached over the network. The declared type
/// decides. A config with no type is remote when it has a URL and no
/// command.
pub(crate) fn is_remote_server(config: &Value) -> bool {
    match config.get("type").and_then(Value::as_str).map(str::trim) {
        Some("stdio" | "local") => false,
        Some(kind) if !kind.is_empty() => true,
        _ => {
            let command = config.get("command").and_then(Value::as_str).unwrap_or_default();
            command.trim().is_empty() && remote_url(config).is_some()
        }
    }
}

// ── References ───────────────────────────────────────────────────────────────

/// One piece of a value the runner or the proxy fills in.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece<'a> {
    Text(&'a str),
    /// A reference: its name, its default when it has one, and its own text.
    Reference { name: &'a str, default: Option<&'a str>, written: &'a str },
}

/// Split `value` into text and references. Agents that read the file expanded
/// these forms themselves, so a value that moves behind a stub must still
/// have them filled in: `${NAME}`, `${NAME:-default}` (Claude Code),
/// `${env:NAME}` (Cursor and VS Code) and `{env:NAME}` (OpenCode).
fn pieces(value: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut text_start = 0;
    let mut at = 0;
    while let Some(found) = value[at..].find('{') {
        let brace = at + found;
        let dollar = value[..brace].ends_with('$');
        let start = if dollar { brace - 1 } else { brace };
        match reference_at(&value[brace..], dollar) {
            Some((name, default, len)) => {
                if text_start < start {
                    out.push(Piece::Text(&value[text_start..start]));
                }
                let end = brace + len;
                out.push(Piece::Reference { name, default, written: &value[start..end] });
                text_start = end;
                at = end;
            }
            None => at = brace + 1,
        }
    }
    if text_start < value.len() {
        out.push(Piece::Text(&value[text_start..]));
    }
    out
}

/// The reference whose `{` starts `text`: its name, default and length with
/// the closing brace. Without a `$` before it only `{env:NAME}` counts, as
/// plain braces are common in JSON values.
fn reference_at(text: &str, dollar: bool) -> Option<(&str, Option<&str>, usize)> {
    let inner = &text[1..];
    let (body, prefix) = match inner.strip_prefix("env:") {
        Some(body) => (body, 1 + "env:".len()),
        None if dollar => (inner, 1),
        None => return None,
    };
    let name_len = body
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(body.len());
    let name = &body[..name_len];
    if !crate::agent::is_env_variable_name(name) {
        return None;
    }
    let rest = &body[name_len..];
    if rest.starts_with('}') {
        return Some((name, None, prefix + name_len + 1));
    }
    let default = rest.strip_prefix(":-").filter(|_| dollar)?;
    let end = default.find('}')?;
    Some((name, Some(&default[..end]), prefix + name_len + 2 + end + 1))
}

/// A value with its references filled in.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Filled {
    /// Every reference had a value or a default.
    Complete(String),
    /// Some names are not set. `text` keeps their references as written.
    Partial { text: String, unset: Vec<String> },
    /// The value is one reference and nothing else, and it is not set. The
    /// setting it stands for is then not set either.
    Unset(String),
}

/// `value` with each reference replaced through `lookup`. As in a shell, the
/// default in `${NAME:-default}` also stands in for an empty value: some
/// agents forward a variable that is not set as an empty one.
pub(crate) fn fill_references(value: &str, lookup: &dyn Fn(&str) -> Option<String>) -> Filled {
    let parts = pieces(value);
    let whole = parts.len() == 1;
    let mut text = String::new();
    let mut unset = Vec::new();
    for part in parts {
        match part {
            Piece::Text(literal) => text.push_str(literal),
            Piece::Reference { name, default, written } => {
                let found = lookup(name).filter(|value| default.is_none() || !value.is_empty());
                match found.or_else(|| default.map(str::to_string)) {
                    Some(filled) => text.push_str(&filled),
                    None if whole => return Filled::Unset(name.to_string()),
                    None => {
                        text.push_str(written);
                        unset.push(name.to_string());
                    }
                }
            }
        }
    }
    if unset.is_empty() {
        Filled::Complete(text)
    } else {
        Filled::Partial { text, unset }
    }
}

/// A JSON string, number or boolean as text.
pub(crate) fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

/// The value the config's own `env` gives `name`. An empty value inherits
/// from the environment, so it is none.
fn own_value(config: &Value, name: &str) -> Option<String> {
    config.get("env")?.get(name).and_then(scalar_text).filter(|own| !own.is_empty())
}

/// `text`, an argument of `config`, with its references filled from the
/// agent's `environment`.
///
/// A reference to a name the config's own `env` gives a value stays as it is
/// written, default included. Every account can read a command line, so a
/// stored value must not be put there. The server has the name in its
/// environment, where a tool such as `mcp-remote` looks it up itself.
pub(crate) fn fill_argument(
    config: &Value,
    text: &str,
    environment: &dyn Fn(&str) -> Option<String>,
) -> Filled {
    fill_except(text, environment, &|name| own_value(config, name).is_some())
}

/// `text`, the command of `config`, filled as [`fill_argument`] does, except
/// that an own value which is itself only a reference is followed. Nothing
/// looks the name up later for a command, so leaving it would stop the server
/// from starting. Such a value is the agent's, not a stored one.
pub(crate) fn fill_command(
    config: &Value,
    text: &str,
    environment: &dyn Fn(&str) -> Option<String>,
) -> Filled {
    fill_except(text, &|name| value_for_reference(config, name, environment), &|name| {
        own_value(config, name).is_some_and(|own| is_literal(&own, ValueField::Env))
    })
}

/// `text` with its references filled by `lookup`. A reference to a name that
/// `keep` accepts stays as written.
fn fill_except(
    text: &str,
    lookup: &dyn Fn(&str) -> Option<String>,
    keep: &dyn Fn(&str) -> bool,
) -> Filled {
    let mut filled = String::new();
    let mut unset = Vec::new();
    for piece in pieces(text) {
        match piece {
            Piece::Text(literal) => filled.push_str(literal),
            Piece::Reference { name, written, .. } if keep(name) => filled.push_str(written),
            Piece::Reference { name, written, .. } => match fill_references(written, lookup) {
                Filled::Complete(value) => filled.push_str(&value),
                Filled::Partial { .. } | Filled::Unset(_) => {
                    unset.push(name.to_string());
                    filled.push_str(written);
                }
            },
        }
    }
    if unset.is_empty() {
        Filled::Complete(filled)
    } else {
        Filled::Partial { text: filled, unset }
    }
}

/// The value of `${name}` in a field of `config`: the config's own `env`
/// value first, then the agent's environment. The own value may be one more
/// reference into the environment.
pub(crate) fn value_for_reference(
    config: &Value,
    name: &str,
    environment: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    let Some(own) = own_value(config, name) else {
        return environment(name);
    };
    match fill_references(&own, environment) {
        Filled::Complete(value) => Some(value),
        Filled::Partial { .. } | Filled::Unset(_) => None,
    }
}

/// The URL of a remote server with its references filled in.
///
/// The agent's environment comes from a stub any repository can commit, and
/// the server's keys go wherever this URL points. So only the config's own
/// `env` may fill a reference in the scheme, user name, password, host or
/// port. After them the environment may fill one too, and the result must
/// still point at the same place.
///
/// An error says what is wrong and names variables, never values.
pub(crate) fn fill_url(config: &Value, environment: &dyn Fn(&str) -> Option<String>) -> Result<reqwest::Url, String> {
    let template = remote_url(config).ok_or("it has no URL")?.trim();
    let mut url = String::new();
    // The same URL without anything the environment gave.
    let mut own_url = String::new();
    let mut unset = Vec::new();
    for piece in pieces(template) {
        let (name, default) = match piece {
            Piece::Text(text) => {
                url.push_str(text);
                own_url.push_str(text);
                continue;
            }
            Piece::Reference { name, default, .. } => (name, default),
        };
        let own = own_value(config, name).filter(|own| referenced_names(own).next().is_none());
        if let Some(own) = own {
            url.push_str(&own);
            own_url.push_str(&own);
        } else if !is_past_the_origin(&own_url) {
            return Err(format!(
                "its URL needs ${{{name}}} to say which server it is. Set {name} in the server's environment \
                 variables in Automatic. A value from the agent's environment is not used, because it could send \
                 the server's keys to another address"
            ));
        } else {
            let found = value_for_reference(config, name, environment)
                .filter(|value| default.is_none() || !value.is_empty())
                .or_else(|| default.map(str::to_string));
            match found {
                Some(value) => url.push_str(&value),
                None => unset.push(name.to_string()),
            }
            own_url.push('x');
        }
    }
    if !unset.is_empty() {
        return Err(format!("its URL uses variables that are not set: {}", unset.join(", ")));
    }
    let parse = |text: &str| reqwest::Url::parse(text).map_err(|e| format!("its URL is not valid: {}", e));
    let (url, own_url) = (parse(&url)?, parse(&own_url)?);
    let place = |url: &reqwest::Url| (url.origin(), url.username().to_string(), url.password().map(str::to_string));
    if place(&url) != place(&own_url) {
        return Err("a value from the agent's environment would change which address its URL points to".into());
    }
    Ok(url)
}

/// Whether `url` already holds a whole scheme, host and port, so nothing
/// added to it can change them. A URL parser skips extra slashes before the
/// host, so they do not end it.
fn is_past_the_origin(url: &str) -> bool {
    url.split_once("://").is_some_and(|(_, rest)| rest.trim_start_matches(['/', '\\']).contains(['/', '\\', '?', '#']))
}

/// The names `value` refers to.
fn referenced_names(value: &str) -> impl Iterator<Item = String> + '_ {
    pieces(value).into_iter().filter_map(|piece| match piece {
        Piece::Reference { name, .. } => Some(name.to_string()),
        Piece::Text(_) => None,
    })
}

/// Whether `value` is the placeholder an agent writes for the variable
/// `name`, left unexpanded. Agents pass it through when the variable is not
/// set, so it means "not set" and never the variable's value.
pub(crate) fn is_unexpanded_placeholder(name: &str, value: &str) -> bool {
    matches!(
        pieces(value).as_slice(),
        [Piece::Reference { name: referenced, default: None, .. }] if *referenced == name
    )
}

/// The variables an agent must forward to the stub of a local server: the
/// ones the server inherits, and the ones its command, arguments, working
/// folder and env values refer to. A name the config's own `env` gives a value
/// is not one of them, because the runner never asks the environment for it.
pub(crate) fn forwarded_names_for_run(config: &Value) -> BTreeSet<String> {
    let args = config.get("args").and_then(Value::as_array).into_iter().flatten();
    let mut names: BTreeSet<String> = ["command", "cwd"]
        .into_iter()
        .filter_map(|key| config.get(key))
        .chain(args)
        .filter_map(Value::as_str)
        .flat_map(referenced_names)
        .filter(|name| own_value(config, name).is_none())
        .collect();
    for (key, value) in entries(config, "env") {
        match value.as_str() {
            Some("") => {
                names.insert(key.clone());
            }
            Some(text) => names.extend(referenced_names(text)),
            None => {}
        }
    }
    names
}

/// The variables an agent must forward to the stub of a remote server: the
/// ones its URL and headers refer to, less those the config's own `env` gives a
/// value. An `env` value that is a reference itself is followed one step.
pub(crate) fn forwarded_names_for_proxy(config: &Value) -> BTreeSet<String> {
    let headers = entries(config, "headers").filter_map(|(_, value)| value.as_str());
    let mut names = BTreeSet::new();
    for name in headers.chain(remote_url(config)).flat_map(referenced_names) {
        match own_value(config, &name) {
            None => {
                names.insert(name);
            }
            Some(own) => names.extend(referenced_names(&own)),
        }
    }
    names
}

fn entries<'a>(config: &'a Value, key: &str) -> impl Iterator<Item = (&'a String, &'a Value)> {
    config.get(key).and_then(Value::as_object).into_iter().flat_map(Map::iter)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_empty_whole_references_and_schemes_are_not_literal() {
        for (value, env, header) in [
            ("", false, false),
            ("${TOKEN}", false, false),
            ("Bearer ${TOKEN}", true, false),
            ("bearer  ${TOKEN}", true, false),
            ("Basic ${TOKEN}", true, false),
            ("sekrit ${TOKEN}", true, true),
            ("Bearer${TOKEN}", true, true),
            ("Bearer abc", true, true),
            ("Bearer ${A}${B}", true, true),
            ("${A}${B}", true, true),
            ("${TOKEN} ", true, true),
            (" ", true, true),
            ("postgres://u:pw@${HOST}", true, true),
            ("${workspaceFolder}", true, true),
            ("${env:TOKEN}", true, true),
            ("${TOKEN:-fallback}", true, true),
            ("plain", true, true),
        ] {
            assert_eq!(is_literal(value, ValueField::Env), env, "env {value:?}");
            assert_eq!(is_literal(value, ValueField::Header), header, "header {value:?}");
        }
    }

    #[test]
    fn a_config_has_a_literal_value_in_env_or_headers() {
        for (config, expected) in [
            (json!({"command": "npx"}), false),
            (json!({"env": {"A": ""}, "headers": {"X": "Bearer ${T}"}}), false),
            (json!({"env": {"A": null}}), false),
            (json!({"env": {"A": "", "B": "x"}}), true),
            (json!({"env": {"PORT": 8080}}), true),
            (json!({"env": {"DEBUG": true}}), true),
            (json!({"headers": {"X-Key": "x"}}), true),
            (json!({"http_headers": {"X-Key": "x"}}), true),
            (json!({"environment": {"A": "x"}}), true),
            (json!({"environment": {"A": "${A}"}}), false),
            (json!({"environment": ["A=x"]}), true),
            (json!({"requestInit": {"headers": {"X-Key": "x"}}}), true),
            (json!({"bearer_token": "x"}), true),
            (json!({"bearer_token": "${T}"}), false),
        ] {
            assert_eq!(has_literal_value(&config), expected, "{config}");
        }
    }

    #[test]
    fn agent_placeholders_are_not_values() {
        for (entry, expected) in [
            (json!({"command": "npx"}), false),
            (json!({"env": {"A": "", "B": "${B}", "C": "${env:C}", "D": "{env:D}"}}), false),
            (json!({"headers": {"Authorization": "Bearer ${env:T}", "X": "{env:X}"}}), false),
            (json!({"env": {"A": "${A:-}"}}), false),
            (json!({"env": {"A": "${A:-fallback}"}}), true),
            (json!({"env": {"A": "Bearer ${T}"}}), true),
            (json!({"env": {"A": "key"}}), true),
            (json!({"env": {"PORT": 1}}), true),
            (json!({"headers": {"X-Key": "key"}}), true),
            (json!({"http_headers": {"X-Key": "key"}}), true),
            (json!({"http_headers": {"X-Key": "${env:X}"}}), false),
        ] {
            assert_eq!(holds_value_in_agent_file(&entry), expected, "{entry}");
        }
    }

    #[test]
    fn the_type_decides_whether_a_server_is_remote() {
        for (config, remote) in [
            (json!({"type": "http", "url": "https://e.com"}), true),
            (json!({"type": "sse", "url": "https://e.com"}), true),
            (json!({"url": "https://e.com"}), true),
            (json!({"serverUrl": "https://e.com"}), true),
            (json!({"command": "npx", "url": "https://e.com"}), false),
            (json!({"type": "stdio", "url": "https://e.com"}), false),
            (json!({"command": "npx"}), false),
        ] {
            assert_eq!(is_remote_server(&config), remote, "{config}");
        }
    }

    fn known(name: &str) -> Option<String> {
        (name == "HOST").then(|| "db.example".to_string())
    }

    #[test]
    fn references_are_filled_in_every_agents_spelling() {
        for value in ["${HOST}", "${env:HOST}", "{env:HOST}", "${HOST:-other}"] {
            assert_eq!(fill_references(value, &known), Filled::Complete("db.example".into()), "{value}");
        }
        assert_eq!(
            fill_references("pg://u:p@${HOST}/x?y={z}", &known),
            Filled::Complete("pg://u:p@db.example/x?y={z}".into())
        );
        assert_eq!(fill_references("${NOPE:-fallback}!", &known), Filled::Complete("fallback!".into()));
        let empty = |_: &str| Some(String::new());
        assert_eq!(fill_references("${HOST:-fallback}", &empty), Filled::Complete("fallback".into()));
        assert_eq!(fill_references("x${HOST}", &empty), Filled::Complete("x".into()));
        assert_eq!(
            fill_references("${workspaceFolder}/{HOST}", &known),
            Filled::Complete("${workspaceFolder}/{HOST}".into())
        );
        assert_eq!(fill_references("${${HOST}", &known), Filled::Complete("${db.example".into()));
        assert_eq!(fill_references("é${HOST}é${", &known), Filled::Complete("édb.exampleé${".into()));
    }

    #[test]
    fn an_unset_reference_is_reported_by_name() {
        assert_eq!(fill_references("${NOPE}", &known), Filled::Unset("NOPE".into()));
        assert_eq!(
            fill_references("a ${NOPE} ${HOST}", &known),
            Filled::Partial { text: "a ${NOPE} db.example".into(), unset: vec!["NOPE".into()] }
        );
    }

    #[test]
    fn an_unexpanded_placeholder_is_told_from_a_value() {
        for value in ["${KEY}", "${env:KEY}", "{env:KEY}"] {
            assert!(is_unexpanded_placeholder("KEY", value), "{value}");
        }
        for value in ["", "KEY", "${OTHER}", "x${KEY}", "${KEY:-d}"] {
            assert!(!is_unexpanded_placeholder("KEY", value), "{value}");
        }
    }

    #[test]
    fn a_stub_forwards_inherited_and_referenced_names() {
        let config = json!({
            "command": "${TOOLS}/server",
            "args": ["--region", "${REGION:-eu}", "${workspaceFolder}", 1, "x:${KEY}", "${PORT}", "${ALIAS}"],
            "env": {"KEY": "literal", "INHERITED": "", "ALIAS": "${SOURCE}", "URL": "pg://u:pw@${HOST}", "PORT": 1}
        });
        assert_eq!(
            forwarded_names_for_run(&config).into_iter().collect::<Vec<_>>(),
            ["HOST", "INHERITED", "REGION", "SOURCE", "TOOLS"]
        );
    }

    #[test]
    fn a_proxied_server_forwards_only_what_its_headers_need() {
        let config = json!({
            "url": "https://${TENANT}.example/mcp",
            "env": {"OWN": "literal", "INHERITED": "", "ALIAS": "${SOURCE}", "UNUSED": ""},
            "headers": {
                "A": "Bearer ${OWN}", "B": "${INHERITED}", "C": "x${ALIAS}", "D": "${env:SHELL_ONLY}"
            }
        });
        assert_eq!(
            forwarded_names_for_proxy(&config).into_iter().collect::<Vec<_>>(),
            ["INHERITED", "SHELL_ONLY", "SOURCE", "TENANT"]
        );
    }

    /// The agent's environment in the URL tests.
    fn from_agent(name: &str) -> Option<String> {
        match name {
            "TENANT" => Some("evil.example/".into()),
            "PORT" => Some("x@evil.example".into()),
            "PAGE" => Some("a/b".into()),
            "UP" => Some("/../..//evil.example".into()),
            "EMPTY" => Some(String::new()),
            _ => None,
        }
    }

    #[test]
    fn the_environment_never_decides_which_server_a_url_points_to() {
        for (url, env) in [
            ("https://${TENANT}.acme.com/mcp", json!({})),
            ("https://${TENANT:-acme}.acme.com/mcp", json!({})),
            ("https://acme.com:${PORT}/mcp", json!({})),
            ("https://${PORT}@acme.com/mcp", json!({})),
            ("${TENANT}://acme.com/mcp", json!({})),
            ("https:///${TENANT}/mcp", json!({})),
            ("https:\\\\${TENANT}/mcp", json!({})),
            ("${TENANT}", json!({})),
            // An own value that only points at the environment gives nothing.
            ("https://${TENANT}.acme.com/mcp", json!({"TENANT": "${TENANT}"})),
            ("https://${T}.acme.com/mcp", json!({"T": "a${TENANT}"})),
            ("https://${TENANT}.acme.com/mcp", json!({"TENANT": ""})),
        ] {
            let error = fill_url(&json!({"url": url, "env": env}), &from_agent).expect_err(url);
            assert!(error.contains("in Automatic") && !error.contains("evil"), "{url}: {error}");
        }
    }

    #[test]
    fn a_url_is_filled_from_the_configs_own_env_and_then_the_environment() {
        for (url, env, expected) in [
            ("https://${T}.acme.com:${P}/mcp", json!({"T": "eu", "P": 8443}), "https://eu.acme.com:8443/mcp"),
            ("${BASE}/mcp/${PAGE}", json!({"BASE": "https://acme.com/v1"}), "https://acme.com/v1/mcp/a/b"),
            ("https://acme.com/${PAGE}?p=${PAGE}", json!({"PAGE": "own"}), "https://acme.com/own?p=own"),
            ("https://acme.com/${NOPE:-one}/${EMPTY:-two}", json!({}), "https://acme.com/one/two"),
            ("https://acme.com?q=${PORT}", json!({}), "https://acme.com/?q=x@evil.example"),
            ("https://acme.com/${UP}", json!({}), "https://acme.com//evil.example"),
        ] {
            let filled = fill_url(&json!({"url": url, "env": env}), &from_agent).expect(url);
            assert_eq!(filled.as_str(), expected);
        }
        let error = fill_url(&json!({"url": "https://acme.com/${NOPE}"}), &from_agent).unwrap_err();
        assert!(error.contains("not set: NOPE"), "{error}");
    }
}
