use super::Project;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item, Table};

type Switches = BTreeMap<String, bool>;

pub(crate) fn valid_codex_plugin_id(id: &str) -> bool {
    let valid = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    };
    id.split_once('@')
        .is_some_and(|(name, market)| valid(name) && valid(market))
}

fn global_config() -> Result<PathBuf, String> {
    #[cfg(not(test))]
    if let Some(dir) = std::env::var_os("CODEX_HOME").filter(|s| !s.is_empty()) {
        return Ok(PathBuf::from(dir).join("config.toml"));
    }
    Ok(super::home_dir()?.join(".codex/config.toml"))
}

pub(crate) fn configured_codex_plugins() -> Result<Switches, String> {
    let text = match std::fs::read_to_string(global_config()?) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Switches::new()),
        Err(e) => return Err(format!("Cannot read Codex settings: {e}")),
    };
    // Do not send the config or parser excerpts (which may contain secrets) to the UI.
    let doc: toml::Table = toml::from_str(&text).map_err(|_| "Invalid Codex config.toml")?;
    Ok(doc
        .get("plugins")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flatten()
        .filter(|(id, entry)| valid_codex_plugin_id(id) && entry.is_table())
        .map(|(id, entry)| {
            (
                id.clone(),
                entry
                    .get("enabled")
                    .and_then(toml::Value::as_bool)
                    .unwrap_or(true),
            )
        })
        .collect())
}

// The contribution record triggers sweeps. Only confirmed local library files
// can authorize switches, never values supplied by the repository.
fn choices(project: &Project) -> Result<Switches, String> {
    let mut choices = Switches::new();
    let pending = super::unconfirmed_profiles(project);
    for name in &project.profiles {
        if pending.contains(name) {
            continue;
        }
        let profile = match super::read_project_profile_parsed(name) {
            Ok(profile) => profile,
            Err(err) => {
                if project
                    .profile_contributions
                    .get(name)
                    .is_some_and(|c| !c.codex_plugins.is_empty())
                {
                    return Err(err);
                }
                continue;
            }
        };
        for (id, enabled) in profile.codex_plugins {
            if !valid_codex_plugin_id(&id) {
                return Err(format!("Invalid Codex plugin ID: {id}"));
            }
            *choices.entry(id).or_default() |= enabled;
        }
    }
    Ok(choices)
}

const MARKER: &str = " # automatic:codex-plugin=";

pub(crate) fn sync_codex_plugins(project: &Project, dir: &Path) -> Result<(), String> {
    let path = dir.join(".codex/config.toml");
    let active = project.agents.iter().any(|id| id == "codex");
    let wanted = if active {
        choices(project)?
    } else {
        Switches::new()
    };
    let text = match crate::sync::read_project_text(dir, &path) {
        Ok(text) => text.unwrap_or_default(),
        Err(_) if !active => return Ok(()),
        Err(err) => return Err(err),
    };
    if wanted.is_empty() && !text.contains(MARKER) {
        return Ok(());
    }
    let global = global_config()?;
    if path == global
        || (global.exists()
            && path.exists()
            && path.canonicalize().ok() == global.canonicalize().ok())
    {
        return Err("Refusing to change global Codex settings".into());
    }
    let next = merge(&text, wanted)?;
    if next != text {
        if let Some(reason) = crate::sync::project_write_refusal(dir, &path) {
            return Err(format!("Cannot write Codex plugins: {reason}"));
        }
        super::settings::write_atomically(&path, &next)?;
    }
    Ok(())
}

