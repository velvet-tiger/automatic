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
//! - Claude Code's default user permission rules and hooks, layered at
//!   launch with `--settings` ([`claude_default_settings_layer`]).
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
/// The name prefix of each rules file mirrored into a plan. Codex loads
/// every `*.rules` file in `<CODEX_HOME>/rules/` (confirmed with Codex
/// 0.172.0, whose log reads "loaded 3 .rules files in"), so the Default
/// plan's rules apply beside the plan's own `default.rules`, which Codex
/// writes when the user approves a command and the mirror never touches.
const MIRROR_PREFIX: &str = "automatic-";
const CODEX_HOOKS_FILE: &str = "hooks.json";
/// The most a mirrored file may hold.
const MAX_MIRRORED_BYTES: u64 = 4 * 1024 * 1024;

/// Codex's default user folder: `~/.codex`.
pub(crate) fn codex_default_home() -> Result<PathBuf, String> {
    Ok(crate::core::home_dir()?.join(".codex"))
}

/// The Default plan's Codex rules and hooks, as [`codex_default_files`]
/// reads them.
#[derive(Debug, Default)]
pub(crate) struct DefaultFiles {
    /// The paths they get in a plan folder, with their content.
    pub files: BTreeMap<String, Vec<u8>>,
    /// Paths that could not be read, with why. Never skipped in silence:
    /// sync reports them as errors and the status as drift.
    pub problems: BTreeMap<String, String>,
}

/// The files to mirror from Codex's user folder for rules and hooks, as
/// the paths they get in a plan folder, with their content: each file
/// directly in `rules/`, renamed with [`MIRROR_PREFIX`], and `hooks.json`.
/// A link is followed when it leads to a regular file the user owns, as
/// dotfile managers set them up. Folders in `rules/` are not rules and are
/// left out. Anything else is listed in [`DefaultFiles::problems`]. Reads
/// `default_home`.
pub(crate) fn codex_default_files(default_home: &Path) -> Result<DefaultFiles, String> {
    let mut found = DefaultFiles::default();
    let mut take = |relative: String, path: &Path| match read_default_file(path) {
        Ok(Some(bytes)) => {
            found.files.insert(relative, bytes);
        }
        Ok(None) => {}
        Err(why) => {
            found.problems.insert(relative, why);
        }
    };
    let rules = default_home.join(CODEX_RULES_DIR);
    match fs::read_dir(&rules) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry.map_err(|e| format!("Could not read {}: {}", rules.display(), e))?;
                let name = entry.file_name().to_string_lossy().into_owned();
                if !crate::agent::is_plain_file_name(&name) {
                    continue;
                }
                take(format!("{}/{}{}", CODEX_RULES_DIR, MIRROR_PREFIX, name), &entry.path());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Could not read {}: {}", rules.display(), e)),
    }
    take(CODEX_HOOKS_FILE.to_string(), &default_home.join(CODEX_HOOKS_FILE));
    Ok(found)
}

/// The bytes of a file in the Default plan's folder. `None` when nothing
/// or a folder is there. A link is read through when its real target is a
/// regular file the user owns; any other link, and anything that is not a
/// regular file, is an error saying why.
fn read_default_file(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("could not be read: {}", e)),
    };
    if meta.is_dir() {
        return Ok(None);
    }
    if meta.is_file() {
        return bounded_read(path).map(Some);
    }
    if !meta.file_type().is_symlink() {
        return Err("is not a regular file".into());
    }
    let target = fs::canonicalize(path).map_err(|_| "is a link that leads nowhere".to_string())?;
    let real = fs::metadata(&target).map_err(|e| format!("is a link whose target could not be read: {}", e))?;
    if !real.is_file() {
        return Err(format!("is a link to {}, which is not a regular file", target.display()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // Safety: getuid has no preconditions and cannot fail.
        if real.uid() != unsafe { libc::getuid() } {
            return Err(format!("is a link to {}, which another user owns", target.display()));
        }
    }
    bounded_read(&target).map(Some)
}

/// At most [`MAX_MIRRORED_BYTES`] of the file at `path`; a larger file is an error.
fn bounded_read(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let file = fs::File::open(path).map_err(|e| format!("could not be read: {}", e))?;
    let mut bytes = Vec::new();
    file.take(MAX_MIRRORED_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("could not be read: {}", e))?;
    if bytes.len() as u64 > MAX_MIRRORED_BYTES {
        return Err(format!("is larger than {} bytes", MAX_MIRRORED_BYTES));
    }
    Ok(bytes)
}

/// The bytes of the regular file at `path` in a plan folder, or `None` when
/// nothing, a link or something other than a file is there.
fn read_regular(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => bounded_read(path)
            .map(Some)
            .map_err(|why| format!("{} {}", path.display(), why)),
        Ok(_) => Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Could not read {}: {}", path.display(), e)),
    }
}

