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
//!   launch with `--settings` ([`claude_default_settings_layer`]),
//! - Claude Code's user instructions and rules: the plan's `CLAUDE.md`
//!   imports the Default plan's, and its `rules` links to the Default
//!   plan's ([`link_claude_defaults`]).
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

// ── Claude Code instructions and rules ─────────────────────────────────────
//
// Since Claude Code 2.1.347, a set `CLAUDE_CONFIG_DIR` stops `~/.claude`'s
// `CLAUDE.md` and `rules/` from loading, so a session on an extra plan would
// run without the user's own instructions. Claude Code's documented fix
// (https://code.claude.com/docs/en/memory) is applied to each plan folder:
// its `CLAUDE.md` imports the Default plan's, and its `rules` is a link to
// the Default plan's `rules`. Both point at the Default folder even when it
// has no `CLAUDE.md` or `rules` yet, so they load as soon as the user makes
// them, with no sync in between. Claude Code skips an import or a rules
// folder that does not exist.

const CLAUDE_INSTRUCTIONS_FILE: &str = "CLAUDE.md";
const CLAUDE_RULES_DIR: &str = "rules";

/// What a plan folder's `CLAUDE.md` holds, as far as the import goes.
#[derive(Debug, PartialEq)]
enum PlanInstructions {
    Missing,
    /// A regular file without the import line, with its text.
    LacksImport(String),
    HasImport,
    /// A link, which is never written through: it may lead out of the plan
    /// folder. `true` when it leads to the Default plan's `CLAUDE.md`.
    Link(bool),
    Unreadable(String),
}

/// What a plan folder's `rules` is.
#[derive(Debug, PartialEq)]
enum PlanRules {
    Missing,
    /// The link to the Default plan's `rules`.
    Linked,
    /// A link that leads nowhere and not to the Default plan's `rules`. It
    /// holds nothing, so it is replaced.
    BrokenLink,
    /// A link to another folder that exists. The user may have set it up,
    /// so it is left alone.
    OtherLink(PathBuf),
    /// A real, empty folder. It holds nothing, so it is replaced.
    EmptyFolder,
    /// A real folder with files in it, or a file. The plan's own, kept.
    Own,
    Unreadable(String),
}

/// `rules/` is the plan's own folder; its sentence for sync and status.
const OWN_RULES: &str = "rules is the plan's own folder, so the Default plan's rules do not load in it. Move its files to the Default plan's rules folder and delete it to use them.";

/// `path` with `/` between its parts. Claude Code's import reader ends a
/// path at a `\`, so a Windows path written with `\` would import nothing.
fn slashed(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.into_owned()
    }
}

/// `path` written for a `CLAUDE.md` import: from `~` when it is in `home`,
/// as Claude Code's own docs write it, else in full.
fn import_path(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(below) => format!("~/{}", slashed(below)),
        None => slashed(path),
    }
}

/// The import line for the Default plan's `CLAUDE.md` in `default_dir`.
/// Refuses a path with white space or a `#`: Claude Code's import reader
/// ends a path at white space and drops everything after a `#`, so a line
/// that would not load is never written.
fn claude_import_line(default_dir: &Path) -> Result<String, String> {
    let home = crate::core::home_dir().ok();
    let path = import_path(&default_dir.join(CLAUDE_INSTRUCTIONS_FILE), home.as_deref());
    if path.chars().any(|c| c.is_whitespace() || c == '#') {
        return Err(format!(
            "The Default plan's {} cannot be imported into a plan's CLAUDE.md, because its path has a space or a # in it.",
            default_dir.join(CLAUDE_INSTRUCTIONS_FILE).display()
        ));
    }
    Ok(format!("@{}", path))
}

/// Whether `text` already has a line importing the Default plan's
/// `CLAUDE.md`, written from `~` or in full, so a line the user typed
/// either way is never added twice.
fn has_import(text: &str, default_dir: &Path, line: &str) -> bool {
    let full = format!("@{}", import_path(&default_dir.join(CLAUDE_INSTRUCTIONS_FILE), None));
    text.lines().map(str::trim).any(|l| l == line || l == full)
}