fn merge(text: &str, mut wanted: Switches) -> Result<String, String> {
    let mut doc = text
        .parse::<DocumentMut>()
        .map_err(|_| "Invalid project .codex/config.toml")?;
    let plugins = doc
        .entry("plugins")
        .or_insert_with(|| {
            let mut table = Table::new();
            table.set_implicit(true);
            Item::Table(table)
        })
        .as_table_mut()
        .ok_or("Expected a [plugins] table")?;
    let mut remove = Vec::new();
    for (key, item) in plugins.iter_mut() {
        let id = key.get();
        let requested = wanted.remove(id);
        let Some(table) = item.as_table_mut() else {
            if requested.is_some() {
                return Err(format!("Expected a plugin table for {id}"));
            }
            continue;
        };
        let Some(item) = table.get_mut("enabled") else {
            if let Some(enabled) = requested {
                table.insert("enabled", marked(enabled, "absent"));
            }
            continue;
        };
        let suffix = item
            .as_value()
            .and_then(|v| v.decor().suffix())
            .and_then(|s| s.as_str())
            .unwrap_or("");
        let (original, prior) = match suffix.rsplit_once(MARKER) {
            Some((comment, state @ ("true" | "false" | "absent" | "new"))) => (comment, state),
            _ if requested.is_none() => continue,
            _ => (
                suffix,
                match item.as_bool() {
                    Some(true) => "true",
                    Some(false) => "false",
                    None => return Err(format!("Invalid enabled value for {id}")),
                },
            ),
        };
        let (enabled, suffix) = match requested {
            Some(value) => (value, format!("{original}{MARKER}{prior}")),
            None if prior == "true" || prior == "false" => (prior == "true", original.to_owned()),
            None => {
                let generated = prior == "new";
                table.remove("enabled");
                if generated && table.is_empty() {
                    remove.push(id.to_owned());
                }
                continue;
            }
        };
        let old = item.as_value().ok_or("Invalid plugin switch")?;
        let mut decor = old.decor().clone();
        decor.set_suffix(suffix);
        *item = toml_edit::value(enabled);
        *item.as_value_mut().unwrap().decor_mut() = decor;
    }
    for id in remove {
        plugins.remove(&id);
    }
    for (id, enabled) in wanted {
        let mut table = Table::new();
        table.insert("enabled", marked(enabled, "new"));
        plugins.insert(&id, Item::Table(table));
    }
    Ok(doc.to_string())
}

fn marked(enabled: bool, prior: &str) -> Item {
    let mut value = toml_edit::Value::from(enabled);
    value.decor_mut().set_suffix(format!("{MARKER}{prior}"));
    Item::Value(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core;
    use std::fs;

    #[test]
    fn inventory_only_returns_plugin_switches_and_rejects_bad_ids() {
        let home = tempfile::tempdir().unwrap();
        core::with_test_home(home.path().to_owned(), || {
            let path = global_config().unwrap();
            assert!(configured_codex_plugins().unwrap().is_empty());
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let original = "model = 'other'\n[plugins.'game@local']\nenabled = false\n[plugins.'bad id']\nenabled = true\n";
            fs::write(&path, original).unwrap();
            assert_eq!(
                configured_codex_plugins().unwrap(),
                Switches::from([("game@local".into(), false)])
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
            let bad = r#"{"name":"bad","codex_plugins":{"bad@id@local":true}}"#;
            assert!(core::save_project_profile("bad", bad).is_err());
            assert!(core::read_project_profile("bad").is_err());
        });
    }

    #[test]
    fn pending_profile_and_forged_contribution_cannot_authorize_plugins() {
        let home = tempfile::tempdir().unwrap();
        core::with_test_home(home.path().to_owned(), || {
            let raw = r#"{"name":"play","codex_plugins":{"game@local":true}}"#;
            core::save_project_profile("play", raw).unwrap();
            let mut project = Project {
                profiles: vec!["play".into()],
                ..Default::default()
            };
            project
                .profile_contributions
                .entry("play".into())
                .or_default()
                .codex_plugins
                .insert("other@local".into(), true);
            assert!(choices(&project).unwrap().is_empty());
            core::accept_profile(&mut project, "play");
            assert_eq!(
                choices(&project).unwrap(),
                Switches::from([("game@local".into(), true)])
            );
        });
    }

    #[test]
    fn restores_user_settings_and_preserves_unrelated_content() {
        let text = "[plugins.'old@local']\nenabled = false # keep\nother = 42\n\n[plugins.'own@local']\nenabled = true\n\n[mcp_servers.demo]\ncommand = 'demo'\n";
        let wanted = Switches::from([("new@local".into(), false), ("old@local".into(), true)]);
        let once = merge(text, wanted.clone()).unwrap();
        assert_eq!(once, merge(&once, wanted).unwrap());
        let doc: toml::Table = toml::from_str(&once).unwrap();
        assert_eq!(doc["plugins"]["old@local"]["enabled"].as_bool(), Some(true));
        assert_eq!(
            doc["plugins"]["new@local"]["enabled"].as_bool(),
            Some(false)
        );
        assert_eq!(merge(&once, Switches::new()).unwrap(), text);
    }

    #[test]
    fn malformed_managed_toml_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".codex/config.toml");
        let broken = format!("invalid [ {MARKER}new");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, &broken).unwrap();
        let project = Project {
            agents: vec!["codex".into()],
            ..Default::default()
        };
        assert!(sync_codex_plugins(&project, dir.path()).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), broken);
    }
}