/// The relative paths Automatic mirrored into `plan_home` last time. A
/// record that cannot be read is an error naming it, so ownership is never
/// guessed.
fn mirrored_before(plan_home: &Path) -> Result<BTreeSet<String>, String> {
    let path = plan_home.join(CODEX_MIRROR_RECORD);
    match read_project_text(plan_home, &path)? {
        Some(text) => serde_json::from_str::<Vec<String>>(&text)
            .map(|names| names.into_iter().filter(|n| is_mirror_path(n)).collect())
            .map_err(|e| format!("{} is damaged: {}. Delete it, then sync again.", path.display(), e)),
        None => Ok(BTreeSet::new()),
    }
}

/// Whether `relative` is a path the mirror may write or remove: `hooks.json`
/// or a plain `automatic-*` file name in `rules/`. A record edited by hand
/// cannot name anything else, such as `auth.json`, `sessions/` or the
/// plan's own `rules/default.rules`.
fn is_mirror_path(relative: &str) -> bool {
    relative == CODEX_HOOKS_FILE
        || relative
            .strip_prefix("rules/")
            .is_some_and(|name| name.starts_with(MIRROR_PREFIX) && crate::agent::is_plain_file_name(name))
}

/// The `automatic-*` rules files in `plan_home`, as relative paths. They
/// are the mirror's, whether or not the record lists them.
fn mirrored_rules_present(plan_home: &Path) -> BTreeSet<String> {
    let Ok(entries) = fs::read_dir(plan_home.join(CODEX_RULES_DIR)) else { return BTreeSet::new() };
    entries
        .filter_map(Result::ok)
        .map(|entry| format!("{}/{}", CODEX_RULES_DIR, entry.file_name().to_string_lossy()))
        .filter(|relative| is_mirror_path(relative) && relative != CODEX_HOOKS_FILE)
        .collect()
}

/// Whether the plan's `hooks.json` is its own: the mirror did not write it
/// and it differs from `wanted`. The mirror never replaces or removes it.
fn plan_owns_hooks(plan_home: &Path, recorded: &BTreeSet<String>, wanted: Option<&Vec<u8>>) -> Result<bool, String> {
    if recorded.contains(CODEX_HOOKS_FILE) {
        return Ok(false);
    }
    let path = plan_home.join(CODEX_HOOKS_FILE);
    if fs::symlink_metadata(&path).is_err() {
        return Ok(false);
    }
    Ok(read_regular(&path)?.as_ref() != wanted)
}

/// The sentence for a plan `hooks.json` the mirror leaves alone.
const OWN_HOOKS: &str = "hooks.json is the plan's own, so the Default plan's hooks do not apply to it. Move its hooks to the Default plan's hooks.json and delete it to use them.";

