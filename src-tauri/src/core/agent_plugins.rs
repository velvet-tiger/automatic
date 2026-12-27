use super::claude_settings_file::{hold_settings_writes, load, write_root, Permissions};
use super::project_profiles::{profile_plugin_choices, PluginHost};
use super::{Project, ProjectMode};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

type Inventory = BTreeMap<String, Option<bool>>;
pub(crate) const OPENCODE_BUILTINS: [&str; 2] = ["opencode.plan", "opencode.agent"];
pub(super) const PI_BUILTINS: [&str; 4] = [
    "builtin:mcp",
    "builtin:llama.cpp",
    "builtin:codemode",
    "builtin:tool-search",
];

pub(super) fn valid_extension_name(id: &str) -> bool {
    id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

pub(super) fn valid_droid_plugin(id: &str) -> bool {
    let id = if let Some(scoped) = id.strip_prefix('@') {
        let Some((scope, rest)) = scoped.split_once('/') else {
            return false;
        };
        if !valid_extension_name(scope) {
            return false;
        }
        rest
    } else {
        id
    };
    let mut parts = id.split('@');
    matches!(parts.clone().count(), 2 | 3) && parts.all(valid_extension_name)
}

fn entries(dir: &Path) -> Result<Vec<fs::DirEntry>, String> {
    match fs::read_dir(dir) {
        Ok(items) => items.collect::<Result<_, _>>().map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.to_string()),
    }
}

pub(crate) fn configured_droid_plugins() -> Result<Inventory, String> {
    let dir = super::home_dir()?.join(".factory");
    let mut result = Inventory::new();
    for file in entries(&dir.join("plugins/installed_plugins"))? {
        let path = file.path();
        if path.extension().is_some_and(|e| e == "json") && path.is_file() && !path.is_symlink() {
            if let Some(id) = load(&path)?
                .root
                .get("pluginId")
                .and_then(Value::as_str)
                .filter(|id| valid_droid_plugin(id))
            {
                result.insert(id.to_string(), None);
            }
        }
    }
    for name in ["settings.json", "settings.local.json"] {
        if let Some(plugins) = load(&dir.join(name))?.root.get("enabledPlugins") {
            for (id, v) in plugins.as_object().ok_or("Invalid Droid enabledPlugins")? {
                if valid_droid_plugin(id) {
                    result.insert(
                        id.clone(),
                        Some(v.as_bool().ok_or("Invalid Droid enabledPlugins value")?),
                    );
                }
            }
        }
    }
    Ok(result)
}

fn gemini_dir() -> Result<PathBuf, String> {
    #[cfg(not(test))]
    if let Some(home) = std::env::var_os("GEMINI_CLI_HOME").filter(|s| !s.is_empty()) {
        let home = PathBuf::from(home);
        if !home.is_absolute() {
            return Err("GEMINI_CLI_HOME must be absolute".into());
        }
        return Ok(home.join(".gemini/extensions"));
    }
    Ok(super::home_dir()?.join(".gemini/extensions"))
}

pub(crate) fn configured_gemini_plugins() -> Result<Inventory, String> {
    let mut result = Inventory::new();
    for item in entries(&gemini_dir()?)? {
        let dir = item.path();
        let id = item.file_name().to_string_lossy().into_owned();
        if valid_extension_name(&id)
            && (dir.join("gemini-extension.json").is_file()
                || dir.join(".gemini-extension-install.json").is_file())
        {
            result.insert(id, None);
        }
    }
    Ok(result)
}

pub(crate) fn configured_pi_plugins() -> Result<Inventory, String> {
    let dir = crate::agent::pi_agent_dir().ok_or("Cannot resolve Pi settings")?;
    let settings = load(&dir.join("settings.json"))?;
    let mut result = Inventory::new();
    for id in PI_BUILTINS {
        let mut state = Some(true);
        if let Some(rules) = settings.root.get("extensions") {
            for rule in rules.as_array().ok_or("Invalid Pi extensions")? {
                let s = rule.as_str().ok_or("Invalid Pi extension")?;
                if s.strip_prefix('+') == Some(id) {
                    state = Some(true)
                } else if s.strip_prefix('-') == Some(id) {
                    state = Some(false)
                } else if s.starts_with('!') {
                    state = None
                }
            }
        }
        result.insert(id.to_string(), state);
    }
    Ok(result)
}

