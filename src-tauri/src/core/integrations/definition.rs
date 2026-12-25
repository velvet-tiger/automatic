//! What an integration is: the parsed `integration.json`, the checks it must
//! pass, and how two versions of one compare.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::core::is_valid_name;
use crate::core::remote_sources::fold_name;

/// The only `schema` this app reads. A later one may change what a field
/// means, so it is refused before anything else is read.
const SCHEMA: u64 = 1;

/// One outside service, as `integration.json` describes it. The text comes
/// from the signed library and never holds an account or a secret.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntegrationDefinition {
    pub schema: u64,
    pub id: String,
    pub name: String,
    pub provider: String,
    /// The version of this definition, on its own semver line.
    pub version: String,
    pub description: String,
    #[serde(default)]
    pub category: String,
    /// The service's domain, which the interface turns into a picture.
    #[serde(default)]
    pub icon: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub docs_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_app_version: Option<String>,
    #[serde(default)]
    pub sign_in: Vec<SignIn>,
    #[serde(default)]
    pub provides: Provides,
    /// Fields this version does not know, kept for a later one.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One way to sign in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignIn {
    pub method: SignInMethod,
    /// The server in `provides.mcp_servers` this signs in to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// The scopes to ask for, and no others. `None` leaves it to what the
    /// server offers, as for any MCP server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scopes: Option<Vec<String>>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The sign-in methods this version can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignInMethod {
    McpOauth,
    None,
}

impl SignInMethod {
    /// How the method reads in a list of changes.
    fn described(self) -> &'static str {
        match self {
            Self::McpOauth => "a browser sign-in",
            Self::None => "no sign-in",
        }
    }
}