/// Make `plan_home`'s Codex rules and hooks match `default_home`'s: write
/// each default file that differs, and remove each mirrored file the
/// default no longer has. Nothing else in the plan folder is touched: not
/// `auth.json`, `sessions/`, `config.toml`, the plan's own rules files or
/// a `hooks.json` the mirror did not write. A default file that cannot be
/// read keeps its last copy and is returned as an error with every other
/// problem; the rest still syncs. Every write stays inside the plan folder.
pub(crate) fn mirror_codex_defaults(default_home: &Path, plan_home: &Path) -> Result<(), String> {
    let defaults = codex_default_files(default_home)?;
    let recorded = mirrored_before(plan_home)?;
    let mut errors: Vec<String> = defaults
        .problems
        .iter()
        .map(|(relative, why)| format!("The Default plan's {} was not mirrored: it {}.", relative, why))
        .collect();
    let mut mirrored: BTreeSet<String> = recorded.intersection(&defaults.problems.keys().cloned().collect()).cloned().collect();
    for (relative, bytes) in &defaults.files {
        if relative == CODEX_HOOKS_FILE && plan_owns_hooks(plan_home, &recorded, Some(bytes))? {
            errors.push(OWN_HOOKS.to_string());
            continue;
        }
        let path = plan_home.join(relative);
        if read_regular(&path)?.as_ref() != Some(bytes) {
            write_project_file(plan_home, &path, bytes)?;
        }
        mirrored.insert(relative.clone());
    }
    let mut before = recorded.clone();
    before.extend(mirrored_rules_present(plan_home));
    let stale = before
        .iter()
        .filter(|r| !defaults.files.contains_key(*r) && !defaults.problems.contains_key(*r));
    for relative in stale {
        let path = plan_home.join(relative);
        if let Some(reason) = super::helpers::project_write_refusal(plan_home, &path) {
            errors.push(format!("Not removing {}: {}", path.display(), reason));
            continue;
        }
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Could not remove {}: {}", path.display(), e)),
        }
    }
    let names: Vec<&String> = mirrored.iter().collect();
    let record = serde_json::to_string_pretty(&names).map_err(|e| e.to_string())?;
    let record_path = plan_home.join(CODEX_MIRROR_RECORD);
    if read_regular(&record_path)?.as_deref() != Some(record.as_bytes()) {
        write_project_file(plan_home, &record_path, record)?;
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join(" "))
    }
}

/// How `plan_home`'s Codex rules and hooks differ from `default_home`'s,
/// one sentence each. Empty when they match. Reads only.
pub(crate) fn codex_mirror_drift(default_home: &Path, plan_home: &Path) -> Vec<String> {
    let defaults = match codex_default_files(default_home) {
        Ok(found) => found,
        Err(e) => return vec![e],
    };
    let recorded = match mirrored_before(plan_home) {
        Ok(recorded) => recorded,
        Err(e) => return vec![e],
    };
    let mut problems: Vec<String> = defaults
        .problems
        .iter()
        .map(|(relative, why)| format!("The Default plan's {} cannot be mirrored: it {}.", relative, why))
        .collect();
    for (relative, bytes) in &defaults.files {
        if relative == CODEX_HOOKS_FILE && plan_owns_hooks(plan_home, &recorded, Some(bytes)).unwrap_or(false) {
            problems.push(OWN_HOOKS.to_string());
            continue;
        }
        match read_regular(&plan_home.join(relative)) {
            Ok(Some(found)) if &found == bytes => {}
            Ok(Some(_)) => problems.push(format!("{} differs from the Default plan's", relative)),
            Ok(None) => problems.push(format!("{} is missing", relative)),
            Err(e) => problems.push(e),
        }
    }
    let mut before = recorded;
    before.extend(mirrored_rules_present(plan_home));
    let stale = before
        .iter()
        .filter(|r| !defaults.files.contains_key(*r) && !defaults.problems.contains_key(*r));
    for relative in stale {
        if fs::symlink_metadata(plan_home.join(relative)).is_ok() {
            problems.push(format!("{} was removed from the Default plan but is still here", relative));
        }
    }
    problems
}

// ── Claude Code default settings layer ─────────────────────────────────────

/// The file in a Claude Code plan folder that holds the Default plan's
/// user permission rules and hooks, passed with `--settings` at each launch
/// on the plan.
pub(crate) const CLAUDE_DEFAULT_LAYER: &str = "automatic-default-settings.json";

/// The only top-level keys of Claude Code's user settings the layer
/// carries: the user's permission rules and hooks. Everything else is
/// left out, so the layer, which Claude Code applies above project and
/// local settings, cannot change a plan session's model, account,
/// provider or billing.
pub(crate) const CLAUDE_LAYER_KEYS: &[&str] = &["permissions", "hooks"];

/// The [`CLAUDE_LAYER_KEYS`] of the Default plan's user settings in
/// `default_text` (`None`: no file). A file that is not a JSON object is an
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
    let Value::Object(root) = value else {
        return Err(format!(
            "{} does not hold a JSON object, so its rules and hooks cannot be applied to a plan session. Fix the file, then start the session again.",
            default_path.display()
        ));
    };
    Ok(root.into_iter().filter(|(key, _)| CLAUDE_LAYER_KEYS.contains(&key.as_str())).collect())
}