pub(crate) fn sync_agent_plugins(project: &Project, dir: &Path) -> Result<(), String> {
    super::sync_claude_plugins(project, dir)?;
    super::claude_plugins::sync_enabled_plugins(project, dir, PluginHost::Droid)?;
    sync_rules(project, dir, PluginHost::Pi)?;
    sync_rules(project, dir, PluginHost::OpenCode)?;
    if !matches!(project.mode, ProjectMode::Silent) {
        sync_rules(project, dir, PluginHost::Gemini)?;
    }
    Ok(())
}

// Gemini's override parser uses forward slashes and wraps Windows drive paths
// in slashes. An exact rule leaves nested workspaces independent.
fn workspace_rule(folder: &Path) -> Result<String, String> {
    let raw = folder.to_str().ok_or("Invalid Gemini workspace path")?;
    #[cfg(windows)]
    let raw = raw.strip_prefix(r"\\?\").unwrap_or(raw).replace('\\', "/");
    if folder.parent().is_none()
        || raw.contains('*')
        || raw.starts_with("UNC/")
        || raw.contains('\\')
    {
        return Err("Unsupported Gemini workspace path".into());
    }
    Ok(format!("/{}/", raw.trim_matches('/')))
}

fn rule_list<'a>(
    root: &'a mut Map<String, Value>,
    key: &str,
) -> Result<&'a mut Vec<Value>, String> {
    let rules = root
        .entry(key)
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or("Expected an extension rule array")?;
    if !rules.iter().all(|v| {
        v.is_string() || (key == "plugins" && v.get("package").is_some_and(Value::is_string))
    }) {
        return Err("Invalid extension rule".into());
    }
    Ok(rules)
}

