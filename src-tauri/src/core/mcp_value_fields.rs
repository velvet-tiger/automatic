//! The fields of an MCP server config that hold env and header values, under
//! whatever name the config uses for them.
//!
//! Automatic's own names are `env` and `headers`. A config pasted or imported
//! from another tool can hold the same values under that tool's names. They
//! are moved to Automatic's names when a config is read or saved, so
//! encryption, the literal check and the stub's runner see every value and the
//! value still reaches the server.
//!
//! Everything in this module is pure.

use serde_json::{json, Map, Value};

use crate::core::mcp_literals::{is_literal_json, ValueField};

/// Fields other tools use for a whole map of values, and Automatic's name.
/// `requestInit` holds its headers one level down and is handled beside them.
const VALUE_MAPS: [(&str, &str); 2] = [("environment", "env"), ("http_headers", "headers")];

/// Move every value under another tool's field name to `env` or `headers`.
///
/// A value stays where it is when it cannot be moved without loss: its field
/// has the wrong shape, or Automatic's field already holds a different value
/// for the same name. [`misplaced_value_field`] finds what is left.
pub(crate) fn use_standard_value_fields(config: &mut Value) {
    let Some(fields) = config.as_object_mut() else {
        return;
    };
    for (alias, standard) in VALUE_MAPS {
        if let Some(values) = fields.remove(alias) {
            if let Some(left) = move_values(fields, standard, values) {
                fields.insert(alias.to_string(), left);
            }
        }
    }
    if let Some(Value::Object(mut request)) = fields.remove("requestInit") {
        if let Some(headers) = request.remove("headers") {
            if let Some(left) = move_values(fields, "headers", headers) {
                request.insert("headers".to_string(), left);
            }
        }
        if !request.is_empty() {
            fields.insert("requestInit".to_string(), Value::Object(request));
        }
    }
    match fields.remove("bearer_token") {
        Some(Value::String(token)) if !token.trim().is_empty() => {
            let header = json!({ "Authorization": format!("Bearer {}", token.trim()) });
            if move_values(fields, "headers", header).is_some() {
                fields.insert("bearer_token".to_string(), Value::String(token));
            }
        }
        // An empty token sends nothing, so there is nothing to keep.
        None | Some(Value::Null | Value::String(_)) => {}
        Some(other) => {
            fields.insert("bearer_token".to_string(), other);
        }
    }
}

/// Move `values` into the map `standard` of `fields`, and return what could
/// not be moved.
fn move_values(fields: &mut Map<String, Value>, standard: &str, values: Value) -> Option<Value> {
    let values = match values {
        Value::Null => return None,
        Value::Object(values) => values,
        other => return Some(other),
    };
    if values.is_empty() {
        return None;
    }
    let target = fields.entry(standard).or_insert_with(|| json!({}));
    if target.is_null() {
        *target = json!({});
    }
    let Some(target) = target.as_object_mut() else {
        return Some(Value::Object(values));
    };
    let mut left = Map::new();
    for (name, value) in values {
        let existing = target
            .iter()
            .find(|(key, _)| **key == name || (standard == "headers" && key.eq_ignore_ascii_case(&name)))
            .map(|(_, existing)| existing);
        match existing {
            Some(existing) if *existing == value => {}
            Some(_) => {
                left.insert(name, value);
            }
            None => {
                target.insert(name, value);
            }
        }
    }
    (!left.is_empty()).then_some(Value::Object(left))
}

/// The field that still holds values [`use_standard_value_fields`] could not
/// move, and the field they belong in. Call this after it.
pub(crate) fn misplaced_value_field(config: &Value) -> Option<(&'static str, &'static str)> {
    if config.pointer("/requestInit/headers").is_some() {
        return Some(("requestInit", "headers"));
    }
    VALUE_MAPS
        .into_iter()
        .chain([("bearer_token", "headers")])
        .find(|(alias, _)| config.get(*alias).is_some())
}

/// Fail when `config` holds a value under a name Automatic cannot use. The
/// error names the field and never its value.
pub(crate) fn refuse_misplaced_values(config: &Value) -> Result<(), String> {
    match misplaced_value_field(config) {
        None => Ok(()),
        Some((alias, standard)) => Err(format!(
            "the values under '{alias}' cannot be used, because they are not in the form '{standard}' has or differ \
             from the ones there. Enter them under '{standard}' and remove '{alias}'"
        )),
    }
}

/// What stands in for a value an agent may not see. It is an object, and
/// every real value is text, so nothing can take it for a value or save it as
/// one.
fn hidden_value() -> Value {
    json!({ "hidden_by_automatic": true })
}