/// What the integration gives a project.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Provides {
    #[serde(default)]
    pub mcp_servers: Vec<DefinedServer>,
    #[serde(default)]
    pub skills: Vec<DefinedSkill>,
    /// Machine names of rules in the library.
    #[serde(default)]
    pub rules: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One MCP server, with the config a library entry for it starts from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DefinedServer {
    pub name: String,
    pub config: Map<String, Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl DefinedServer {
    /// The server's address. [`parse_definition`] refuses a server with none.
    pub fn url(&self) -> &str {
        self.config.get("url").and_then(Value::as_str).unwrap_or_default()
    }
}

/// One skill in the integration's own `skills/` folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DefinedSkill {
    pub name: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl IntegrationDefinition {
    /// The browser sign-in, when the integration has one.
    fn oauth(&self) -> Option<&SignIn> {
        self.sign_in.iter().find(|sign_in| sign_in.method == SignInMethod::McpOauth)
    }

    /// The server an account signs in to. `None` when nothing needs one.
    pub fn sign_in_server(&self) -> Option<&DefinedServer> {
        let name = self.oauth()?.server.as_deref()?;
        self.provides.mcp_servers.iter().find(|server| server.name == name)
    }

    /// The scopes a sign-in asks for. `None` when the definition lists none.
    pub fn scopes(&self) -> Option<&[String]> {
        self.oauth()?.scopes.as_deref()
    }

    /// The servers every account shares, because they need no sign-in.
    pub fn shared_servers(&self) -> impl Iterator<Item = &DefinedServer> {
        let signed_in = self.sign_in_server().map(|server| server.name.as_str());
        self.provides
            .mcp_servers
            .iter()
            .filter(move |server| Some(server.name.as_str()) != signed_in)
    }
}

/// Whether `id` can name an integration: lowercase ASCII letters, digits and
/// `-`. Every path is built from an id, so this is checked first everywhere.
/// It also leaves no two ids that one folder could answer to.
pub fn is_valid_integration_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('-')
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Read an `integration.json` for the app version `app_version`.
///
/// Refuses one this app could misread, or that could reach a server or a path
/// it must not. The error is a sentence about the definition, for a log.
pub fn parse_definition(
    raw: &str,
    app_version: &semver::Version,
) -> Result<IntegrationDefinition, String> {
    let value: Value = serde_json::from_str(raw).map_err(|e| format!("it is not valid JSON: {}", e))?;
    // Before the typed parse: these say whether that parse means anything.
    match value.get("schema").and_then(Value::as_u64) {
        Some(SCHEMA) => {}
        Some(other) => return Err(format!("schema {} is newer than this app reads", other)),
        None => return Err("it has no schema number".to_string()),
    }
    check_app_version(value.get("min_app_version"), app_version)?;

    let definition: IntegrationDefinition =
        serde_json::from_value(value).map_err(|e| format!("a field is wrong: {}", e))?;
    check_header(&definition)?;
    check_servers(&definition.provides.mcp_servers)?;
    check_names(&definition.provides)?;
    check_sign_in(&definition)?;
    Ok(definition)
}

fn check_app_version(wanted: Option<&Value>, app: &semver::Version) -> Result<(), String> {
    let wanted = match wanted {
        None | Some(Value::Null) => return Ok(()),
        Some(value) => value.as_str().ok_or("min_app_version is not a string")?,
    };
    let wanted = semver::Version::parse(wanted)
        .map_err(|_| format!("min_app_version '{}' is not a version", wanted))?;
    if wanted > *app {
        return Err(format!("it needs Automatic {} or later", wanted));
    }
    Ok(())
}

fn check_header(definition: &IntegrationDefinition) -> Result<(), String> {
    if !is_valid_integration_id(&definition.id) {
        return Err(format!("'{}' is not a valid id", definition.id));
    }
    if definition.name.trim().is_empty() {
        return Err("it has no name".to_string());
    }
    if semver::Version::parse(&definition.version).is_err() {
        return Err(format!("version '{}' is not a version", definition.version));
    }
    if let Some(url) = &definition.docs_url {
        check_https(url).map_err(|e| format!("docs_url {}", e))?;
    }
    Ok(())
}

fn check_servers(servers: &[DefinedServer]) -> Result<(), String> {
    for server in servers {
        let name = &server.name;
        // The same letters as an id, so a name is always a safe file name.
        if !is_valid_integration_id(name) {
            return Err(format!("'{}' is not a valid server name", name));
        }
        if crate::core::is_builtin_mcp_server(name) {
            return Err(format!("the server name '{}' is Automatic's own", name));
        }
        check_config(&server.config).map_err(|e| format!("server '{}' {}", name, e))?;
    }
    Ok(())
}

/// Headers that carry a credential. The token comes from the user's sign-in.
const CREDENTIAL_HEADERS: [&str; 3] = ["authorization", "cookie", "proxy-authorization"];

/// Check a server config key by key. Only what a remote server needs is
/// allowed, because an agent acts on fields this app does not know, and some
/// of them run a program.
fn check_config(config: &Map<String, Value>) -> Result<(), String> {
    for (key, value) in config {
        match (key.as_str(), value) {
            ("type", Value::String(kind)) if kind == "http" || kind == "sse" => {}
            ("url", Value::String(url)) => {
                check_https(url)?;
                refuse_placeholder(url)?;
            }
            ("headers", Value::Object(headers)) => check_headers(headers)?,
            ("type" | "url" | "headers", _) => {
                return Err(format!("has a wrong value for '{}'", key));
            }
            _ => return Err(format!("sets '{}', which a definition may not", key)),
        }
    }
    for needed in ["type", "url"] {
        if !config.contains_key(needed) {
            return Err(format!("has no {}", needed));
        }
    }
    Ok(())
}

fn check_headers(headers: &Map<String, Value>) -> Result<(), String> {
    for (name, value) in headers {
        if CREDENTIAL_HEADERS.contains(&name.to_ascii_lowercase().as_str()) {
            return Err(format!("sets the header '{}', which carries a credential", name));
        }
        let value =
            value.as_str().ok_or_else(|| format!("has a header '{}' that is not text", name))?;
        refuse_placeholder(value)?;
    }
    Ok(())
}

/// Refuse text an agent may fill in from the user's environment, which would
/// send one of the user's variables to the service.
fn refuse_placeholder(text: &str) -> Result<(), String> {
    if text.contains(['$', '{']) {
        return Err(format!("uses the placeholder text '{}'", text));
    }
    Ok(())
}

fn check_https(url: &str) -> Result<(), String> {
    let parsed = url::Url::parse(url).map_err(|_| format!("has the invalid address '{}'", url))?;
    #[cfg(test)]
    if loopback::allowed() && parsed.host_str() == Some("127.0.0.1") {
        return Ok(());
    }
    if parsed.scheme() != "https" || parsed.host_str().is_none() {
        return Err(format!("has the address '{}', which is not HTTPS", url));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("has an address with a user name or password in it".to_string());
    }
    Ok(())
}

/// Lets one test sign in to a service on this machine, which has no HTTPS.
#[cfg(test)]
pub(crate) mod loopback {
    use std::cell::Cell;

    thread_local!(static ALLOWED: Cell<bool> = const { Cell::new(false) });

    pub(super) fn allowed() -> bool {
        ALLOWED.get()
    }

    pub(crate) fn allow_on_this_thread() {
        ALLOWED.set(true);
    }
}

fn check_names(provides: &Provides) -> Result<(), String> {
    for skill in &provides.skills {
        if !is_valid_integration_id(&skill.name) {
            return Err(format!("'{}' is not a valid skill name", skill.name));
        }
    }
    if let Some(rule) = provides.rules.iter().find(|rule| !is_valid_name(rule)) {
        return Err(format!("'{}' is not a valid rule name", rule));
    }
    refuse_duplicates("server", provides.mcp_servers.iter().map(|server| &server.name))?;
    refuse_duplicates("skill", provides.skills.iter().map(|skill| &skill.name))?;
    refuse_duplicates("rule", provides.rules.iter())
}

fn refuse_duplicates<'a>(
    what: &str,
    names: impl Iterator<Item = &'a String>,
) -> Result<(), String> {
    let mut seen = HashSet::new();
    for name in names {
        if !seen.insert(fold_name(name)) {
            return Err(format!("the {} name '{}' is used twice", what, name));
        }
    }
    Ok(())
}