// These clients take the last matching directive. Remember only our appended
// rule, so edits to other rules and switches in other workspaces survive.
fn sync_rules(project: &Project, dir: &Path, host: PluginHost) -> Result<(), String> {
    let (agent, field) = match host {
        PluginHost::Pi => ("pi", "extensions"),
        PluginHost::OpenCode => ("opencode", "plugins"),
        PluginHost::Gemini => ("gemini", "overrides"),
        _ => unreachable!(),
    };
    let pi = matches!(host, PluginHost::Pi);
    let gemini = matches!(host, PluginHost::Gemini);
    let active = project
        .agents
        .iter()
        .any(|id| id == agent || (pi && id == "thinkrail"));
    let wanted = if active {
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
    let prior = load(&record)?;
    if wanted.is_empty() && prior.root.is_empty() {
        return Ok(());
    }
    let (path, scope) = if !gemini {
        (
            dir.join(if pi {
                ".pi/settings.json"
            } else {
                "opencode.json"
            }),
            String::new(),
        )
    } else {
        let base = gemini_dir()?;
        if !base.is_dir() && !wanted.is_empty() {
            return Err("Install the Gemini CLI extension before syncing".into());
        }
        (
            base.join("extension-enablement.json"),
            workspace_rule(&folder)?,
        )
    };
    if path.is_symlink() || path.parent().is_some_and(Path::is_symlink) {
        return Err(format!("Refusing linked {agent} settings"));
    }
    if !gemini {
        if let Some(reason) = crate::sync::project_write_refusal(dir, &path) {
            return Err(reason);
        }
    }
    if matches!(host, PluginHost::OpenCode) {
        let home = super::home_dir()?;
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        if [home, config.join("opencode")]
            .iter()
            .any(|p| p.canonicalize().is_ok_and(|p| p == folder))
        {
            return Err("Cannot write OpenCode user settings as project settings".into());
        }
    }
    if pi {
        let user = crate::agent::pi_agent_dir().ok_or("Cannot resolve Pi settings")?;
        if user == dir.join(".pi")
            || user == folder.join(".pi")
            || user.canonicalize().is_ok_and(|p| p == folder.join(".pi"))
        {
            return Err("Cannot write Pi user settings as project settings".into());
        }
    }
    let settings = load(&path)?;
    let mut root = settings.root.clone();
    let mut next = Map::new();
    let ids = prior
        .root
        .keys()
        .chain(wanted.keys())
        .collect::<std::collections::BTreeSet<_>>();
    for id in ids {
        host.validate(id)?;
        let target = if !gemini {
            &mut root
        } else {
            root.entry(id.clone())
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .ok_or("Invalid Gemini extension settings")?
        };
        let rules = rule_list(target, field)?;
        let directive = |on: bool| {
            if pi {
                format!("{}{id}", if on { "+" } else { "-" })
            } else if gemini {
                format!("{}{scope}", if on { "" } else { "!" })
            } else {
                format!("{}{id}", if on { "" } else { "-" })
            }
        };
        let mut index = None;
        if let Some(old) = prior.root.get(id) {
            let rule = directive(old.as_bool().ok_or("Invalid extension restore record")?);
            if let Some(i) = rules.iter().rposition(|v| v == &rule) {
                rules.remove(i);
                index = Some(i);
            }
        }
        if let Some(on) = wanted.get(id) {
            let rule = Value::String(directive(*on));
            if rules.last() != Some(&rule) {
                rules.insert(index.unwrap_or(rules.len()), rule);
                next.insert(id.clone(), Value::Bool(*on));
            }
        }
        if rules.is_empty() {
            target.remove(field);
            if gemini && target.is_empty() {
                root.remove(id);
            }
        }
    }
    if root != settings.root {
        write_root(&path, &root, settings.text.as_deref(), Permissions::Keep)?;
    }
    if next != prior.root {
        if let Err(error) = write_root(&record, &next, prior.text.as_deref(), Permissions::Keep) {
            if root != settings.root {
                let current = load(&path)?;
                if current.root == root {
                    write_root(
                        &path,
                        &settings.root,
                        current.text.as_deref(),
                        Permissions::Keep,
                    )?;
                }
            }
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core;

    fn write(path: &Path, data: Value) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data.to_string()).unwrap();
    }

    fn project(dir: &Path, agent: &str) -> Project {
        Project {
            name: agent.into(),
            directory: dir.display().to_string(),
            agents: vec![agent.into()],
            profiles: vec!["base".into()],
            ..Default::default()
        }
    }

    #[test]
    fn inventories_and_validation_respect_host_formats() {
        let home = tempfile::tempdir().unwrap();
        core::with_test_home(home.path().to_owned(), || {
            let dir = home.path().join(".factory");
            write(
                &dir.join("plugins/installed_plugins/local.json"),
                json!({"pluginId":"@org/tool@market@v1","entry":{"installPath":"private"}}),
            );
            write(
                &dir.join("settings.json"),
                json!({"enabledPlugins":{"game@local":true}}),
            );
            write(
                &dir.join("settings.local.json"),
                json!({"enabledPlugins":{"game@local":false}}),
            );
            assert_eq!(
                configured_droid_plugins().unwrap(),
                BTreeMap::from([
                    ("@org/tool@market@v1".into(), None),
                    ("game@local".into(), Some(false))
                ])
            );
            write(
                &gemini_dir()
                    .unwrap()
                    .join("demo/.gemini-extension-install.json"),
                json!({"type":"link"}),
            );
            assert_eq!(
                configured_gemini_plugins().unwrap(),
                BTreeMap::from([("demo".into(), None)])
            );
            write(
                &home.path().join(".pi/agent/settings.json"),
                json!({"extensions":["-builtin:mcp"]}),
            );
            assert_eq!(configured_pi_plugins().unwrap()["builtin:mcp"], Some(false));
            for (host, id) in [
                ("pi_plugins", "./untrusted.js"),
                ("gemini_plugins", "!*"),
                ("droid_plugins", "../x@y"),
            ] {
                assert!(core::save_project_profile(
                    "bad",
                    &json!({"name":"bad",(host):{(id):true}}).to_string()
                )
                .is_err());
            }
        });
    }

    #[test]
    fn confirmed_profiles_restore_previous_rules_and_keep_other_workspaces() {
        let home = tempfile::tempdir().unwrap();
        core::with_test_home(home.path().to_owned(), || {
            let dir = home.path().join("one");
            let other = home.path().join("two");
            fs::create_dir_all(&other).unwrap();
            let droid = dir.join(".factory/settings.local.json");
            let pi = dir.join(".pi/settings.json");
            let gem = gemini_dir().unwrap().join("extension-enablement.json");
            write(
                &droid,
                json!({"enabledPlugins":{"a@local":true},"custom":1}),
            );
            write(
                &pi,
                json!({"extensions":["+builtin:mcp","personal.js"],"theme":"light"}),
            );
            write(&gem, json!({"demo":{"overrides":["!/*","/personal/*"]}}));
            let before = [&droid, &pi, &gem].map(|path| load(path).unwrap().root);
            let mut a = project(&dir, "thinkrail");
            a.agents.extend(["gemini".into(), "droid".into()]);
            let mut b = project(&other, "gemini");
            core::save_project_profile("base",&json!({"name":"base","droid_plugins":{"a@local":false},"pi_plugins":{"builtin:mcp":false},"gemini_plugins":{"demo":true}}).to_string()).unwrap();
            sync_agent_plugins(&a, &dir).unwrap();
            assert_eq!(
                [&droid, &pi, &gem].map(|path| load(path).unwrap().root),
                before
            );
            core::accept_profile(&mut a, "base");
            core::accept_profile(&mut b, "base");
            sync_agent_plugins(&a, &dir).unwrap();
            sync_agent_plugins(&b, &other).unwrap();
            let saved = fs::read(&gem).unwrap();
            sync_agent_plugins(&a, &dir).unwrap();
            assert_eq!(fs::read(&gem).unwrap(), saved);
            assert_eq!(
                load(&gem).unwrap().root["demo"]["overrides"]
                    .as_array()
                    .unwrap()
                    .len(),
                4
            );
            assert_eq!(load(&pi).unwrap().root["extensions"][2], "-builtin:mcp");
            assert_eq!(
                load(&droid).unwrap().root["enabledPlugins"]["a@local"],
                false
            );
            a.agents.clear();
            sync_agent_plugins(&a, &dir).unwrap();
            assert_eq!(
                load(&gem).unwrap().root["demo"]["overrides"][2],
                workspace_rule(&other.canonicalize().unwrap()).unwrap()
            );
            b.profiles.clear();
            sync_agent_plugins(&b, &other).unwrap();
            assert_eq!(
                [&droid, &pi, &gem].map(|path| load(path).unwrap().root),
                before
            );
        });
    }

    #[test]
    fn opencode_preserves_package_objects_and_existing_directives() {
        let home = tempfile::tempdir().unwrap();
        core::with_test_home(home.path().to_owned(), || {
            let dir = home.path().join("sample");
            let path = dir.join("opencode.json");
            let before = json!({"plugins":[{"package":"test","options":{"x":4}},"-opencode.plan"],"model":"test"});
            write(&path, before.clone());
            let mut p = project(&dir, "opencode");
            core::save_project_profile(
                "base",
                &json!({"name":"base","opencode_plugins":{"opencode.plan":true}}).to_string(),
            )
            .unwrap();
            core::accept_profile(&mut p, "base");
            sync_agent_plugins(&p, &dir).unwrap();
            assert_eq!(load(&path).unwrap().root["plugins"][2], "opencode.plan");
            p.agents.clear();
            sync_agent_plugins(&p, &dir).unwrap();
            assert_eq!(Value::Object(load(&path).unwrap().root), before);
            assert!(PluginHost::OpenCode
                .validate("opencode.config.policy")
                .is_err());
        });
    }

    #[test]
    fn unavailable_restore_record_leaves_the_project_unchanged() {
        let home = tempfile::tempdir().unwrap();
        core::with_test_home(home.path().to_owned(), || {
            let dir = home.path().join("sample");
            let path = dir.join(".pi/settings.json");
            write(&path, json!({"extensions":["personal.js"]}));
            let mut p = project(&dir, "pi");
            core::save_project_profile(
                "base",
                &json!({"name":"base","pi_plugins":{"builtin:mcp":false}}).to_string(),
            )
            .unwrap();
            core::accept_profile(&mut p, "base");
            write(
                &core::get_automatic_dir()
                    .unwrap()
                    .join("pi-plugin-overrides"),
                json!({}),
            );
            assert!(sync_agent_plugins(&p, &dir).is_err());
            assert_eq!(
                load(&path).unwrap().root["extensions"],
                json!(["personal.js"])
            );
        });
    }

    #[test]
    fn malformed_and_silent_settings_never_change_live_extensions() {
        let home = tempfile::tempdir().unwrap();
        core::with_test_home(home.path().to_owned(), || {
            let dir = home.path().join("sample");
            let pi = dir.join(".pi/settings.json");
            let gem = gemini_dir().unwrap().join("extension-enablement.json");
            write(&pi, json!({"extensions":{"bad":1}}));
            write(&gem, json!({"demo":{"overrides":[42]}}));
            let mut p = project(&dir, "gemini");
            core::save_project_profile("base",&json!({"name":"base","pi_plugins":{"builtin:mcp":false},"gemini_plugins":{"demo":true}}).to_string()).unwrap();
            core::accept_profile(&mut p, "base");
            assert!(sync_agent_plugins(&p, &dir).is_err());
            p.agents.push("pi".into());
            assert!(sync_agent_plugins(&p, &dir).is_err());
            p.mode = ProjectMode::Silent;
            crate::sync::sync_to_directory(&mut p).unwrap();
            assert_eq!(load(&pi).unwrap().root["extensions"]["bad"], 1);
            assert_eq!(load(&gem).unwrap().root["demo"]["overrides"][0], 42);
            assert_eq!(
                load(&dir.join(".automatic/silent/.pi/settings.json"))
                    .unwrap()
                    .root["extensions"][0],
                "-builtin:mcp"
            );
        });
    }
}
