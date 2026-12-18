//! User-level config in the folders of extra agent plans.
//!
//! An extra plan of Claude Code or Codex is a folder Automatic made (see
//! `agent_sessions::setup`), which the CLI uses as its whole user folder
//! (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`). Global sync writes the same
//! user-level config there as into the default folder, so a session on a
//! plan gets the user's MCP servers, folders and rules:
//!
//! - global MCP entries (`sync::global_mcp`),
//! - Claude Code's writable folders (`core::claude_dirs`),
//! - Codex's `rules/` folder and `hooks.json`, mirrored here,
//! - Claude Code's default user settings, layered at launch with
//!   `--settings` ([`claude_default_settings_layer`]).
//!
//! The custom gateway's `env` block is never written into a plan folder:
//! plans exist to bill the plan, and sessions remove base URLs and keys.
//!
//! A plan folder that is missing is skipped with a warning and never made
//! again here. Every write stays inside the plan folder.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::agent_sessions::setup;
use crate::agent_sessions::AgentKind;
use crate::core::AgentPlan;

use super::helpers::{read_project_text, write_project_file};

/// The agent sessions kind for Automatic agent id `agent_id`, when its CLI
/// can run on extra plans.
pub(crate) fn plan_kind(agent_id: &str) -> Option<AgentKind> {
    match agent_id {
        "claude" => Some(AgentKind::Claude),
        "codex" => Some(AgentKind::Codex),
        _ => None,
    }
}

/// `kind`'s extra plans whose folders sync may write. A plan whose folder
/// is missing or cannot be used is logged and left out, and its folder is
/// not made again. Settings that cannot be read give none, with a log line.
pub(crate) fn plan_homes(kind: AgentKind) -> Vec<(AgentPlan, PathBuf)> {
    let settings = match crate::core::read_settings() {
        Ok(settings) => settings,
        Err(e) => {
            eprintln!("[automatic] sync: could not read the {} plans: {}", kind.label(), e);
            return Vec::new();
        }
    };
    setup::cli_settings(&settings, kind)
        .plans
        .iter()
        .filter_map(|plan| usable_home(kind, plan).map(|home| (plan.clone(), home)))
        .collect()
}

/// `plan`'s folder, when sync may write it. Logs why not otherwise.
pub(crate) fn usable_home(kind: AgentKind, plan: &AgentPlan) -> Option<PathBuf> {
    match setup::check_plan_folder(kind, plan) {
        Ok(()) => Some(PathBuf::from(&plan.home)),
        Err(e) => {
            eprintln!("[automatic] sync: skipped a plan folder: {}", e);
            None
        }
    }
}

// ── Codex rules and hooks ──────────────────────────────────────────────────

/// The file in a Codex plan folder that lists what Automatic mirrored
/// there, so only those files are ever removed.
const CODEX_MIRROR_RECORD: &str = ".automatic-mirror.json";
const CODEX_RULES_DIR: &str = "rules";
const CODEX_HOOKS_FILE: &str = "hooks.json";
/// The most a mirrored file may hold.
const MAX_MIRRORED_BYTES: u64 = 4 * 1024 * 1024;

/// Codex's default user folder: `~/.codex`.
pub(crate) fn codex_default_home() -> Result<PathBuf, String> {
    Ok(crate::core::home_dir()?.join(".codex"))
}

/// The files Codex reads from its user folder for rules and hooks, as paths
/// relative to it, with their content: each regular file directly in
/// `rules/`, and `hooks.json`. Links, folders and other files are left out.
/// Reads `default_home`.
pub(crate) fn codex_default_files(default_home: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut files = BTreeMap::new();
    let rules = default_home.join(CODEX_RULES_DIR);
    match fs::read_dir(&rules) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry.map_err(|e| format!("Could not read {}: {}", rules.display(), e))?;
                let name = entry.file_name().to_string_lossy().into_owned();
                if !crate::agent::is_plain_file_name(&name) {
                    continue;
                }
                if let Some(bytes) = read_regular(&entry.path())? {
                    files.insert(format!("{}/{}", CODEX_RULES_DIR, name), bytes);
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Could not read {}: {}", rules.display(), e)),
    }
    if let Some(bytes) = read_regular(&default_home.join(CODEX_HOOKS_FILE))? {
        files.insert(CODEX_HOOKS_FILE.to_string(), bytes);
    }
    Ok(files)
}