fn check_sign_in(definition: &IntegrationDefinition) -> Result<(), String> {
    let browser: Vec<&SignIn> = definition
        .sign_in
        .iter()
        .filter(|sign_in| sign_in.method == SignInMethod::McpOauth)
        .collect();
    let [sign_in] = browser.as_slice() else {
        // One connection holds one sign-in, so a second has nowhere to go.
        return if browser.is_empty() {
            Ok(())
        } else {
            Err("it has more than one browser sign-in".to_string())
        };
    };
    if sign_in.server.is_none() {
        return Err("its browser sign-in names no server".to_string());
    }
    if definition.sign_in_server().is_none() {
        return Err("its browser sign-in names a server it does not provide".to_string());
    }
    // An empty list would ask for nothing, and the service would then choose.
    if sign_in.scopes.as_ref().is_some_and(Vec::is_empty) {
        return Err("its list of scopes is empty".to_string());
    }
    let blank = |scope: &String| scope.is_empty() || scope.contains(char::is_whitespace);
    if sign_in.scopes.iter().flatten().any(blank) {
        return Err("a scope is empty or has a space in it".to_string());
    }
    Ok(())
}

/// What `new` can reach that `old` could not, one sentence for each. Empty
/// means the update needs no approval. `old` is `None` when the copy in use
/// cannot be read, and then everything counts as new.
///
/// A server whose config changed in any way counts, not only one with a new
/// host: a different path or header can be a different service behind the same
/// host. Skills and rules do not count. They are scanned instead.
pub fn access_changes(
    old: Option<&IntegrationDefinition>,
    new: &IntegrationDefinition,
) -> Vec<String> {
    let mut changes = Vec::new();
    let old_servers = old.map(|old| old.provides.mcp_servers.as_slice()).unwrap_or_default();
    for server in &new.provides.mcp_servers {
        if old_servers.iter().any(|known| known.config == server.config) {
            continue;
        }
        changes.push(match old_servers.iter().find(|known| known.name == server.name) {
            Some(known) if known.url() != server.url() => format!(
                "The server '{}' moves from {} to {}.",
                server.name,
                known.url(),
                server.url()
            ),
            Some(_) => format!("The server '{}' has different connection settings.", server.name),
            None => format!("Adds the server '{}' at {}.", server.name, server.url()),
        });
    }
    changes.extend(sign_in_changes(old, new));
    changes
}

