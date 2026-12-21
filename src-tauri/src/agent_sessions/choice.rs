//! The model and effort a session runs with.
//!
//! Both are optional: `None` leaves the CLI's own setting alone. The GUI
//! chooses them when a session starts, the record keeps them, and resume
//! passes them again.
//!
//! [`ModelChoice::check`] runs before a value reaches a CLI. Claude takes
//! them as command-line arguments, so a value that looks like an option
//! must never get through.
//!
//! [`claude_initialize_models`] reads the models in Claude Code's
//! `initialize` reply. [`claude_models`] is the fixed list used when that
//! read fails. [`codex_models`] reads Codex's `model/list` reply.
//! [`cursor_models`] reads Cursor's `cursor/list_available_models` reply.
//!
//! Cursor takes the bare model name, such as `claude-opus-5-5`, and the
//! effort as a separate setting, once the client asks for its
//! "parameterized" model picker (see [`super::cursor`]). Before that,
//! Automatic offered Cursor's bracketed ids, such as
//! `claude-opus-5-5[context=300k,effort=medium,fast=false]`. A saved choice
//! may still hold one, so [`cursor_bare_model`] reduces it to the name.
//!
//! Each model has a `group`, the heading the GUI lists it under: the family
//! for Claude, the line for Codex, and the provider for Cursor.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::AgentKind;

/// The longest model or effort name accepted.
const MAX_NAME: usize = 100;

/// Claude Code's `--effort` levels.
pub const CLAUDE_EFFORTS: &[&str] = &["low", "medium", "high", "xhigh", "max"];

/// Claude Code's model aliases. Each names the latest model of that
/// family, so the list does not go stale when new models ship. Used only
/// when Claude Code's own list cannot be read.
const CLAUDE_MODELS: &[(&str, &str)] = &[("fable", "Fable"), ("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")];

/// The id Claude Code's `initialize` gives its default entry, which stands
/// for another entry rather than a model of its own.
const CLAUDE_DEFAULT_ENTRY: &str = "default";

/// Cursor's groups, by the first part of the model id. An id that starts
/// any other way goes under [`OTHER_GROUP`].
const CURSOR_PROVIDERS: &[(&str, &str)] = &[
    ("claude", "Claude"),
    ("gpt", "GPT"),
    ("gemini", "Gemini"),
    ("grok", "Grok"),
    ("composer", "Composer"),
    ("muse", "Muse"),
    ("kimi", "Kimi"),
    ("glm", "GLM"),
    ("deepseek", "DeepSeek"),
];

/// The group of a Cursor model whose provider Automatic does not know.
const OTHER_GROUP: &str = "Other";

/// Cursor's id for Auto, which picks a model for each request.
const CURSOR_AUTO: &str = "default";

/// Cursor's category for the model setting that holds its effort.
const CURSOR_EFFORT_CATEGORY: &str = "thought_level";

/// The id Cursor gives an effort setting that only turns thinking on or off.
const CURSOR_THINKING_OPTION: &str = "thinking";

/// The model and effort for one session. `None` means the CLI's default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelChoice {
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl ModelChoice {
    /// Refuse a value that is empty, too long, starts with `-` or holds
    /// anything beyond letters, digits and `.`, `_`, `-`, `:`, `/`, `[`,
    /// `]`, `=`, `,`. Claude's effort must also be one of [`CLAUDE_EFFORTS`].
    /// Codex and Cursor list efforts per model, so each refuses an unknown
    /// one itself.
    pub fn check(&self, kind: AgentKind) -> Result<(), String> {
        if let Some(model) = &self.model {
            check_name("model", model)?;
        }
        if let Some(effort) = &self.effort {
            check_name("effort", effort)?;
            if kind == AgentKind::Claude && !CLAUDE_EFFORTS.contains(&effort.as_str()) {
                return Err(format!("'{}' is not a Claude Code effort level", effort));
            }
        }
        Ok(())
    }

    /// This choice with a bracketed Cursor model id reduced to its name.
    /// See [`cursor_bare_model`]. With no effort chosen, the effort the
    /// bracket carried becomes the effort ([`cursor_bracket_effort`]), so a
    /// saved `claude-opus-5-5[effort=max]` still runs at Max.
    pub fn for_cursor(self) -> Self {
        let effort = self.effort.or_else(|| self.model.as_deref().and_then(cursor_bracket_effort));
        Self { model: self.model.map(|m| cursor_bare_model(&m).to_string()), effort }
    }
}