/// The bytes of the regular file at `path`, or `None` when nothing, a link
/// or something other than a file is there.
fn read_regular(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {
            if meta.len() > MAX_MIRRORED_BYTES {
                return Err(format!("{} is larger than {} bytes", path.display(), MAX_MIRRORED_BYTES));
            }
            fs::read(path).map(Some).map_err(|e| format!("Could not read {}: {}", path.display(), e))
        }
        Ok(_) => Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Could not read {}: {}", path.display(), e)),
    }
}

/// The relative paths Automatic mirrored into `plan_home` last time.
fn mirrored_before(plan_home: &Path) -> BTreeSet<String> {
    let path = plan_home.join(CODEX_MIRROR_RECORD);
    match read_project_text(plan_home, &path) {
        Ok(Some(text)) => serde_json::from_str::<Vec<String>>(&text)
            .map(|names| names.into_iter().filter(|n| is_mirror_path(n)).collect())
            .unwrap_or_default(),
        Ok(None) => BTreeSet::new(),
        Err(e) => {
            eprintln!("[automatic] sync: could not read {}: {}", path.display(), e);
            BTreeSet::new()
        }
    }
}

/// Whether `relative` is a path the mirror may write or remove: `hooks.json`
/// or a plain file name in `rules/`. A record edited by hand cannot name
/// anything else, such as `auth.json` or `sessions/`.
fn is_mirror_path(relative: &str) -> bool {
    relative == CODEX_HOOKS_FILE
        || relative
            .strip_prefix("rules/")
            .is_some_and(crate::agent::is_plain_file_name)
}

/// Make `plan_home`'s Codex rules and hooks match `default_home`'s: write
/// each default file that differs, and remove each file mirrored before that
/// the default no longer has. Nothing else in the plan folder is touched:
/// not `auth.json`, `sessions/`, `config.toml` or a rules file the mirror
/// never wrote. Every write is checked to stay inside the plan folder.
pub(crate) fn mirror_codex_defaults(default_home: &Path, plan_home: &Path) -> Result<(), String> {
    let wanted = codex_default_files(default_home)?;
    let before = mirrored_before(plan_home);
    for (relative, bytes) in &wanted {
        let path = plan_home.join(relative);
        if read_regular(&path).ok().flatten().as_deref() == Some(bytes.as_slice()) {
            continue;
        }
        write_project_file(plan_home, &path, bytes)?;
    }
    for relative in before.iter().filter(|r| !wanted.contains_key(*r)) {
        let path = plan_home.join(relative);
        if let Some(reason) = super::helpers::project_write_refusal(plan_home, &path) {
            eprintln!("[automatic] sync: not removing {}: {}", path.display(), reason);
            continue;
        }
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Could not remove {}: {}", path.display(), e)),
        }
    }
    let names: Vec<&String> = wanted.keys().collect();
    let record = serde_json::to_string_pretty(&names).map_err(|e| e.to_string())?;
    let record_path = plan_home.join(CODEX_MIRROR_RECORD);
    if read_regular(&record_path).ok().flatten().as_deref() != Some(record.as_bytes()) {
        write_project_file(plan_home, &record_path, record)?;
    }
    Ok(())
}