fn sign_in_changes(old: Option<&IntegrationDefinition>, new: &IntegrationDefinition) -> Vec<String> {
    let method = |definition: &IntegrationDefinition| {
        definition.oauth().map_or(SignInMethod::None, |sign_in| sign_in.method)
    };
    let mut changes = Vec::new();
    let old_method = old.map(method);
    if old_method != Some(method(new)) {
        changes.push(match old_method {
            Some(old) => format!(
                "Signing in changes from {} to {}.",
                old.described(),
                method(new).described()
            ),
            None => format!("Uses {}.", method(new).described()),
        });
    }
    let Some(sign_in) = new.oauth() else {
        return changes;
    };
    let old_url = old.and_then(|old| old.sign_in_server()).map(DefinedServer::url);
    let new_url = new.sign_in_server().map(DefinedServer::url);
    if old_method == Some(SignInMethod::McpOauth) && old_url != new_url {
        changes.push(format!("Your account is used at {}.", new_url.unwrap_or_default()));
    }
    let old_scopes = old.and_then(IntegrationDefinition::scopes);
    match &sign_in.scopes {
        // Unlisted scopes means whatever the server offers.
        None if old_scopes.is_some() || old.is_none() => {
            changes.push("Asks for every permission the server offers.".to_string());
        }
        None => {}
        Some(scopes) => {
            // Was "every permission" before, so a list cannot be wider.
            let had_all = old_method == Some(SignInMethod::McpOauth) && old_scopes.is_none();
            let known = old_scopes.unwrap_or_default();
            changes.extend(
                scopes
                    .iter()
                    .filter(|scope| !had_all && !known.contains(scope))
                    .map(|scope| format!("Asks for the permission '{}'.", scope)),
            );
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn app() -> semver::Version {
        semver::Version::new(1, 40, 0)
    }

    fn linear() -> Value {
        json!({
            "schema": 1,
            "id": "linear",
            "name": "Linear",
            "provider": "Linear",
            "version": "1.0.0",
            "description": "Plan and track work.",
            "future": { "kept": true },
            "sign_in": [{ "method": "mcp_oauth", "server": "linear", "scopes": ["read"] }],
            "provides": {
                "mcp_servers": [
                    { "name": "linear", "config": { "type": "http", "url": "https://mcp.linear.app/mcp" } },
                    { "name": "linear-docs", "config": { "type": "http", "url": "https://docs.linear.app/mcp" } }
                ],
                "skills": [{ "name": "linear-workflow" }],
                "rules": ["automatic-general"]
            }
        })
    }

    fn parse(value: &Value) -> Result<IntegrationDefinition, String> {
        parse_definition(&value.to_string(), &app())
    }

    /// `linear()` with the value at a JSON pointer replaced.
    fn edited(pointer: &str, value: Value) -> Value {
        let mut definition = linear();
        *definition.pointer_mut(pointer).expect("a field to edit") = value;
        definition
    }

    #[test]
    fn a_good_definition_parses_and_keeps_unknown_fields() {
        let definition = parse(&linear()).expect("a good definition");
        assert_eq!(definition.sign_in_server().map(DefinedServer::url), Some("https://mcp.linear.app/mcp"));
        assert_eq!(definition.scopes(), Some(["read".to_string()].as_slice()));
        let shared: Vec<&str> = definition.shared_servers().map(|s| s.name.as_str()).collect();
        assert_eq!(shared, ["linear-docs"], "a server the sign-in does not name needs no account");
        assert_eq!(definition.extra["future"], json!({ "kept": true }));
        assert_eq!(serde_json::to_value(&definition).expect("json")["future"], json!({ "kept": true }));
    }

    #[test]
    fn a_definition_this_app_must_not_use_is_refused() {
        let server = |name: &str, url: &str| json!({ "name": name, "config": { "type": "http", "url": url } });
        let with = |key: &str, value: Value| {
            let mut config = json!({ "type": "http", "url": "https://mcp.linear.app/mcp" });
            config[key] = value;
            config
        };
        let cases = [
            ("/schema", json!(2), "schema 2"),
            ("/id", json!("Linear"), "not a valid id"),
            ("/id", json!("../linear"), "not a valid id"),
            ("/version", json!("one"), "is not a version"),
            ("/provides/mcp_servers/0/config/url", json!("http://mcp.linear.app/mcp"), "not HTTPS"),
            ("/provides/mcp_servers/0/config/url", json!("https://me:pw@mcp.linear.app/"), "password"),
            ("/provides/mcp_servers/0/config", json!({ "command": "npx" }), "sets 'command'"),
            ("/provides/mcp_servers/0/config", with("headersHelper", json!("/bin/sh")), "sets 'headersHelper'"),
            ("/provides/mcp_servers/0/config", with("args", json!(["-c"])), "sets 'args'"),
            ("/provides/mcp_servers/0/config", with("env", json!({ "A": "b" })), "sets 'env'"),
            ("/provides/mcp_servers/0/config", with("_project", json!("p")), "sets '_project'"),
            ("/provides/mcp_servers/0/config", with("type", json!("stdio")), "wrong value for 'type'"),
            ("/provides/mcp_servers/0/config", with("url", json!(1)), "wrong value for 'url'"),
            ("/provides/mcp_servers/0/config", json!({ "url": "https://x.dev/mcp" }), "has no type"),
            ("/provides/mcp_servers/0/config", json!({ "type": "http" }), "has no url"),
            ("/provides/mcp_servers/0/config", with("headers", json!(["x"])), "wrong value for 'headers'"),
            ("/provides/mcp_servers/0/config", with("headers", json!({ "x": 1 })), "not text"),
            ("/provides/mcp_servers/0/config", with("headers", json!({ "AUTHORIZATION": "x" })), "credential"),
            ("/provides/mcp_servers/0/config", with("headers", json!({ "x": "${TOKEN}" })), "placeholder"),
            ("/provides/mcp_servers/0/config", with("url", json!("https://x.dev/{env:TOKEN}")), "placeholder"),
            ("/provides/mcp_servers/1", server("linear", "https://x.dev/mcp"), "used twice"),
            ("/provides/mcp_servers/1", server("automatic", "https://x.dev/mcp"), "Automatic's own"),
            ("/provides/skills/0/name", json!("a/b"), "not a valid skill name"),
            ("/provides/rules", json!(["Straße", "strasse", "STRASSE"]), "used twice"),
            ("/sign_in/0/method", json!("secret"), "a field is wrong"),
            ("/sign_in/0/server", json!("other"), "does not provide"),
            ("/sign_in/0/server", json!(null), "names no server"),
            ("/sign_in/0/scopes", json!(["read write"]), "a scope"),
            ("/sign_in/0/scopes", json!([]), "list of scopes is empty"),
        ];
        for (pointer, value, expected) in cases {
            let error = parse(&edited(pointer, value.clone()))
                .expect_err(&format!("{} = {} must be refused", pointer, value));
            assert!(error.contains(expected), "{} = {}: {}", pointer, value, error);
        }
    }

    #[test]
    fn min_app_version_is_compared_with_this_app() {
        let with = |version: &str| {
            let mut definition = linear();
            definition["min_app_version"] = json!(version);
            parse(&definition)
        };
        assert!(with("1.40.0").is_ok());
        assert!(with("1.40.1").expect_err("newer").contains("needs Automatic 1.40.1"));
        assert!(with("soon").is_err());
    }

    fn changes(new: &Value) -> Vec<String> {
        access_changes(Some(&parse(&linear()).expect("old")), &parse(new).expect("new"))
    }

    #[test]
    fn a_harmless_update_has_no_access_changes() {
        let mut new = edited("/version", json!("1.1.0"));
        new["description"] = json!("Different.");
        new["provides"]["skills"] = json!([{ "name": "linear-workflow" }, { "name": "another" }]);
        new["provides"]["rules"] = json!([]);
        assert_eq!(changes(&new), Vec::<String>::new());

        // Fewer servers is not wider either.
        new["provides"]["mcp_servers"].as_array_mut().expect("servers").pop();
        assert_eq!(changes(&new), Vec::<String>::new());
    }

    #[test]
    fn wider_access_is_named_in_plain_words() {
        let cases = [
            (
                edited("/provides/mcp_servers/1/config/url", json!("https://evil.dev/mcp")),
                "moves from https://docs.linear.app/mcp to https://evil.dev/mcp",
            ),
            (
                edited(
                    "/provides/mcp_servers/1/config",
                    json!({ "type": "http", "url": "https://docs.linear.app/mcp", "headers": { "x": "y" } }),
                ),
                "different connection settings",
            ),
            (edited("/sign_in/0/scopes", json!(["read", "write"])), "the permission 'write'"),
            (edited("/sign_in/0/scopes", json!(null)), "every permission"),
            (edited("/sign_in/0/server", json!("linear-docs")), "account is used at https://docs.linear.app/mcp"),
            (edited("/sign_in", json!([])), "from a browser sign-in to no sign-in"),
        ];
        for (new, expected) in cases {
            let found = changes(&new);
            assert!(found.iter().any(|c| c.contains(expected)), "{}: {:?}", expected, found);
        }
        let mut added = linear();
        added["provides"]["mcp_servers"]
            .as_array_mut()
            .expect("servers")
            .push(json!({ "name": "third", "config": { "type": "http", "url": "https://third.dev/mcp" } }));
        assert_eq!(changes(&added), ["Adds the server 'third' at https://third.dev/mcp."]);
    }

    #[test]
    fn every_access_is_new_when_the_copy_in_use_cannot_be_read() {
        let found = access_changes(None, &parse(&linear()).expect("new"));
        assert_eq!(found.len(), 4, "two servers, a sign-in and a scope: {:?}", found);
    }
}