/// The keys Cursor's bracketed ids used for the effort.
const CURSOR_BRACKET_EFFORT_KEYS: &[&str] = &["effort", "reasoning", "reasoning_effort", "thinking"];

/// The effort in a bracketed Cursor id, such as `max` in
/// `claude-opus-5-5[context=300k,effort=max]`. `None` when the id has no
/// bracket or no effort in it, or the value is not a valid name.
pub fn cursor_bracket_effort(id: &str) -> Option<String> {
    let inner = id.get(id.find('[')? + 1..)?.strip_suffix(']')?;
    inner
        .split(',')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| CURSOR_BRACKET_EFFORT_KEYS.contains(key))
        .map(|(_, value)| value.to_string())
        .filter(|value| check_name("effort", value).is_ok())
}

/// A Cursor model id without the settings Cursor once put in brackets:
/// `claude-opus-5-5[context=300k,effort=medium]` is `claude-opus-5-5`, and
/// `default[]` is `default`. An id with no bracket is returned as it is.
pub fn cursor_bare_model(id: &str) -> &str {
    match id.find('[') {
        Some(at) if at > 0 => &id[..at],
        _ => id,
    }
}

fn check_name(what: &str, value: &str) -> Result<(), String> {
    // `=` and `,` appear in Cursor's ids, such as `gpt-6[reasoning=high,fast=false]`.
    // Claude gets the model as one argument, so neither can act as an option.
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':' | '/' | '[' | ']' | '=' | ',');
    if value.is_empty() || value.len() > MAX_NAME || value.starts_with('-') || !value.chars().all(allowed) {
        return Err(format!("'{}' is not a valid {} name", value, what));
    }
    Ok(())
}

/// What a model's effort setting does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EffortKind {
    /// A level of reasoning effort, such as `low` or `high`.
    #[default]
    Effort,
    /// Thinking on (`true`) or off (`false`). Some of Cursor's older models
    /// offer only this.
    Thinking,
}

/// One model the GUI can offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOption {
    /// The value passed to the CLI.
    pub id: String,
    pub label: String,
    /// The heading the GUI lists the model under, such as "Opus" or "GPT".
    /// `None`: no heading.
    pub group: Option<String>,
    /// The effort levels this model accepts. Empty: effort cannot be set.
    pub efforts: Vec<String>,
    /// What the values in `efforts` set.
    pub effort_kind: EffortKind,
    /// The CLI uses this model when none is chosen.
    pub is_default: bool,
    /// The effort the CLI uses with this model when none is chosen. `None`
    /// when the CLI does not say.
    pub default_effort: Option<String>,
}

/// The models offered for Claude Code when its own list cannot be read.
pub fn claude_models() -> Vec<ModelOption> {
    CLAUDE_MODELS
        .iter()
        .map(|(id, label)| ModelOption {
            id: id.to_string(),
            label: label.to_string(),
            group: Some(label.to_string()),
            efforts: CLAUDE_EFFORTS.iter().map(|e| e.to_string()).collect(),
            effort_kind: EffortKind::Effort,
            // Claude Code's default depends on the user's plan and settings.
            is_default: false,
            default_effort: None,
        })
        .collect()
}