/// Whether `a` and `b` are the same folder on disk. `false` when either
/// cannot be resolved.
fn same_folder(a: &Path, b: &Path) -> bool {
    matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

/// The state of `plan_home`'s `CLAUDE.md`. Reads only.
fn plan_instructions(default_dir: &Path, plan_home: &Path, line: &str) -> PlanInstructions {
    let path = plan_home.join(CLAUDE_INSTRUCTIONS_FILE);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return PlanInstructions::Missing,
        Err(e) => return PlanInstructions::Unreadable(format!("Could not read {}: {}", path.display(), e)),
        Ok(meta) if meta.file_type().is_symlink() => {
            let default_file = default_dir.join(CLAUDE_INSTRUCTIONS_FILE);
            let to_default = matches!((fs::canonicalize(&path), fs::canonicalize(&default_file)), (Ok(a), Ok(b)) if a == b);
            return PlanInstructions::Link(to_default);
        }
        Ok(_) => {}
    }
    match read_project_text(plan_home, &path) {
        Ok(Some(text)) if has_import(&text, default_dir, line) => PlanInstructions::HasImport,
        Ok(Some(text)) => PlanInstructions::LacksImport(text),
        Ok(None) => PlanInstructions::Missing,
        Err(e) => PlanInstructions::Unreadable(e),
    }
}

/// The state of `plan_home`'s `rules`. Reads only.
fn plan_rules(default_dir: &Path, plan_home: &Path) -> PlanRules {
    let path = plan_home.join(CLAUDE_RULES_DIR);
    let target = default_dir.join(CLAUDE_RULES_DIR);
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return PlanRules::Missing,
        Err(e) => return PlanRules::Unreadable(format!("Could not read {}: {}", path.display(), e)),
    };
    if meta.file_type().is_symlink() {
        let linked = match fs::read_link(&path) {
            Ok(linked) => linked,
            Err(e) => return PlanRules::Unreadable(format!("Could not read the link {}: {}", path.display(), e)),
        };
        if linked == target || same_folder(&path, &target) {
            return PlanRules::Linked;
        }
        return match fs::metadata(&path) {
            Ok(_) => PlanRules::OtherLink(linked),
            Err(_) => PlanRules::BrokenLink,
        };
    }
    if !meta.is_dir() {
        return PlanRules::Own;
    }
    match fs::read_dir(&path) {
        Ok(mut entries) => match entries.next() {
            None => PlanRules::EmptyFolder,
            Some(_) => PlanRules::Own,
        },
        Err(e) => PlanRules::Unreadable(format!("Could not read {}: {}", path.display(), e)),
    }
}

/// Make `link` a link to the folder `target`. Windows makes links only in
/// Developer Mode or as an administrator, so a refusal there says how to
/// allow it, as skill sync falls back to copies for the same reason. A
/// copy of the rules is not made here: it would go stale without a sync.
fn link_folder(target: &Path, link: &Path) -> Result<(), String> {
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_dir(target, link);
    made.map_err(|e| {
        let hint = if cfg!(windows) { " Windows makes links only with Developer Mode on. Turn it on, then sync again." } else { "" };
        format!("Could not link {} to {}: {}.{}", link.display(), target.display(), e, hint)
    })
}

/// Make `plan_home`'s `CLAUDE.md` import the Default plan's. A missing file
/// is made with the import line alone; a file without it gets it added at
/// the end, once, and keeps the rest. A link is never written through.
fn import_default_instructions(default_dir: &Path, plan_home: &Path) -> Result<(), String> {
    let line = claude_import_line(default_dir)?;
    let path = plan_home.join(CLAUDE_INSTRUCTIONS_FILE);
    match plan_instructions(default_dir, plan_home, &line) {
        PlanInstructions::HasImport | PlanInstructions::Link(true) => Ok(()),
        PlanInstructions::Missing => write_project_file(plan_home, &path, format!("{}\n", line)),
        PlanInstructions::LacksImport(mut text) => {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&line);
            text.push('\n');
            write_project_file(plan_home, &path, text)
        }
        PlanInstructions::Link(false) => Err(format!(
            "{} is a link, so Automatic does not change it. Add the line {} to the file it leads to, so the Default plan's instructions load.",
            path.display(),
            line
        )),
        PlanInstructions::Unreadable(e) => Err(e),
    }
}

