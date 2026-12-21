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
//! [`claude_models`] is a fixed list, because Claude Code has no command
//! that lists models. [`codex_models`] reads Codex's `model/list` reply.
//! [`cursor_models`] reads the model list Cursor sends with a new session.
//! Cursor's model ids carry their settings, effort included, such as
//! `claude-opus-5-5[context=300k,effort=medium,fast=false]`. Automatic
//! offers those ids as they are and no effort of its own for Cursor.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::AgentKind;

/// The longest model or effort name accepted.
const MAX_NAME: usize = 100;

/// Claude Code's `--effort` levels.
pub const CLAUDE_EFFORTS: &[&str] = &["low", "medium", "high", "xhigh", "max"];

/// Claude Code's model aliases. Each names the latest model of that
/// family, so the list does not go stale when new models ship.
const CLAUDE_MODELS: &[(&str, &str)] = &[("fable", "Fable"), ("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")];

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
    /// Codex lists efforts per model, so Codex itself refuses an unknown one.
    /// Cursor takes no effort: its model ids carry it.
    pub fn check(&self, kind: AgentKind) -> Result<(), String> {
        if let Some(model) = &self.model {
            check_name("model", model)?;
        }
        if let Some(effort) = &self.effort {
            check_name("effort", effort)?;
            match kind {
                AgentKind::Claude if !CLAUDE_EFFORTS.contains(&effort.as_str()) => {
                    return Err(format!("'{}' is not a Claude Code effort level", effort));
                }
                AgentKind::Cursor => {
                    return Err("Cursor sets the effort in the model. Choose a model with the effort you want.".into());
                }
                _ => {}
            }
        }
        Ok(())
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

/// One model the GUI can offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOption {
    /// The value passed to the CLI.
    pub id: String,
    pub label: String,
    /// The effort levels this model accepts. Empty: effort cannot be set.
    pub efforts: Vec<String>,
    /// The CLI uses this model when none is chosen.
    pub is_default: bool,
    /// The effort the CLI uses with this model when none is chosen. `None`
    /// when the CLI does not say.
    pub default_effort: Option<String>,
}

/// The models offered for Claude Code.
pub fn claude_models() -> Vec<ModelOption> {
    CLAUDE_MODELS
        .iter()
        .map(|(id, label)| ModelOption {
            id: id.to_string(),
            label: label.to_string(),
            efforts: CLAUDE_EFFORTS.iter().map(|e| e.to_string()).collect(),
            // Claude Code's default depends on the user's plan and settings.
            is_default: false,
            default_effort: None,
        })
        .collect()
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
                efforts,
                is_default: m.get("isDefault").and_then(Value::as_bool).unwrap_or(false),
                default_effort,
            })
        })
        .collect()
}

/// The models in the `models` object of Cursor's `session/new` or
/// `session/load` reply: `{currentModelId, availableModels: [{modelId,
/// name}]}`. The current model is marked default: Cursor uses it when the
/// session chooses none. Entries [`ModelChoice::check`] would refuse are
/// left out.
pub fn cursor_models(models: &Value) -> Vec<ModelOption> {
    let current = models.get("currentModelId").and_then(Value::as_str);
    let Some(available) = models.get("availableModels").and_then(Value::as_array) else {
        return Vec::new();
    };
    available
        .iter()
        .filter_map(|m| {
            let id = m.get("modelId").and_then(Value::as_str)?;
            check_name("model", id).ok()?;
            Some(ModelOption {
                id: id.to_string(),
                label: m.get("name").and_then(Value::as_str).unwrap_or(id).to_string(),
                efforts: Vec::new(),
                is_default: Some(id) == current,
                default_effort: None,
            })
        })
        .collect()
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
    fn cursor_takes_its_parameterised_ids_and_no_effort() {
        assert!(choice(Some("claude-opus-5-5[context=300k,effort=medium,fast=false]"), None).check(AgentKind::Cursor).is_ok());
        assert!(choice(Some("default[]"), None).check(AgentKind::Cursor).is_ok());
        assert!(choice(None, Some("high")).check(AgentKind::Cursor).is_err());
        assert!(choice(Some("a b"), None).check(AgentKind::Cursor).is_err());
    }

    #[test]
    fn reads_cursors_session_model_list() {
        let models = json!({ "currentModelId": "gpt-x[reasoning=high]", "availableModels": [
            { "modelId": "default[]", "name": "Auto" },
            { "modelId": "gpt-x[reasoning=high]", "name": "gpt-x" },
            { "modelId": "--bad", "name": "Bad" },
            { "name": "No id" } ] });
        assert_eq!(
            cursor_models(&models),
            vec![
                ModelOption { id: "default[]".into(), label: "Auto".into(), efforts: vec![], is_default: false, default_effort: None },
                ModelOption { id: "gpt-x[reasoning=high]".into(), label: "gpt-x".into(), efforts: vec![], is_default: true, default_effort: None },
            ]
        );
        assert!(cursor_models(&json!({})).is_empty());
    }

    #[test]
    fn claude_models_offer_every_effort() {
        let models = claude_models();
        assert!(models.iter().any(|m| m.id == "opus"));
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
        assert_eq!(
            codex_models(&result),
            vec![
                ModelOption {
                    id: "gpt-a".into(),
                    label: "GPT A".into(),
                    efforts: vec!["low".into()],
                    is_default: true,
                    default_effort: Some("low".into()),
                },
                // A default effort the model does not list is dropped.
                ModelOption { id: "gpt-d".into(), label: "GPT D".into(), efforts: vec![], is_default: false, default_effort: None },
            ]
        );
        assert!(codex_models(&json!({})).is_empty());
    }
}