/// How `plan_home`'s Codex rules and hooks differ from `default_home`'s,
/// one sentence each. Empty when they match. Reads only.
pub(crate) fn codex_mirror_drift(default_home: &Path, plan_home: &Path) -> Vec<String> {
    let wanted = match codex_default_files(default_home) {
        Ok(files) => files,
        Err(e) => return vec![e],
    };
    let mut problems = Vec::new();
    for (relative, bytes) in &wanted {
        match read_regular(&plan_home.join(relative)) {
            Ok(Some(found)) if &found == bytes => {}
            Ok(Some(_)) => problems.push(format!("{} differs from the Default plan's", relative)),
            Ok(None) => problems.push(format!("{} is missing", relative)),
            Err(e) => problems.push(e),
        }
    }
    for relative in mirrored_before(plan_home).iter().filter(|r| !wanted.contains_key(*r)) {
        if plan_home.join(relative).exists() {
            problems.push(format!("{} was removed from the Default plan but is still here", relative));
        }
    }
    problems
}

// ── Claude Code default settings layer ─────────────────────────────────────

/// The file in a Claude Code plan folder that holds the Default plan's
/// user settings, passed with `--settings` at each launch on the plan.
pub(crate) const CLAUDE_DEFAULT_LAYER: &str = "automatic-default-settings.json";

/// Top-level keys of Claude Code's user settings left out of the layer,
/// because each can change the account, provider or billing a plan session
/// uses. From the settings schema in Claude Code 2.1.332 and `claude
/// --help`:
///
/// - `env`: can set API keys, base URLs and the Bedrock/Vertex/Foundry switches.
/// - `apiKeyHelper`, `awsCredentialExport`, `awsAuthRefresh`,
///   `gcpAuthRefresh`: supply credentials for the API or a cloud provider.
/// - `proxyAuthHelper`: supplies a proxy credential.
/// - `forceLoginMethod`, `forceLoginOrgUUID`: pin the login to one method
///   or organisation, which a plan of another organisation would fail.
/// - `xaaIdp`: an identity provider for sign-in.
/// - `modelCatalogUrl`: where models are listed from.
/// - `allowNestedModelAccessUnderForceLogin`: borrows a runner's model access.
pub(crate) const CLAUDE_ACCOUNT_KEYS: &[&str] = &[
    "env",
    "apiKeyHelper",
    "awsCredentialExport",
    "awsAuthRefresh",
    "gcpAuthRefresh",
    "proxyAuthHelper",
    "forceLoginMethod",
    "forceLoginOrgUUID",
    "xaaIdp",
    "modelCatalogUrl",
    "allowNestedModelAccessUnderForceLogin",
];

/// The Default plan's user settings in `default_text` (`None`: no file),
/// without [`CLAUDE_ACCOUNT_KEYS`]. A file that is not a JSON object is an
/// error, so the user's deny rules and hooks are never dropped in silence.
pub(crate) fn claude_default_layer(default_text: Option<&str>, default_path: &Path) -> Result<Map<String, Value>, String> {
    let Some(text) = default_text else { return Ok(Map::new()) };
    let value: Value = serde_json::from_str(text).map_err(|e| {
        format!(
            "{} is not valid JSON (line {}), so its rules and hooks cannot be applied to a plan session. Fix the file, then start the session again.",
            default_path.display(),
            e.line()
        )
    })?;
    let Value::Object(mut root) = value else {
        return Err(format!(
            "{} does not hold a JSON object, so its rules and hooks cannot be applied to a plan session. Fix the file, then start the session again.",
            default_path.display()
        ));
    };
    for key in CLAUDE_ACCOUNT_KEYS {
        root.remove(*key);
    }
    Ok(root)
}

/// Write the Default plan's user settings, without the account keys, to
/// `<plan home>/automatic-default-settings.json`, readable only by the
/// user, and return its path for `--settings`. Reads the default user
/// settings file at `default_path`; a missing file writes `{}`. Refuses
/// when that file does not parse.
pub(crate) fn claude_default_settings_layer(default_path: &Path, plan_home: &Path) -> Result<PathBuf, String> {
    let text = match fs::read_to_string(default_path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("Could not read {}: {}", default_path.display(), e)),
    };
    let layer = claude_default_layer(text.as_deref(), default_path)?;
    let rendered = serde_json::to_string_pretty(&Value::Object(layer)).map_err(|e| e.to_string())?;
    let path = plan_home.join(CLAUDE_DEFAULT_LAYER);
    write_project_file(plan_home, &path, rendered)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("Could not make {} private: {}", path.display(), e))?;
    }
    Ok(path)
}