/// Make `plan_home`'s `rules` a link to the Default plan's `rules`. An
/// empty folder or a link that leads nowhere is replaced, since neither
/// holds anything; a folder with files, a file, or a link to another
/// folder is left alone and named in the error.
fn link_default_rules(default_dir: &Path, plan_home: &Path) -> Result<(), String> {
    let path = plan_home.join(CLAUDE_RULES_DIR);
    let target = default_dir.join(CLAUDE_RULES_DIR);
    match plan_rules(default_dir, plan_home) {
        PlanRules::Linked => return Ok(()),
        PlanRules::Missing => {}
        PlanRules::BrokenLink => {
            fs::remove_file(&path).map_err(|e| format!("Could not remove the broken link {}: {}", path.display(), e))?;
        }
        PlanRules::EmptyFolder => {
            // remove_dir fails rather than delete a file that arrived since
            // the folder was read.
            fs::remove_dir(&path).map_err(|e| format!("Could not replace the empty folder {}: {}", path.display(), e))?;
        }
        PlanRules::OtherLink(linked) => {
            return Err(format!(
                "rules is a link to {}, so the Default plan's rules do not load in it. Delete the link to use them.",
                linked.display()
            ))
        }
        PlanRules::Own => return Err(OWN_RULES.to_string()),
        PlanRules::Unreadable(e) => return Err(e),
    }
    if let Some(reason) = super::helpers::project_write_refusal(plan_home, &path) {
        return Err(format!("Refused to link {}: {}", path.display(), reason));
    }
    link_folder(&target, &path)
}

/// Make the Claude Code plan folder `plan_home` load the instructions and
/// rules in the Default plan's folder `default_dir`: see the section
/// comment. Does nothing when they are the same folder. Each step runs even
/// when the other fails; the problems come back together. Writes only
/// inside `plan_home`, and only what differs, so repeated runs change
/// nothing.
pub(crate) fn link_claude_defaults(default_dir: &Path, plan_home: &Path) -> Result<(), String> {
    if same_folder(default_dir, plan_home) {
        return Ok(());
    }
    let errors: Vec<String> = [import_default_instructions(default_dir, plan_home), link_default_rules(default_dir, plan_home)]
        .into_iter()
        .filter_map(Result::err)
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join(" "))
    }
}

/// How `plan_home` fails to load the Default plan's instructions and rules
/// from `default_dir`, one sentence each. Empty when it loads them. Reads
/// only.
pub(crate) fn claude_defaults_drift(default_dir: &Path, plan_home: &Path) -> Vec<String> {
    if same_folder(default_dir, plan_home) {
        return Vec::new();
    }
    let mut problems = Vec::new();
    match claude_import_line(default_dir) {
        Err(e) => problems.push(e),
        Ok(line) => match plan_instructions(default_dir, plan_home, &line) {
            PlanInstructions::HasImport | PlanInstructions::Link(true) => {}
            PlanInstructions::Missing => problems.push("CLAUDE.md is missing, so the Default plan's instructions do not load".into()),
            PlanInstructions::LacksImport(_) => problems.push(format!("CLAUDE.md lacks the line {}, so the Default plan's instructions do not load", line)),
            PlanInstructions::Link(false) => problems.push(format!("CLAUDE.md is a link without the line {}", line)),
            PlanInstructions::Unreadable(e) => problems.push(e),
        },
    }
    match plan_rules(default_dir, plan_home) {
        PlanRules::Linked => {}
        PlanRules::Missing | PlanRules::BrokenLink | PlanRules::EmptyFolder => {
            problems.push("rules is not linked to the Default plan's rules".into())
        }
        PlanRules::OtherLink(linked) => problems.push(format!("rules is a link to {}, not to the Default plan's rules", linked.display())),
        PlanRules::Own => problems.push(OWN_RULES.to_string()),
        PlanRules::Unreadable(e) => problems.push(e),
    }
    problems
}