/// The models in Claude Code's `initialize` reply, the `response` of its
/// `control_response`: `{models: [{value, resolvedModel, displayName,
/// supportsEffort, supportedEffortLevels}]}`. The `default` entry stands
/// for another entry, so it is left out, and the first entry that resolves
/// to the same model is marked default instead. Entries with an id
/// [`ModelChoice::check`] would refuse are left out, and so are efforts it
/// would refuse.
pub fn claude_initialize_models(response: &Value) -> Vec<ModelOption> {
    let Some(entries) = response.get("models").and_then(Value::as_array) else {
        return Vec::new();
    };
    let resolved = |m: &Value| m.get("resolvedModel").and_then(Value::as_str).map(str::to_string);
    let default_model = entries
        .iter()
        .find(|m| m.get("value").and_then(Value::as_str) == Some(CLAUDE_DEFAULT_ENTRY))
        .and_then(resolved);
    let mut default_marked = false;
    entries
        .iter()
        .filter_map(|m| {
            let id = m.get("value").and_then(Value::as_str)?;
            if id == CLAUDE_DEFAULT_ENTRY || check_name("model", id).is_err() {
                return None;
            }
            let supports_effort = m.get("supportsEffort").and_then(Value::as_bool).unwrap_or(false);
            let efforts = if supports_effort { string_list(m.get("supportedEffortLevels")) } else { Vec::new() };
            let efforts = efforts.into_iter().filter(|e| CLAUDE_EFFORTS.contains(&e.as_str())).collect();
            let is_default = !default_marked && default_model.is_some() && resolved(m) == default_model;
            default_marked |= is_default;
            let family = claude_family(id).or_else(|| resolved(m).as_deref().and_then(claude_family));
            Some(ModelOption {
                id: id.to_string(),
                label: m.get("displayName").and_then(Value::as_str).unwrap_or(id).to_string(),
                group: family,
                efforts,
                effort_kind: EffortKind::Effort,
                is_default,
                default_effort: None,
            })
        })
        .collect()
}

/// The family of a Claude model id, capitalised: "Opus" for `opus` and
/// `claude-opus-4-8`. `None` for an id in another form.
fn claude_family(id: &str) -> Option<String> {
    let name = id.strip_prefix("claude-").map_or(id, |rest| rest.split('-').next().unwrap_or(rest));
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_lowercase()) {
        return None;
    }
    Some(capitalised(name))
}

fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The strings in a JSON array that [`check_name`] accepts as efforts.
fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .filter(|e| check_name("effort", e).is_ok())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The line of a Codex model id of the form `gpt-N[.N]-line`, capitalised:
/// "Astra" for `gpt-6.3-astra`. `None` for any other id.
fn codex_line(id: &str) -> Option<String> {
    let rest = id.strip_prefix("gpt-")?;
    let (version, line) = rest.split_once('-')?;
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let version_ok = match version.split_once('.') {
        Some((major, minor)) => digits(major) && digits(minor),
        None => digits(version),
    };
    if !version_ok || line.is_empty() || !line.chars().all(|c| c.is_ascii_lowercase()) {
        return None;
    }
    Some(capitalised(line))
}

/// The visible models in a Codex `model/list` result. Entries without an
/// id, or with an id or effort [`ModelChoice::check`] would refuse, are
/// left out.
pub fn codex_models(result: &Value) -> Vec<ModelOption> {
    let Some(data) = result.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    data.iter()
        .filter(|m| !m.get("hidden").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|m| {
            let id = m.get("model").or_else(|| m.get("id")).and_then(Value::as_str)?;
            check_name("model", id).ok()?;
            let label = m.get("displayName").and_then(Value::as_str).unwrap_or(id);
            let efforts: Vec<String> = m
                .get("supportedReasoningEfforts")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|e| e.get("reasoningEffort").and_then(Value::as_str))
                        .filter(|e| check_name("effort", e).is_ok())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let default_effort = m
                .get("defaultReasoningEffort")
                .and_then(Value::as_str)
                .filter(|e| efforts.iter().any(|known| known == e))
                .map(str::to_string);
            Some(ModelOption {
                id: id.to_string(),
                label: label.to_string(),
                group: codex_line(id),
                efforts,
                effort_kind: EffortKind::Effort,
                is_default: m.get("isDefault").and_then(Value::as_bool).unwrap_or(false),
                default_effort,
            })
        })
        .collect()
}