/// Write the Default plan's user permission rules and hooks to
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
    if let Some(reason) = super::helpers::project_write_refusal(plan_home, &path) {
        return Err(format!("Refused to write {}: {}", path.display(), reason));
    }
    if read_regular(&path)?.as_deref() == Some(rendered.as_bytes()) && is_private(&path) {
        return Ok(path);
    }
    // Running sessions on this plan read the file, so it is replaced in one
    // step and never seen empty or half written.
    let mut temp = tempfile::NamedTempFile::new_in(plan_home)
        .map_err(|e| format!("Could not write {}: {}", path.display(), e))?;
    {
        use std::io::Write;
        temp.write_all(rendered.as_bytes()).map_err(|e| format!("Could not write {}: {}", path.display(), e))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("Could not make {} private: {}", path.display(), e))?;
    }
    temp.persist(&path).map_err(|e| format!("Could not write {}: {}", path.display(), e.error))?;
    Ok(path)
}

/// Whether only the user can read and write the file at `path`.
fn is_private(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::symlink_metadata(path).is_ok_and(|m| m.permissions().mode() & 0o777 == 0o600)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        true
    }
}

/// Prepare `plan`'s folder for a launch of `kind` and return the arguments
/// the CLI needs for it: for Claude Code, `--settings` with the Default
/// plan's user permission rules and hooks layered on; for Codex, none, after its rules and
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
            mirror_codex_plan(plan)?;
            Ok(Vec::new())
        }
        AgentKind::Cursor => Err("Cursor has only its Default plan.".into()),
    }
}

/// Mirror the Default plan's Codex rules and hooks into `plan`'s folder,
/// after checking again, just before the writes, that the folder is still
/// the one Automatic made and not a link.
pub(crate) fn mirror_codex_plan(plan: &AgentPlan) -> Result<(), String> {
    setup::check_plan_folder(AgentKind::Codex, plan)?;
    mirror_codex_defaults(&codex_default_home()?, Path::new(&plan.home))
}