/// [`link_claude_defaults`] for `plan`, after checking again, just before
/// the writes, that its folder is still the one Automatic made and not a
/// link. The Default folder is the one Claude Code uses without a plan.
pub(crate) fn link_claude_plan(plan: &AgentPlan) -> Result<(), String> {
    setup::check_plan_folder(AgentKind::Claude, plan)?;
    link_claude_defaults(&crate::core::claude_config_dir()?, Path::new(&plan.home))
}

/// [`link_claude_plan`] for every Claude Code plan. Returns each plan that
/// failed, with its label.
pub(crate) fn link_claude_plans() -> Vec<(String, String)> {
    plan_homes(AgentKind::Claude)
        .into_iter()
        .filter_map(|(plan, _)| link_claude_plan(&plan).err().map(|e| (plan.label, e)))
        .collect()
}

/// Prepare `plan`'s folder for a launch of `kind` and return the arguments
/// the CLI needs for it: for Claude Code, `--settings` with the Default
/// plan's user permission rules and hooks layered on, after its
/// instructions and rules are linked; for Codex, none, after its rules and
/// hooks are mirrored. Refuses when the folder cannot be used.
pub(crate) fn prepare_plan_launch(kind: AgentKind, plan: &AgentPlan) -> Result<Vec<String>, String> {
    setup::check_plan_folder(kind, plan)?;
    let home = Path::new(&plan.home);
    match kind {
        AgentKind::Claude => {
            // Not a refusal: a plan's own rules folder or CLAUDE.md link is
            // the user's choice, and the session still runs as it did
            // before. Sync and the status show the problem.
            if let Err(e) = link_claude_plan(plan) {
                eprintln!("[automatic] plan {}: the Default plan's instructions and rules: {}", plan.label, e);
            }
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
/// sync would: its global MCP entries, Claude Code's writable folders,
/// instructions and rules, and Codex's rules and hooks. For a plan that was just added. Returns the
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
            if let Err(e) = link_claude_plan(plan) {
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

    /// The import line a plan folder gets for the Default folder `default`,
    /// which tests keep outside the home folder, so it is written in full.
    fn import_of(default: &Path) -> String {
        format!("@{}", default.join("CLAUDE.md").display())
    }

    #[test]
    fn a_new_claude_plan_folder_imports_the_default_instructions_and_links_its_rules() {
        let default = tempfile::tempdir().unwrap();
        let plan = tempfile::tempdir().unwrap();
        write(&default.path().join("CLAUDE.md"), "be kind\n");
        write(&default.path().join("rules/style.md"), "short sentences\n");
        assert!(!claude_defaults_drift(default.path(), plan.path()).is_empty());

        link_claude_defaults(default.path(), plan.path()).unwrap();
        assert_eq!(fs::read_to_string(plan.path().join("CLAUDE.md")).unwrap(), format!("{}\n", import_of(default.path())));
        let rules = plan.path().join("rules");
        assert!(fs::symlink_metadata(&rules).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_link(&rules).unwrap(), default.path().join("rules"));
        assert_eq!(fs::read_to_string(rules.join("style.md")).unwrap(), "short sentences\n");
        assert!(claude_defaults_drift(default.path(), plan.path()).is_empty());

        // Running it again writes nothing.
        let modified = fs::metadata(plan.path().join("CLAUDE.md")).unwrap().modified().unwrap();
        link_claude_defaults(default.path(), plan.path()).unwrap();
        assert_eq!(fs::metadata(plan.path().join("CLAUDE.md")).unwrap().modified().unwrap(), modified);
        assert_eq!(fs::read_link(&rules).unwrap(), default.path().join("rules"));
    }

    #[test]
    fn an_existing_plan_claude_md_keeps_its_text_and_gets_the_import_once() {
        let default = tempfile::tempdir().unwrap();
        let plan = tempfile::tempdir().unwrap();
        write(&plan.path().join("CLAUDE.md"), "# Work account\nuse the work repo");
        link_claude_defaults(default.path(), plan.path()).unwrap();
        let line = import_of(default.path());
        assert_eq!(
            fs::read_to_string(plan.path().join("CLAUDE.md")).unwrap(),
            format!("# Work account\nuse the work repo\n\n{}\n", line)
        );
        link_claude_defaults(default.path(), plan.path()).unwrap();
        let text = fs::read_to_string(plan.path().join("CLAUDE.md")).unwrap();
        assert_eq!(text.matches(&line).count(), 1, "{}", text);

        // A line the user wrote, indented, counts as the import.
        write(&plan.path().join("CLAUDE.md"), &format!("  {}  \nmine\n", line));
        link_claude_defaults(default.path(), plan.path()).unwrap();
        assert_eq!(fs::read_to_string(plan.path().join("CLAUDE.md")).unwrap(), format!("  {}  \nmine\n", line));
        assert!(claude_defaults_drift(default.path(), plan.path()).is_empty());
    }

    #[test]
    fn the_import_is_written_from_home_when_the_default_folder_is_in_it() {
        let home = Path::new("/Users/someone");
        assert_eq!(import_path(&home.join(".claude/CLAUDE.md"), Some(home)), "~/.claude/CLAUDE.md");
        assert_eq!(import_path(Path::new("/opt/claude/CLAUDE.md"), Some(home)), "/opt/claude/CLAUDE.md");
        let text = "@~/.claude/CLAUDE.md\n";
        assert!(has_import(text, &home.join(".claude"), "@~/.claude/CLAUDE.md"));
        assert!(has_import("@/Users/someone/.claude/CLAUDE.md", &home.join(".claude"), "@~/.claude/CLAUDE.md"));
        assert!(!has_import("see @~/.claude/CLAUDE.md for more", &home.join(".claude"), "@~/.claude/CLAUDE.md"));
    }

    #[test]
    fn a_default_folder_the_import_reader_would_cut_short_is_refused() {
        let _home = crate::core::temp_test_home();
        assert!(claude_import_line(Path::new("/opt/my claude")).unwrap_err().contains("a space or a #"));
        assert!(claude_import_line(Path::new("/opt/c#/claude")).unwrap_err().contains("a space or a #"));
        assert_eq!(claude_import_line(Path::new("/opt/claude")).unwrap(), "@/opt/claude/CLAUDE.md");
    }

    #[test]
    fn a_plans_own_rules_folder_is_kept_and_reported() {
        let default = tempfile::tempdir().unwrap();
        let plan = tempfile::tempdir().unwrap();
        write(&plan.path().join("rules/own.md"), "plan rule\n");
        let err = link_claude_defaults(default.path(), plan.path()).unwrap_err();
        assert!(err.contains("rules is the plan's own folder"), "{}", err);
        assert!(fs::symlink_metadata(plan.path().join("rules")).unwrap().is_dir());
        assert_eq!(fs::read_to_string(plan.path().join("rules/own.md")).unwrap(), "plan rule\n");
        // The import still went in, though the rules step was refused.
        assert!(fs::read_to_string(plan.path().join("CLAUDE.md")).unwrap().contains(&import_of(default.path())));
        let drift = claude_defaults_drift(default.path(), plan.path());
        assert_eq!(drift, vec![OWN_RULES.to_string()]);
    }

    #[test]
    fn an_empty_rules_folder_or_a_broken_link_is_replaced_but_another_link_is_kept() {
        let default = tempfile::tempdir().unwrap();
        let plan = tempfile::tempdir().unwrap();
        let rules = plan.path().join("rules");

        fs::create_dir_all(&rules).unwrap();
        link_claude_defaults(default.path(), plan.path()).unwrap();
        assert_eq!(fs::read_link(&rules).unwrap(), default.path().join("rules"));

        fs::remove_file(&rules).unwrap();
        std::os::unix::fs::symlink(plan.path().join("gone"), &rules).unwrap();
        link_claude_defaults(default.path(), plan.path()).unwrap();
        assert_eq!(fs::read_link(&rules).unwrap(), default.path().join("rules"));

        let dotfiles = tempfile::tempdir().unwrap();
        write(&dotfiles.path().join("rules/team.md"), "team\n");
        fs::remove_file(&rules).unwrap();
        std::os::unix::fs::symlink(dotfiles.path().join("rules"), &rules).unwrap();
        let err = link_claude_defaults(default.path(), plan.path()).unwrap_err();
        assert!(err.contains("rules is a link to"), "{}", err);
        assert_eq!(fs::read_link(&rules).unwrap(), dotfiles.path().join("rules"));
        assert!(dotfiles.path().join("rules/team.md").exists());
        assert!(claude_defaults_drift(default.path(), plan.path())[0].contains("rules is a link to"));
    }

    #[test]
    fn a_plan_claude_md_link_is_never_written_through() {
        let default = tempfile::tempdir().unwrap();
        let plan = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        write(&elsewhere.path().join("CLAUDE.md"), "outside\n");
        std::os::unix::fs::symlink(elsewhere.path().join("CLAUDE.md"), plan.path().join("CLAUDE.md")).unwrap();
        let err = link_claude_defaults(default.path(), plan.path()).unwrap_err();
        assert!(err.contains("is a link"), "{}", err);
        assert_eq!(fs::read_to_string(elsewhere.path().join("CLAUDE.md")).unwrap(), "outside\n");

        // A link to the Default plan's CLAUDE.md loads it already.
        write(&default.path().join("CLAUDE.md"), "be kind\n");
        fs::remove_file(plan.path().join("CLAUDE.md")).unwrap();
        std::os::unix::fs::symlink(default.path().join("CLAUDE.md"), plan.path().join("CLAUDE.md")).unwrap();
        link_claude_defaults(default.path(), plan.path()).unwrap();
        assert_eq!(fs::read_to_string(default.path().join("CLAUDE.md")).unwrap(), "be kind\n");
        assert!(claude_defaults_drift(default.path(), plan.path()).is_empty());
    }

    #[test]
    fn the_default_folder_as_the_plan_folder_is_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        link_claude_defaults(folder.path(), folder.path()).unwrap();
        assert!(!folder.path().join("CLAUDE.md").exists());
        assert!(fs::symlink_metadata(folder.path().join("rules")).is_err());
        assert!(claude_defaults_drift(folder.path(), folder.path()).is_empty());
    }

    #[test]
    fn new_and_existing_claude_plans_load_the_default_instructions() {
        let _home = crate::core::temp_test_home();
        let default = crate::core::claude_config_dir().unwrap();
        // Adding a plan links it straight away.
        let added = setup::add_plan(AgentKind::Claude, "Work").unwrap();
        let home = Path::new(&added.home);
        assert_eq!(fs::read_to_string(home.join("CLAUDE.md")).unwrap(), "@~/.claude/CLAUDE.md\n");
        assert_eq!(fs::read_link(home.join("rules")).unwrap(), default.join("rules"));

        // A plan made before this change gets them at its next launch and sync.
        fs::remove_file(home.join("CLAUDE.md")).unwrap();
        fs::remove_file(home.join("rules")).unwrap();
        prepare_plan_launch(AgentKind::Claude, &added).unwrap();
        assert_eq!(fs::read_to_string(home.join("CLAUDE.md")).unwrap(), "@~/.claude/CLAUDE.md\n");
        fs::remove_file(home.join("rules")).unwrap();
        assert!(link_claude_plans().is_empty());
        assert_eq!(fs::read_link(home.join("rules")).unwrap(), default.join("rules"));

        // A plan's own rules folder does not stop a launch.
        fs::remove_file(home.join("rules")).unwrap();
        write(&home.join("rules/own.md"), "own\n");
        assert!(prepare_plan_launch(AgentKind::Claude, &added).is_ok());
        assert_eq!(link_claude_plans().len(), 1);
    }
}