/// The models in Cursor's `cursor/list_available_models` reply: `{models:
/// [{value, name, configOptions: [{id, category, currentValue, options:
/// [{value}]}]}]}`. The setting in the `thought_level` category holds the
/// model's efforts, and its current value is the model's default effort.
/// Cursor does not say which model it uses when none is chosen, so none is
/// marked default. Entries [`ModelChoice::check`] would refuse are left out.
pub fn cursor_models(result: &Value) -> Vec<ModelOption> {
    let Some(models) = result.get("models").and_then(Value::as_array) else {
        return Vec::new();
    };
    models
        .iter()
        .filter_map(|m| {
            let id = cursor_bare_model(m.get("value").and_then(Value::as_str)?);
            check_name("model", id).ok()?;
            let effort = cursor_effort_option(m.get("configOptions").unwrap_or(&Value::Null));
            let efforts = effort.as_ref().map(|e| e.values.clone()).unwrap_or_default();
            Some(ModelOption {
                id: id.to_string(),
                label: m.get("name").and_then(Value::as_str).unwrap_or(id).to_string(),
                group: (id != CURSOR_AUTO).then(|| cursor_provider(id).to_string()),
                effort_kind: effort.as_ref().map_or(EffortKind::Effort, |e| e.kind),
                default_effort: effort.and_then(|e| e.current).filter(|c| efforts.contains(c)),
                efforts,
                is_default: false,
            })
        })
        .collect()
}

/// The provider group of a Cursor model id, from its first part.
fn cursor_provider(id: &str) -> &'static str {
    let prefix = id.split('-').next().unwrap_or(id);
    CURSOR_PROVIDERS.iter().find(|(p, _)| *p == prefix).map_or(OTHER_GROUP, |(_, group)| group)
}

/// A Cursor model's effort setting, read from its `configOptions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorEffortOption {
    /// The setting's id, such as `effort`, `reasoning` or `thinking`. It
    /// differs from model to model.
    pub id: String,
    pub kind: EffortKind,
    /// The value it has now.
    pub current: Option<String>,
    /// The values it accepts that [`check_name`] accepts.
    pub values: Vec<String>,
}

/// The effort setting in a Cursor `configOptions` list: the first option in
/// the `thought_level` category. `None` when the model has none.
pub fn cursor_effort_option(config_options: &Value) -> Option<CursorEffortOption> {
    let option = config_options
        .as_array()?
        .iter()
        .find(|o| o.get("category").and_then(Value::as_str) == Some(CURSOR_EFFORT_CATEGORY))?;
    let id = option.get("id").and_then(Value::as_str)?;
    check_name("effort", id).ok()?;
    let values = option
        .get("options")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|o| o.get("value").and_then(Value::as_str))
                .filter(|v| check_name("effort", v).is_ok())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Some(CursorEffortOption {
        id: id.to_string(),
        kind: if id == CURSOR_THINKING_OPTION { EffortKind::Thinking } else { EffortKind::Effort },
        current: option.get("currentValue").and_then(Value::as_str).map(str::to_string),
        values,
    })
}