/// Mirror the Default plan's Codex rules and hooks into every Codex plan.
/// Returns each plan that failed, with its label.
pub(crate) fn mirror_codex_plans() -> Vec<(String, String)> {
    plan_homes(AgentKind::Codex)
        .into_iter()
        .filter_map(|(plan, _)| mirror_codex_plan(&plan).err().map(|e| (plan.label, e)))
        .collect()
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
            if let Err(e) = crate::core::mirror_user_directories_to_plan(Some(&plan.id)) {
                errors.push(e);
            }
        }
        AgentKind::Codex => {
            if let Err(e) = mirror_codex_plan(plan) {
                errors.push(e);
            }
        }
        // Cursor has no plans; see `AgentKind::has_plans`.
        AgentKind::Cursor => {}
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
        // Codex writes the plan's own approvals here; the mirror never touches it.
        write(&plan.path().join("rules/default.rules"), "plan approvals\n");

        mirror_codex_defaults(default.path(), plan.path()).unwrap();
        assert_eq!(fs::read_to_string(plan.path().join("rules/automatic-team.rules")).unwrap(), "team\n");
        assert_eq!(
            fs::read_to_string(plan.path().join("rules/automatic-default.rules")).unwrap(),
            "prefix_rule(pattern=[\"git\"], decision=\"allow\")\n"
        );
        assert_eq!(fs::read_to_string(plan.path().join("rules/default.rules")).unwrap(), "plan approvals\n");
        assert_eq!(fs::read_to_string(plan.path().join("hooks.json")).unwrap(), "{\"hooks\":{}}\n");
        assert!(codex_mirror_drift(default.path(), plan.path()).is_empty());

        // Running it again writes nothing.
        let modified = fs::metadata(plan.path().join("rules/automatic-team.rules")).unwrap().modified().unwrap();
        mirror_codex_defaults(default.path(), plan.path()).unwrap();
        assert_eq!(fs::metadata(plan.path().join("rules/automatic-team.rules")).unwrap().modified().unwrap(), modified);

        // The plan's own approvals are never drift.
        write(&plan.path().join("rules/default.rules"), "a new approval\n");
        assert!(codex_mirror_drift(default.path(), plan.path()).is_empty());

        // A change in a plan's copy is drift, and the next mirror puts it back.
        write(&plan.path().join("rules/automatic-team.rules"), "edited\n");
        let drift = codex_mirror_drift(default.path(), plan.path());
        assert!(drift.iter().any(|p| p.contains("rules/automatic-team.rules")), "{:?}", drift);

        // A stale automatic-* file the record does not list is still the mirror's.
        write(&plan.path().join("rules/automatic-old.rules"), "old\n");
        assert!(codex_mirror_drift(default.path(), plan.path()).iter().any(|p| p.contains("automatic-old.rules")));

        // A file gone from the default goes from the plan; the plan's own stays.
        fs::remove_file(default.path().join("rules/team.rules")).unwrap();
        fs::remove_file(default.path().join("hooks.json")).unwrap();
        assert!(!codex_mirror_drift(default.path(), plan.path()).is_empty());
        mirror_codex_defaults(default.path(), plan.path()).unwrap();
        assert!(!plan.path().join("rules/automatic-team.rules").exists());
        assert!(!plan.path().join("rules/automatic-old.rules").exists());
        assert!(!plan.path().join("hooks.json").exists());
        assert!(plan.path().join("rules/plan-own.rules").exists());
        assert_eq!(fs::read_to_string(plan.path().join("rules/default.rules")).unwrap(), "a new approval\n");
        assert_eq!(fs::read_to_string(plan.path().join("auth.json")).unwrap(), "secret");
        assert_eq!(fs::read_to_string(plan.path().join("config.toml")).unwrap(), "model = \"x\"\n");
        assert!(codex_mirror_drift(default.path(), plan.path()).is_empty());
    }

    #[test]
    fn a_hand_edited_mirror_record_cannot_remove_other_files() {
        let default = tempfile::tempdir().unwrap();
        let plan = tempfile::tempdir().unwrap();
        write(&plan.path().join("auth.json"), "secret");
        write(&plan.path().join("rules/default.rules"), "plan approvals\n");
        write(&plan.path().join(CODEX_MIRROR_RECORD), r#"["auth.json","rules/../auth.json","sessions","rules/default.rules"]"#);
        mirror_codex_defaults(default.path(), plan.path()).unwrap();
        assert!(plan.path().join("auth.json").exists());
        assert!(plan.path().join("rules/default.rules").exists());
    }

    #[test]
    fn the_default_layer_carries_only_permissions_and_hooks() {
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
        assert_eq!(layer.as_object().unwrap().keys().collect::<Vec<_>>(), vec!["hooks", "permissions"]);
        assert!(layer.get("model").is_none(), "the Default plan's model stays out");
        assert!(layer.get("env").is_none() && layer.get("apiKeyHelper").is_none());
        assert_eq!(layer["permissions"]["deny"][0], "Bash(rm:*)");
        assert!(layer.get("hooks").is_some());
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

    #[test]
    fn a_linked_default_file_the_user_owns_is_mirrored_as_a_file() {
        let default = tempfile::tempdir().unwrap();
        let dotfiles = tempfile::tempdir().unwrap();
        let plan = tempfile::tempdir().unwrap();
        write(&dotfiles.path().join("team.rules"), "forbidden\n");
        write(&dotfiles.path().join("hooks.json"), "{\"hooks\":{\"x\":1}}\n");
        fs::create_dir_all(default.path().join("rules")).unwrap();
        std::os::unix::fs::symlink(dotfiles.path().join("team.rules"), default.path().join("rules/team.rules")).unwrap();
        std::os::unix::fs::symlink(dotfiles.path().join("hooks.json"), default.path().join("hooks.json")).unwrap();

        mirror_codex_defaults(default.path(), plan.path()).unwrap();
        let copy = plan.path().join("rules/automatic-team.rules");
        assert!(fs::symlink_metadata(&copy).unwrap().is_file(), "a file, not a link");
        assert_eq!(fs::read_to_string(&copy).unwrap(), "forbidden\n");
        assert_eq!(fs::read_to_string(plan.path().join("hooks.json")).unwrap(), "{\"hooks\":{\"x\":1}}\n");
        assert!(codex_mirror_drift(default.path(), plan.path()).is_empty());
    }

    #[test]
    fn a_default_file_that_cannot_be_read_is_an_error_and_drift_and_keeps_its_copy() {
        let default = tempfile::tempdir().unwrap();
        let plan = tempfile::tempdir().unwrap();
        write(&default.path().join("rules/team.rules"), "forbidden\n");
        mirror_codex_defaults(default.path(), plan.path()).unwrap();

        // The rule becomes a link that leads nowhere, and another one links to a folder.
        fs::remove_file(default.path().join("rules/team.rules")).unwrap();
        std::os::unix::fs::symlink(default.path().join("gone"), default.path().join("rules/team.rules")).unwrap();
        std::os::unix::fs::symlink(default.path(), default.path().join("rules/folder.rules")).unwrap();
        let err = mirror_codex_defaults(default.path(), plan.path()).unwrap_err();
        assert!(err.contains("rules/automatic-team.rules") && err.contains("leads nowhere"), "{}", err);
        assert!(err.contains("rules/automatic-folder.rules") && err.contains("not a regular file"), "{}", err);
        assert_eq!(
            fs::read_to_string(plan.path().join("rules/automatic-team.rules")).unwrap(),
            "forbidden\n",
            "the last good copy stays, so the rule still applies"
        );
        let drift = codex_mirror_drift(default.path(), plan.path());
        assert!(drift.iter().any(|p| p.contains("automatic-team.rules") && p.contains("cannot be mirrored")), "{:?}", drift);
    }

    #[test]
    fn a_plans_own_hooks_file_is_never_replaced_or_removed() {
        let default = tempfile::tempdir().unwrap();
        let plan = tempfile::tempdir().unwrap();
        write(&plan.path().join("hooks.json"), "{\"own\":true}");
        write(&default.path().join("hooks.json"), "{\"default\":true}");
        let err = mirror_codex_defaults(default.path(), plan.path()).unwrap_err();
        assert!(err.contains("hooks.json is the plan's own"), "{}", err);
        assert_eq!(fs::read_to_string(plan.path().join("hooks.json")).unwrap(), "{\"own\":true}");
        assert!(codex_mirror_drift(default.path(), plan.path()).iter().any(|p| p.contains("the plan's own")));

        fs::remove_file(default.path().join("hooks.json")).unwrap();
        mirror_codex_defaults(default.path(), plan.path()).unwrap();
        assert_eq!(fs::read_to_string(plan.path().join("hooks.json")).unwrap(), "{\"own\":true}", "not removed either");
    }

    #[test]
    fn a_damaged_mirror_record_is_an_error_naming_it() {
        let default = tempfile::tempdir().unwrap();
        let plan = tempfile::tempdir().unwrap();
        write(&plan.path().join(CODEX_MIRROR_RECORD), "{ not json");
        let err = mirror_codex_defaults(default.path(), plan.path()).unwrap_err();
        assert!(err.contains(CODEX_MIRROR_RECORD) && err.contains("damaged"), "{}", err);
        assert!(codex_mirror_drift(default.path(), plan.path())[0].contains("damaged"));
    }

    #[test]
    fn the_layer_is_replaced_in_one_step_and_left_alone_when_unchanged() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let default = tempfile::tempdir().unwrap();
        let plan = tempfile::tempdir().unwrap();
        let settings = default.path().join("settings.json");
        write(&settings, r#"{"permissions":{"deny":["Bash(rm:*)"]}}"#);
        let path = claude_default_settings_layer(&settings, plan.path()).unwrap();
        let first = fs::metadata(&path).unwrap().ino();
        claude_default_settings_layer(&settings, plan.path()).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().ino(), first, "unchanged content is not written again");

        // A changed default replaces the file with a new one, private from the start.
        write(&settings, r#"{"permissions":{"deny":["Bash(curl:*)"]}}"#);
        claude_default_settings_layer(&settings, plan.path()).unwrap();
        let meta = fs::metadata(&path).unwrap();
        assert_ne!(meta.ino(), first, "renamed into place, not rewritten in place");
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        assert!(fs::read_to_string(&path).unwrap().contains("curl"));
        // No temporary file is left beside it.
        let names: Vec<String> = fs::read_dir(plan.path()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, vec![CLAUDE_DEFAULT_LAYER.to_string()]);

        // A layer someone made readable by others is made private again.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        claude_default_settings_layer(&settings, plan.path()).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_plan_folder_swapped_for_a_link_is_refused_before_a_launch_writes() {
        let _home = crate::core::temp_test_home();
        let plan = setup::add_plan(AgentKind::Claude, "Work").unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        fs::remove_dir_all(&plan.home).unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), &plan.home).unwrap();
        let err = prepare_plan_launch(AgentKind::Claude, &plan).unwrap_err();
        assert!(err.contains("link"), "{}", err);
        assert!(!elsewhere.path().join(CLAUDE_DEFAULT_LAYER).exists());
    }
}
