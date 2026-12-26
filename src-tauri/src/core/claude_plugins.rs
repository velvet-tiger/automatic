use super::claude_dirs::{settings_file_state, LocalFileState};
use super::claude_settings_file::{
    hold_settings_writes, load, parse_root, user_settings_path, write_root, Permissions,
};
use super::project_profiles::{profile_plugin_choices, valid_plugin_id, PluginHost};
use super::Project;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

const KEY: &str = "enabledPlugins";

fn enabled(value: &Value) -> Result<bool, String> {
    match value {
        Value::Bool(on) => Ok(*on),
        Value::Array(versions) if versions.iter().all(Value::is_string) => Ok(true),
        _ => Err("Invalid Claude Code enabledPlugins value".into()),
    }
}

/// Only return IDs and user defaults, never installation paths or settings.
pub(crate) fn configured_claude_plugins() -> Result<BTreeMap<String, Option<bool>>, String> {
    let mut result = BTreeMap::new();
    let settings = load(&user_settings_path()?)?;
    if let Some(entries) = settings.root.get(KEY) {
        for (id, value) in entries
            .as_object()
            .ok_or("Invalid Claude Code enabledPlugins")?
        {
            if valid_plugin_id(id) {
                result.insert(id.clone(), Some(enabled(value)?));
            }
        }
    }
    let installed =
        load(&super::paths::claude_config_dir()?.join("plugins/installed_plugins.json"))?;
    if let Some(plugins) = installed.root.get("plugins").and_then(Value::as_object) {
        for id in plugins.keys().filter(|id| valid_plugin_id(id)) {
            result.entry(id.clone()).or_insert(None);
        }
    }
    Ok(result)
}

pub(crate) fn sync_claude_plugins(project: &Project, dir: &Path) -> Result<(), String> {
    sync_enabled_plugins(project, dir, PluginHost::Claude)
}