/// Prepare `plan`'s folder for a launch of `kind` and return the arguments
/// the CLI needs for it: for Claude Code, `--settings` with the Default
/// plan's user settings layered on; for Codex, none, after its rules and
/// hooks are mirrored. Refuses when the folder cannot be used.
pub(crate) fn prepare_plan_launch(kind: AgentKind, plan: &AgentPlan) -> Result<Vec<String>, String> {
    setup::check_plan_folder(kind, plan)?;
    let home = Path::new(&plan.home);
    match kind {
        AgentKind::Claude => {
            let default_path = crate::core::claude_user_settings_path()?;
            let layer = claude_default_settings_layer(&default_path, home)?;
            Ok(vec!["--settings".into(), layer.to_string_lossy().into_owned()])
        }
        AgentKind::Codex => {
            mirror_codex_defaults(&codex_default_home()?, home)?;
            Ok(Vec::new())
        }
    }
}

/// Bring `plan`'s folder up to date with the user-level config, as global
/// sync would: its global MCP entries, Claude Code's writable folders, and
/// Codex's rules and hooks. For a plan that was just added. Returns the
/// steps that failed; the others still ran.
pub fn sync_new_plan(kind: AgentKind, plan: &AgentPlan) -> Vec<String> {
    let mut errors = Vec::new();
    if usable_home(kind, plan).is_none() {
        return errors;
    }
    if let Err(e) = super::global_mcp::apply_global_mcp_to_plan(kind.id(), &plan.id) {
        errors.push(e);
    }
    match kind {
        AgentKind::Claude => {
            if let Err(e) = crate::core::mirror_user_directories_to_plans() {
                errors.push(e);
            }
        }
        AgentKind::Codex => {
            if let Err(e) = codex_default_home().and_then(|default| mirror_codex_defaults(&default, Path::new(&plan.home))) {
                errors.push(e);
            }
        }
    }
    errors
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn codex_rules_and_hooks_are_mirrored_and_only_mirrored_files_removed() {
        let default = tempfile::tempdir().unwrap();
        let plan = tempfile::tempdir().unwrap();
        write(&default.path().join("rules/default.rules"), "prefix_rule(pattern=[\"git\"], decision=\"allow\")\n");
        write(&default.path().join("rules/team.rules"), "team\n");
        write(&default.path().join("hooks.json"), "{\"hooks\":{}}\n");
        write(&plan.path().join("auth.json"), "secret");
        write(&plan.path().join("config.toml"), "model = \"x\"\n");
        write(&plan.path().join("rules/plan-own.rules"), "own\n");

        mirror_codex_defaults(default.path(), plan.path()).unwrap();
        assert_eq!(fs::read_to_string(plan.path().join("rules/team.rules")).unwrap(), "team\n");
        assert_eq!(fs::read_to_string(plan.path().join("hooks.json")).unwrap(), "{\"hooks\":{}}\n");
        assert!(codex_mirror_drift(default.path(), plan.path()).is_empty());

        // Running it again writes nothing.
        let modified = fs::metadata(plan.path().join("rules/team.rules")).unwrap().modified().unwrap();
        mirror_codex_defaults(default.path(), plan.path()).unwrap();
        assert_eq!(fs::metadata(plan.path().join("rules/team.rules")).unwrap().modified().unwrap(), modified);

        // A change in a plan's copy is drift, and the next mirror puts it back.
        write(&plan.path().join("rules/team.rules"), "edited\n");
        let drift = codex_mirror_drift(default.path(), plan.path());
        assert!(drift.iter().any(|p| p.contains("rules/team.rules")), "{:?}", drift);

        // A file gone from the default goes from the plan; the plan's own stays.
        fs::remove_file(default.path().join("rules/team.rules")).unwrap();
        fs::remove_file(default.path().join("hooks.json")).unwrap();
        assert!(!codex_mirror_drift(default.path(), plan.path()).is_empty());
        mirror_codex_defaults(default.path(), plan.path()).unwrap();
        assert!(!plan.path().join("rules/team.rules").exists());
        assert!(!plan.path().join("hooks.json").exists());
        assert!(plan.path().join("rules/plan-own.rules").exists());
        assert_eq!(fs::read_to_string(plan.path().join("auth.json")).unwrap(), "secret");
        assert_eq!(fs::read_to_string(plan.path().join("config.toml")).unwrap(), "model = \"x\"\n");
        assert!(codex_mirror_drift(default.path(), plan.path()).is_empty());
    }

    #[test]
    fn a_hand_edited_mirror_record_cannot_remove_other_files() {
        let default = tempfile::tempdir().unwrap();
        let plan = tempfile::tempdir().unwrap();
        write(&plan.path().join("auth.json"), "secret");
        write(&plan.path().join(CODEX_MIRROR_RECORD), r#"["auth.json","rules/../auth.json","sessions"]"#);
        mirror_codex_defaults(default.path(), plan.path()).unwrap();
        assert!(plan.path().join("auth.json").exists());
    }

    #[test]
    fn the_default_layer_drops_account_keys_and_keeps_rules_and_hooks() {
        let default = tempfile::tempdir().unwrap();
        let plan = tempfile::tempdir().unwrap();
        let settings = default.path().join("settings.json");
        write(
            &settings,
            r#"{"env":{"ANTHROPIC_BASE_URL":"https://gateway"},"apiKeyHelper":"/bin/key","forceLoginOrgUUID":"x",
               "permissions":{"deny":["Bash(rm:*)"]},"hooks":{"PreToolUse":[]},"model":"opus"}"#,
        );
        let path = claude_default_settings_layer(&settings, plan.path()).unwrap();
        assert_eq!(path, plan.path().join(CLAUDE_DEFAULT_LAYER));
        let layer: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        for key in CLAUDE_ACCOUNT_KEYS {
            assert!(layer.get(*key).is_none(), "{} is dropped", key);
        }
        assert_eq!(layer["permissions"]["deny"][0], "Bash(rm:*)");
        assert!(layer.get("hooks").is_some() && layer.get("model").is_some());
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);

        // No default file gives an empty layer.
        fs::remove_file(&settings).unwrap();
        claude_default_settings_layer(&settings, plan.path()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap().trim(), "{}");

        // A default file that does not parse refuses, rather than drop its deny rules.
        write(&settings, "{ not json");
        let err = claude_default_settings_layer(&settings, plan.path()).unwrap_err();
        assert!(err.contains("not valid JSON"), "{}", err);
    }

    #[test]
    fn a_launch_on_a_plan_gets_the_default_layer_or_the_mirror() {
        let _home = crate::core::temp_test_home();
        let claude = setup::add_plan(AgentKind::Claude, "Work").unwrap();
        let args = prepare_plan_launch(AgentKind::Claude, &claude).unwrap();
        assert_eq!(args, vec!["--settings".to_string(), Path::new(&claude.home).join(CLAUDE_DEFAULT_LAYER).to_string_lossy().into_owned()]);

        write(&codex_default_home().unwrap().join("hooks.json"), "{}");
        let codex = setup::add_plan(AgentKind::Codex, "Work").unwrap();
        // Adding the plan mirrored it already; a launch keeps it current.
        assert!(Path::new(&codex.home).join("hooks.json").exists());
        write(&codex_default_home().unwrap().join("hooks.json"), "{\"changed\":true}");
        assert!(prepare_plan_launch(AgentKind::Codex, &codex).unwrap().is_empty());
        assert_eq!(fs::read_to_string(Path::new(&codex.home).join("hooks.json")).unwrap(), "{\"changed\":true}");

        fs::remove_dir_all(&codex.home).unwrap();
        assert!(prepare_plan_launch(AgentKind::Codex, &codex).unwrap_err().contains("missing"));
        assert!(!Path::new(&codex.home).exists(), "the launch never makes the folder again");
    }
}