/// `config` for an agent to read: every literal `env` and header value and
/// every OAuth client secret is replaced by [`hidden_value`]. Names,
/// references and values that inherit from the environment are kept.
///
/// Every tool that returns a server's config to a model must call this. The
/// values must be decrypted, or ciphertext counts as literal and is hidden.
pub(crate) fn with_values_hidden(mut config: Value) -> Value {
    use_standard_value_fields(&mut config);
    let Some(fields) = config.as_object_mut() else {
        return config;
    };
    for (name, field) in [("env", ValueField::Env), ("headers", ValueField::Header)] {
        match fields.get_mut(name) {
            Some(Value::Object(values)) => {
                for value in values.values_mut().filter(|value| is_literal_json(value, field)) {
                    *value = hidden_value();
                }
            }
            None | Some(Value::Null) => {}
            // Not a map of values, so what it holds is not known.
            Some(other) => *other = hidden_value(),
        }
    }
    for name in ["environment", "http_headers", "bearer_token", "requestInit"] {
        if let Some(left) = fields.get_mut(name) {
            *left = hidden_value();
        }
    }
    crate::agent::replace_oauth_client_secrets(fields, &hidden_value());
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standard(mut config: Value) -> Value {
        use_standard_value_fields(&mut config);
        config
    }

    #[test]
    fn values_under_other_names_move_to_env_and_headers() {
        for (config, expected) in [
            (json!({"command": "x", "environment": {"A": "1"}}), json!({"command": "x", "env": {"A": "1"}})),
            (json!({"env": {"B": "2"}, "environment": {"A": "1"}}), json!({"env": {"B": "2", "A": "1"}})),
            (json!({"url": "u", "http_headers": {"X": "1"}}), json!({"url": "u", "headers": {"X": "1"}})),
            (
                json!({"requestInit": {"headers": {"X": "1"}, "mode": "cors"}}),
                json!({"requestInit": {"mode": "cors"}, "headers": {"X": "1"}}),
            ),
            (json!({"requestInit": {"headers": {"X": "1"}}}), json!({"headers": {"X": "1"}})),
            (json!({"bearer_token": " t "}), json!({"headers": {"Authorization": "Bearer t"}})),
            (json!({"bearer_token": "${T}"}), json!({"headers": {"Authorization": "Bearer ${T}"}})),
            (json!({"bearer_token": "", "http_headers": {}, "environment": null}), json!({})),
            // The same value twice is one value.
            (
                json!({"headers": {"authorization": "Bearer t"}, "bearer_token": "t"}),
                json!({"headers": {"authorization": "Bearer t"}}),
            ),
            // These hold names and not values, so they are not moved.
            (json!({"env_vars": ["A"], "bearer_token_env_var": "T"}), json!({"env_vars": ["A"], "bearer_token_env_var": "T"})),
        ] {
            let moved = standard(config);
            assert_eq!(moved, expected);
            assert_eq!(refuse_misplaced_values(&moved), Ok(()));
        }
    }

    #[test]
    fn a_value_that_cannot_be_moved_stays_and_is_refused_without_being_shown() {
        for (config, alias) in [
            (json!({"environment": ["A=sentinel"]}), "environment"),
            (json!({"http_headers": "sentinel"}), "http_headers"),
            (json!({"headers": {"X": "1"}, "http_headers": {"x": "sentinel"}}), "http_headers"),
            (json!({"requestInit": {"headers": [["X", "sentinel"]]}}), "requestInit"),
            (json!({"headers": {"authorization": "Basic a"}, "bearer_token": "sentinel"}), "bearer_token"),
            (json!({"bearer_token": 1}), "bearer_token"),
        ] {
            let left = standard(config.clone());
            assert_eq!(left, config, "nothing is lost");
            let error = refuse_misplaced_values(&left).unwrap_err();
            assert!(error.contains(alias) && !error.contains("sentinel"), "{error}");
        }
    }

    #[test]
    fn an_agent_sees_names_and_references_but_no_value() {
        let hidden = with_values_hidden(json!({
            "command": "npx", "args": ["-y", "server"],
            "env": {"KEY": "sentinel", "PORT": 80, "MIXED": "pg://u:sentinel@${HOST}", "INHERITED": "", "REF": "${REF}"},
            "headers": {"X-Key": "sentinel", "Authorization": "Bearer ${TOKEN}"},
            "http_headers": {"X-Other": "sentinel"},
            "bearer_token": "sentinel",
            "environment": ["sentinel"],
            "oauth": {"clientId": "public", "clientSecret": "sentinel"},
            "auth": {"CLIENT_SECRET": "sentinel"},
        }));
        assert!(!hidden.to_string().contains("sentinel"), "{hidden}");
        assert_eq!(hidden["command"], "npx");
        assert_eq!(hidden["env"]["KEY"], hidden_value());
        assert_eq!(hidden["env"]["PORT"], hidden_value());
        assert_eq!(hidden["env"]["INHERITED"], "");
        assert_eq!(hidden["env"]["REF"], "${REF}");
        assert_eq!(hidden["headers"]["X-Other"], hidden_value());
        assert_eq!(hidden["headers"]["Authorization"], "Bearer ${TOKEN}");
        assert_eq!(hidden["bearer_token"], hidden_value());
        assert_eq!(hidden["oauth"]["clientId"], "public");
        assert_eq!(hidden["oauth"]["clientSecret"], hidden_value());

        let shapeless = with_values_hidden(json!({"env": ["KEY=sentinel"], "headers": "sentinel"}));
        assert!(!shapeless.to_string().contains("sentinel"), "{shapeless}");
    }
}