/// The current model in a Cursor `configOptions` list: the value of the
/// option in the `model` category, reduced to its name.
pub fn cursor_current_model(config_options: &Value) -> Option<String> {
    config_options
        .as_array()?
        .iter()
        .find(|o| o.get("category").and_then(Value::as_str) == Some("model"))?
        .get("currentValue")
        .and_then(Value::as_str)
        .map(|m| cursor_bare_model(m).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn choice(model: Option<&str>, effort: Option<&str>) -> ModelChoice {
        ModelChoice {
            model: model.map(str::to_string),
            effort: effort.map(str::to_string),
        }
    }

    #[test]
    fn accepts_defaults_and_plain_names() {
        assert!(choice(None, None).check(AgentKind::Claude).is_ok());
        assert!(choice(Some("opus"), Some("xhigh")).check(AgentKind::Claude).is_ok());
        assert!(choice(Some("claude-opus-5-5[1m]"), None).check(AgentKind::Claude).is_ok());
        assert!(choice(Some("gpt-5.5-codex"), Some("minimal")).check(AgentKind::Codex).is_ok());
    }

    #[test]
    fn refuses_values_that_could_act_as_options() {
        for bad in ["--dangerously-skip-permissions", "-p", "", "opus sonnet", "a;b", "opus\n"] {
            assert!(choice(Some(bad), None).check(AgentKind::Claude).is_err(), "{:?}", bad);
            assert!(choice(None, Some(bad)).check(AgentKind::Codex).is_err(), "{:?}", bad);
        }
        assert!(choice(Some(&"a".repeat(MAX_NAME + 1)), None).check(AgentKind::Codex).is_err());
    }

    #[test]
    fn claude_effort_must_be_a_known_level() {
        assert!(choice(None, Some("minimal")).check(AgentKind::Claude).is_err());
        assert!(choice(None, Some("minimal")).check(AgentKind::Codex).is_ok());
    }

    #[test]
    fn cursor_takes_bare_names_and_an_effort() {
        assert!(choice(Some("claude-opus-5-5"), Some("max")).check(AgentKind::Cursor).is_ok());
        assert!(choice(Some("claude-opus-4-8"), Some("true")).check(AgentKind::Cursor).is_ok());
        // A saved bracketed id still passes the check, and is reduced before use.
        assert!(choice(Some("default[]"), None).check(AgentKind::Cursor).is_ok());
        assert!(choice(Some("a b"), None).check(AgentKind::Cursor).is_err());
        assert!(choice(None, Some("--x")).check(AgentKind::Cursor).is_err());
    }

    #[test]
    fn bracketed_cursor_ids_are_reduced_to_their_name() {
        assert_eq!(cursor_bare_model("claude-opus-5-5[context=300k,effort=medium,fast=false]"), "claude-opus-5-5");
        assert_eq!(cursor_bare_model("default[]"), "default");
        assert_eq!(cursor_bare_model("gpt-6.2-sol"), "gpt-6.2-sol");
        // Nothing before the bracket: kept, so the check refuses or passes it whole.
        assert_eq!(cursor_bare_model("[x]"), "[x]");
        assert_eq!(
            choice(Some("gpt-x[reasoning=high]"), Some("low")).for_cursor(),
            choice(Some("gpt-x"), Some("low"))
        );
        assert_eq!(choice(None, None).for_cursor(), choice(None, None));
        // With no effort chosen, the bracket's effort is kept.
        assert_eq!(
            choice(Some("claude-opus-5-5[context=300k,effort=max,fast=false]"), None).for_cursor(),
            choice(Some("claude-opus-5-5"), Some("max"))
        );
        assert_eq!(choice(Some("claude-sonnet-5-5[reasoning_effort=high]"), None).for_cursor().effort.as_deref(), Some("high"));
        assert_eq!(choice(Some("composer-2.5[fast=true]"), None).for_cursor(), choice(Some("composer-2.5"), None));
        assert_eq!(cursor_bracket_effort("default[]"), None);
        assert_eq!(cursor_bracket_effort("gpt-x[reasoning=-x]"), None);
        assert_eq!(cursor_bracket_effort("gpt-x"), None);
    }

    fn option(id: &str, label: &str, group: Option<&str>, efforts: &[&str], kind: EffortKind, default_effort: Option<&str>) -> ModelOption {
        ModelOption {
            id: id.into(),
            label: label.into(),
            group: group.map(str::to_string),
            efforts: efforts.iter().map(|e| e.to_string()).collect(),
            effort_kind: kind,
            is_default: false,
            default_effort: default_effort.map(str::to_string),
        }
    }

    #[test]
    fn reads_cursors_model_list_with_efforts_and_providers() {
        let result = json!({ "models": [
            { "value": "default", "name": "Auto", "configOptions": [] },
            { "value": "gpt-6.2-sol", "name": "GPT-6.2 Sol", "configOptions": [
                { "id": "context", "category": "model_config", "currentValue": "272k", "options": [{ "value": "272k" }] },
                { "id": "reasoning", "category": "thought_level", "currentValue": "high",
                  "options": [{ "value": "low" }, { "value": "high" }, { "value": "-x" }] } ] },
            { "value": "claude-opus-4-8", "name": "Claude Opus 4.8", "configOptions": [
                { "id": "thinking", "category": "thought_level", "currentValue": "true",
                  "options": [{ "value": "false" }, { "value": "true" }] } ] },
            { "value": "composer-2.5", "name": "Composer 2.5", "configOptions": [
                { "id": "fast", "category": "model_config", "currentValue": "true", "options": [] } ] },
            { "value": "aws-bedrock-ergo-1-0", "name": "Amazon Ergo" },
            { "value": "grok-4.7[fast=true]", "name": "Grok 4.7", "configOptions": [
                { "id": "effort", "category": "thought_level", "currentValue": "ultra", "options": [{ "value": "low" }] } ] },
            { "value": "--bad", "name": "Bad" },
            { "name": "No id" } ] });
        assert_eq!(
            cursor_models(&result),
            vec![
                option("default", "Auto", None, &[], EffortKind::Effort, None),
                option("gpt-6.2-sol", "GPT-6.2 Sol", Some("GPT"), &["low", "high"], EffortKind::Effort, Some("high")),
                option("claude-opus-4-8", "Claude Opus 4.8", Some("Claude"), &["false", "true"], EffortKind::Thinking, Some("true")),
                option("composer-2.5", "Composer 2.5", Some("Composer"), &[], EffortKind::Effort, None),
                option("aws-bedrock-ergo-1-0", "Amazon Ergo", Some("Other"), &[], EffortKind::Effort, None),
                // A bracketed id is reduced, and a default effort it does not list is dropped.
                option("grok-4.7", "Grok 4.7", Some("Grok"), &["low"], EffortKind::Effort, None),
            ]
        );
        assert!(cursor_models(&json!({})).is_empty());
    }

    #[test]
    fn reads_cursors_recorded_model_list() {
        let recorded: Value = serde_json::from_str(include_str!("fixtures/cursor_list_models.json")).unwrap();
        let models = cursor_models(&recorded["result"]);
        assert_eq!(models.len(), 60);
        assert_eq!(models[0].id, "default");
        assert_eq!(models[0].group, None);
        let opus = models.iter().find(|m| m.id == "claude-opus-5-5").unwrap();
        assert_eq!(opus.label, "Claude Opus 5.5");
        assert_eq!(opus.efforts, vec!["low", "medium", "high", "xhigh", "max"]);
        assert_eq!(opus.default_effort.as_deref(), Some("medium"));
        let thinking = models.iter().find(|m| m.id == "claude-opus-4-8").unwrap();
        assert_eq!(thinking.effort_kind, EffortKind::Thinking);
        let composer = models.iter().find(|m| m.id == "composer-2.5").unwrap();
        assert!(composer.efforts.is_empty());
        assert!(models.iter().all(|m| !m.id.contains('[')));
        assert_eq!(models.iter().find(|m| m.id == "deepseek-v41-flash-1017").unwrap().group.as_deref(), Some("DeepSeek"));
    }

    #[test]
    fn reads_the_effort_and_model_from_cursors_session_settings() {
        let options = json!([
            { "id": "model", "category": "model", "currentValue": "gpt-6.2-sol" },
            { "id": "reasoning", "category": "thought_level", "currentValue": "low", "options": [{ "value": "low" }, { "value": "high" }] } ]);
        assert_eq!(cursor_current_model(&options).as_deref(), Some("gpt-6.2-sol"));
        let effort = cursor_effort_option(&options).unwrap();
        assert_eq!(effort.id, "reasoning");
        assert_eq!(effort.current.as_deref(), Some("low"));
        assert_eq!(effort.values, vec!["low", "high"]);
        assert_eq!(cursor_effort_option(&json!([{ "id": "fast", "category": "model_config" }])), None);
        assert_eq!(cursor_current_model(&json!([{ "id": "model", "category": "model", "currentValue": "default[]" }])).as_deref(), Some("default"));
        assert_eq!(cursor_current_model(&Value::Null), None);
    }

    #[test]
    fn reads_claudes_initialize_models() {
        let response = json!({ "models": [
            { "value": "default", "resolvedModel": "claude-opus-5-5", "displayName": "Default (recommended)",
              "supportsEffort": true, "supportedEffortLevels": ["low", "max"] },
            { "value": "opus", "resolvedModel": "claude-opus-5-5", "displayName": "Opus 5.5",
              "supportsEffort": true, "supportedEffortLevels": ["low", "medium", "turbo", "max"] },
            { "value": "claude-opus-5-5", "resolvedModel": "claude-opus-5-5", "displayName": "Opus 5.5 (pinned)",
              "supportsEffort": true, "supportedEffortLevels": ["low"] },
            { "value": "claude-haiku-4-5-20251001", "resolvedModel": "claude-haiku-4-5-20251001", "displayName": "Haiku 4.5" },
            { "value": "--model", "displayName": "Bad" },
            { "displayName": "No id" } ] });
        assert_eq!(
            claude_initialize_models(&response),
            vec![
                ModelOption { is_default: true, ..option("opus", "Opus 5.5", Some("Opus"), &["low", "medium", "max"], EffortKind::Effort, None) },
                // Only the first entry with the default's model is the default.
                option("claude-opus-5-5", "Opus 5.5 (pinned)", Some("Opus"), &["low"], EffortKind::Effort, None),
                option("claude-haiku-4-5-20251001", "Haiku 4.5", Some("Haiku"), &[], EffortKind::Effort, None),
            ]
        );
        assert!(claude_initialize_models(&json!({})).is_empty());
    }

    #[test]
    fn reads_claudes_recorded_initialize_models() {
        let recorded: Value = serde_json::from_str(include_str!("fixtures/claude_initialize_models.json")).unwrap();
        let models = claude_initialize_models(&recorded);
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(&ids[..4], &["opus", "fable", "sonnet", "haiku"]);
        assert!(!ids.contains(&"default"));
        assert_eq!(models.iter().filter(|m| m.is_default).map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["opus"]);
        assert_eq!(models[1].label, "Fable 5.2");
        let groups: Vec<_> = models.iter().map(|m| m.group.as_deref().unwrap()).collect();
        assert!(groups.iter().all(|g| ["Opus", "Fable", "Sonnet", "Haiku"].contains(g)), "{:?}", groups);
        assert!(models.iter().find(|m| m.id == "claude-haiku-4-5-20251001").unwrap().efforts.is_empty());
    }

    #[test]
    fn codex_models_are_grouped_by_line() {
        assert_eq!(codex_line("gpt-6.3-astra").as_deref(), Some("Astra"));
        assert_eq!(codex_line("gpt-6-luna").as_deref(), Some("Luna"));
        assert_eq!(codex_line("gpt-5.5"), None);
        assert_eq!(codex_line("gpt-x-sol"), None);
        assert_eq!(codex_line("gpt-6.1-sol-mini"), None);
        assert_eq!(codex_line("o4-mini"), None);
    }

    #[test]
    fn claude_models_offer_every_effort() {
        let models = claude_models();
        assert!(models.iter().any(|m| m.id == "opus" && m.group.as_deref() == Some("Opus")));
        assert!(models.iter().all(|m| m.efforts.len() == CLAUDE_EFFORTS.len()));
    }

    #[test]
    fn reads_visible_codex_models_and_their_efforts() {
        let result = json!({ "data": [
            { "id": "a", "model": "gpt-a", "displayName": "GPT A", "hidden": false, "isDefault": true,
              "defaultReasoningEffort": "low",
              "supportedReasoningEfforts": [
                  { "reasoningEffort": "low", "description": "" },
                  { "reasoningEffort": "-x", "description": "" } ] },
            { "id": "b", "model": "gpt-b", "displayName": "GPT B", "hidden": true, "supportedReasoningEfforts": [] },
            { "id": "c", "model": "--bad", "displayName": "Bad", "hidden": false, "supportedReasoningEfforts": [] },
            { "id": "d", "model": "gpt-d", "displayName": "GPT D", "hidden": false, "defaultReasoningEffort": "-x",
              "supportedReasoningEfforts": [] }
        ], "nextCursor": null });
        let lines = json!({ "data": [{ "model": "gpt-6.3-astra" }, { "model": "gpt-5.5" }] });
        let groups: Vec<_> = codex_models(&lines).into_iter().map(|m| m.group).collect();
        assert_eq!(groups, vec![Some("Astra".to_string()), None]);
        assert_eq!(
            codex_models(&result),
            vec![
                ModelOption { is_default: true, ..option("gpt-a", "GPT A", None, &["low"], EffortKind::Effort, Some("low")) },
                // A default effort the model does not list is dropped.
                option("gpt-d", "GPT D", None, &[], EffortKind::Effort, None),
            ]
        );
        assert!(codex_models(&json!({})).is_empty());
    }
}