pub(super) fn sync_enabled_plugins(
    project: &Project,
    dir: &Path,
    host: PluginHost,
) -> Result<(), String> {
    let (agent, relative) = match host {
        PluginHost::Claude => ("claude", ".claude/settings.local.json"),
        PluginHost::Droid => ("droid", ".factory/settings.local.json"),
        _ => unreachable!(),
    };
    let wanted = if project.agents.iter().any(|id| id == agent) {
        profile_plugin_choices(project, host)?
    } else {
        BTreeMap::new()
    };
    let records = super::get_automatic_dir()?.join(format!("{agent}-plugin-overrides"));
    if wanted.is_empty() && (!records.exists() || !dir.is_dir()) {
        return Ok(());
    }
    let folder = dir.canonicalize().map_err(|e| e.to_string())?;
    let key = super::compute_content_hash(&folder.to_string_lossy());
    let record = records.join(format!("{key}.json"));
    let _lock = hold_settings_writes();
    let mut prior = load(&record)?;
    if wanted.is_empty() && prior.root.is_empty() {
        return Ok(());
    }
    if super::home_dir()?.canonicalize().ok().as_ref() == Some(&folder) {
        return Err("Cannot use the home directory for project plugin overrides".into());
    }
    let path = dir.join(relative);
    if let Some(reason) = crate::sync::project_write_refusal(dir, &path) {
        return Err(format!("Cannot write {agent} plugins: {reason}"));
    }
    if path.is_symlink()
        || path.parent().is_some_and(Path::is_symlink)
        || matches!(
            settings_file_state(dir, relative, "check project-local plugin settings"),
            LocalFileState::Tracked | LocalFileState::Unknown
        )
    {
        return Err(format!(
            "Plugin overrides require an untracked, unlinked {relative}"
        ));
    }
    let text = crate::sync::read_project_text(dir, &path)?;
    let mut root = match &text {
        Some(raw) => parse_root(raw, &path)?,
        None => Map::new(),
    };
    let plugins = root
        .entry(KEY)
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| format!("Expected an enabledPlugins object in {relative}"))?;
    let enabled = |value: &Value| match host {
        PluginHost::Droid => value
            .as_bool()
            .ok_or_else(|| "Invalid Droid enabledPlugins value".to_string()),
        _ => enabled(value),
    };
    let before = plugins.clone();
    let previous = prior.root.clone();
    for (id, original) in &previous {
        if host.validate(id).is_err() || (!original.is_null() && enabled(original).is_err()) {
            return Err(format!("Invalid {agent} plugin restore record"));
        }
        if !wanted.contains_key(id) {
            if let Some(current) = plugins.get(id) {
                enabled(current)?;
            }
            if original.is_null() {
                plugins.remove(id);
            } else {
                plugins.insert(id.clone(), original.clone());
            }
        }
    }
    for (id, value) in &wanted {
        if let Some(current) = plugins.get(id) {
            if enabled(current)? == *value {
                continue;
            }
        }
        // A null baseline means this key did not exist before Automatic wrote it.
        let original = prior
            .root
            .entry(id.clone())
            .or_insert_with(|| plugins.get(id).cloned().unwrap_or(Value::Null));
        let next = if *value && original.is_array() {
            original.clone()
        } else {
            Value::Bool(*value)
        };
        plugins.insert(id.clone(), next);
    }
    let changed = before != *plugins;
    if plugins.is_empty() {
        root.remove(KEY);
    }
    // Persist new baselines first. Only release a baseline once the settings
    // write succeeds, so interrupted syncs can restore the original values.
    if prior.root != previous {
        write_root(
            &record,
            &prior.root,
            prior.text.as_deref(),
            Permissions::Keep,
        )?;
        prior.text = load(&record)?.text;
    }
    if changed {
        write_root(&path, &root, text.as_deref(), Permissions::Keep)?;
    }
    if previous.keys().any(|id| !wanted.contains_key(id)) {
        prior.root.retain(|id, _| wanted.contains_key(id));
        write_root(
            &record,
            &prior.root,
            prior.text.as_deref(),
            Permissions::Keep,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core;
    use std::fs;

    #[test]
    fn inventory_includes_installed_plugins_without_global_defaults() {
        let home = tempfile::tempdir().unwrap();
        core::with_test_home(home.path().to_owned(), || {
            let dir = core::paths::claude_config_dir().unwrap();
            fs::create_dir_all(dir.join("plugins")).unwrap();
            fs::write(
                dir.join("settings.json"),
                r#"{"enabledPlugins":{"a@local":false,"b@local":["^1.0.0"]}}"#,
            )
            .unwrap();
            fs::write(
                dir.join("plugins/installed_plugins.json"),
                r#"{"version":2,"plugins":{"a@local":[],"c@local":[],"bad":[]}}"#,
            )
            .unwrap();
            assert_eq!(
                configured_claude_plugins().unwrap(),
                BTreeMap::from([
                    ("a@local".into(), Some(false)),
                    ("b@local".into(), Some(true)),
                    ("c@local".into(), None)
                ])
            );
        });
    }

    #[test]
    fn only_confirmed_profiles_override_valid_local_settings_and_restore_pins() {
        let home = tempfile::tempdir().unwrap();
        core::with_test_home(home.path().to_owned(), || {
            let dir = home.path().join("game");
            let path = core::claude_dirs::local_settings_path(&dir);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut project = Project {
                profiles: vec!["play".into()],
                agents: vec!["claude".into()],
                ..Default::default()
            };
            assert!(core::save_project_profile(
                "play",
                r#"{"name":"play","claude_plugins":{"bad":true}}"#
            )
            .is_err());
            core::save_project_profile(
                "play",
                r#"{"name":"play","claude_plugins":{"a@local":false}}"#,
            )
            .unwrap();
            sync_claude_plugins(&project, &dir).unwrap();
            assert!(!path.exists());
            core::accept_profile(&mut project, "play");
            for invalid in ["{", r#"{"enabledPlugins":{"a@local":42}}"#] {
                fs::write(&path, invalid).unwrap();
                assert!(sync_claude_plugins(&project, &dir).is_err());
                assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
            }
            let pin = serde_json::json!(["^1.0.0"]);
            fs::write(
                &path,
                serde_json::json!({"enabledPlugins":{"a@local":pin}}).to_string(),
            )
            .unwrap();
            sync_claude_plugins(&project, &dir).unwrap();
            sync_claude_plugins(&project, &dir).unwrap();
            assert_eq!(load(&path).unwrap().root[KEY]["a@local"], false);
            project.agents.clear();
            sync_claude_plugins(&project, &dir).unwrap();
            assert_eq!(load(&path).unwrap().root[KEY]["a@local"], pin);
        });
    }
}
