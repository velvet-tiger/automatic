//! The model and effort Claude Code picks when a session chooses none.
//!
//! Claude Code has no command that reports its default model. Its settings
//! can name one, so the new-session footer can show it before the session
//! starts. [`claude_defaults`] is pure. [`read_claude_defaults`] reads the
//! files and the environment.
//!
//! Sources, lowest priority first, as Claude Code applies them with the
//! `--setting-sources user,project,local` a session launches with:
//! `~/.claude/settings.json`, then the folder's `.claude/settings.json`, then
//! its `.claude/settings.local.json`. `ANTHROPIC_MODEL` beats every file for
//! the model. A file that is missing or not valid JSON is skipped: it only
//! makes the footer show "Default", and the session itself reports any
//! problem with the file.

use std::path::Path;

use serde_json::Value;

use super::choice::{ModelChoice, CLAUDE_EFFORTS};
use super::AgentKind;

/// The settings files a session reads, relative to the folder, after the
/// user's own file.
const FOLDER_SETTINGS: &[&str] = &[".claude/settings.json", ".claude/settings.local.json"];

/// The model and effort named by `env_model` and the parsed `settings`
/// files, given lowest priority first. A value [`ModelChoice::check`] would
/// refuse is ignored, so the footer never shows a value a session could not
/// be started with.
pub fn claude_defaults(env_model: Option<&str>, settings: &[Value]) -> ModelChoice {
    let mut found = ModelChoice::default();
    for file in settings {
        if let Some(model) = file.get("model").and_then(Value::as_str) {
            found.model = Some(model.to_string());
        }
        if let Some(effort) = file.get("effortLevel").and_then(Value::as_str) {
            found.effort = Some(effort.to_string());
        }
    }
    if let Some(model) = env_model.filter(|m| !m.is_empty()) {
        found.model = Some(model.to_string());
    }
    if found.effort.as_deref().is_some_and(|e| !CLAUDE_EFFORTS.contains(&e)) {
        found.effort = None;
    }
    let model_ok = ModelChoice { model: found.model.clone(), effort: None }.check(AgentKind::Claude).is_ok();
    if !model_ok {
        found.model = None;
    }
    found
}

/// Claude Code's default model and effort for a session in `folder`, read
/// from `home`'s and `folder`'s settings files and `ANTHROPIC_MODEL`.
pub fn read_claude_defaults(home: &Path, folder: &Path) -> ModelChoice {
    let paths = std::iter::once(home.join(".claude/settings.json")).chain(FOLDER_SETTINGS.iter().map(|f| folder.join(f)));
    let settings: Vec<Value> = paths.filter_map(|p| read_json(&p)).collect();
    let env_model = std::env::var("ANTHROPIC_MODEL").ok();
    claude_defaults(env_model.as_deref(), &settings)
}

/// [`read_claude_defaults`] for a session on an extra plan, whose user
/// folder is `plan_home`. Claude Code reads the plan's own `settings.json`
/// as its user settings, then `folder`'s files, and then the Default plan's
/// user settings at `default_settings`, which the launch passes with
/// `--settings` and which therefore win over the others.
pub fn read_claude_plan_defaults(plan_home: &Path, folder: &Path, default_settings: &Path) -> ModelChoice {
    let paths = std::iter::once(plan_home.join("settings.json"))
        .chain(FOLDER_SETTINGS.iter().map(|f| folder.join(f)))
        .chain(std::iter::once(default_settings.to_path_buf()));
    let settings: Vec<Value> = paths.filter_map(|p| read_json(&p)).collect();
    let env_model = std::env::var("ANTHROPIC_MODEL").ok();
    claude_defaults(env_model.as_deref(), &settings)
}

/// The JSON in `path`, or `None` when it is missing or unreadable.
fn read_json(path: &Path) -> Option<Value> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        // A missing file is the usual case and needs no note.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            eprintln!("[automatic] could not read {}: {}", path.display(), e);
            return None;
        }
    };
    match serde_json::from_str(&text) {
        Ok(value) => Some(value),
        Err(e) => {
            eprintln!("[automatic] {} is not valid JSON: {}", path.display(), e);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    #[test]
    fn later_files_win_and_the_environment_wins_the_model() {
        let user = json!({ "model": "sonnet", "effortLevel": "low" });
        let project = json!({ "model": "opus" });
        let local = json!({ "effortLevel": "high" });
        let found = claude_defaults(None, &[user.clone(), project.clone(), local.clone()]);
        assert_eq!(found, ModelChoice { model: Some("opus".into()), effort: Some("high".into()) });

        let found = claude_defaults(Some("claude-haiku-5-5"), &[user, project, local]);
        assert_eq!(found.model.as_deref(), Some("claude-haiku-5-5"));
    }

    #[test]
    fn nothing_set_means_no_default() {
        assert_eq!(claude_defaults(None, &[json!({})]), ModelChoice::default());
        assert_eq!(claude_defaults(Some(""), &[]), ModelChoice::default());
    }

    #[test]
    fn values_a_session_would_refuse_are_ignored() {
        let found = claude_defaults(None, &[json!({ "model": "--evil", "effortLevel": "turbo" })]);
        assert_eq!(found, ModelChoice::default());
        // A value that is not a string is skipped.
        let found = claude_defaults(None, &[json!({ "model": 5, "effortLevel": "max" })]);
        assert_eq!(found, ModelChoice { model: None, effort: Some("max".into()) });
    }

    #[test]
    fn reads_the_user_and_folder_files_and_skips_bad_ones() {
        let home = tempfile::tempdir().unwrap();
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir_all(home.path().join(".claude")).unwrap();
        fs::create_dir_all(folder.path().join(".claude")).unwrap();
        fs::write(home.path().join(".claude/settings.json"), r#"{ "model": "sonnet", "effortLevel": "low" }"#).unwrap();
        fs::write(folder.path().join(".claude/settings.json"), "{ not json").unwrap();
        fs::write(folder.path().join(".claude/settings.local.json"), r#"{ "effortLevel": "xhigh" }"#).unwrap();
        let found = read_claude_defaults(home.path(), folder.path());
        assert_eq!(found.effort.as_deref(), Some("xhigh"));
        if std::env::var("ANTHROPIC_MODEL").is_err() {
            assert_eq!(found.model.as_deref(), Some("sonnet"));
        }
    }

    #[test]
    fn a_plan_reads_its_own_settings_and_the_default_layer_last() {
        let plan = tempfile::tempdir().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let default = tempfile::tempdir().unwrap();
        fs::create_dir_all(folder.path().join(".claude")).unwrap();
        fs::write(plan.path().join("settings.json"), r#"{ "model": "haiku", "effortLevel": "low" }"#).unwrap();
        fs::write(folder.path().join(".claude/settings.json"), r#"{ "effortLevel": "high" }"#).unwrap();
        let default_settings = default.path().join("settings.json");
        let found = read_claude_plan_defaults(plan.path(), folder.path(), &default_settings);
        assert_eq!(found.effort.as_deref(), Some("high"), "the project wins over the plan's own file");
        if std::env::var("ANTHROPIC_MODEL").is_err() {
            assert_eq!(found.model.as_deref(), Some("haiku"), "the plan's file, not the Default plan's");
            fs::write(&default_settings, r#"{ "model": "opus" }"#).unwrap();
            let found = read_claude_plan_defaults(plan.path(), folder.path(), &default_settings);
            assert_eq!(found.model.as_deref(), Some("opus"), "--settings wins over every other file");
        }
    }
}
