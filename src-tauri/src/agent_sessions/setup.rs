//! Whether each agent CLI is ready for a session, and how to fix it if not.
//!
//! [`check_agent`] runs the CLI (`--version` and its sign-in status
//! command). [`choose_program`] decides which CLI that is: the location
//! the user set in Settings > Coding agents, or the one on the login
//! shell's `PATH`. The `parse_*`, `*_state` and `actions` functions are
//! pure.
//!
//! An agent can have more than one plan (account). The Default plan is the
//! CLI's own folder. Each extra plan is a folder Automatic made under
//! [`agent_homes_root`], which the CLI is pointed at with [`plan_env`]:
//! Claude Code keeps its sign-in and sessions in `CLAUDE_CONFIG_DIR`, Codex
//! in `CODEX_HOME`. Only [`add_plan`], [`rename_plan`] and [`remove_plan`]
//! change the list. Cursor has only its Default plan; see
//! [`AgentKind::has_plans`].

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use super::account::{self, AgentAccount};
use super::launch::{self, REMOVED_ENV};
use super::model_list;
use super::usage::{claude_plan_usage, PlanUsage};
use super::AgentKind;
use crate::core::{AgentCli, AgentPlan, Settings};

/// How ready an agent CLI is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SetupState {
    /// Installed, new enough, and signed in with a plan.
    Ready,
    /// Signed in with an API key: sessions bill the API account, not the
    /// plan. Sessions still start.
    ApiKey,
    /// Installed and new enough, but not signed in.
    SignedOut,
    /// Installed but older than the protocol was tested against.
    TooOld,
    /// Not found on the login shell's `PATH`.
    NotInstalled,
    /// The location the user set is not a program Automatic can run.
    /// Automatic does not fall back to `PATH`, so sessions cannot start.
    LocationInvalid,
    /// The CLI did not answer as expected. `message` says how.
    Unknown,
}

impl SetupState {
    /// Whether a session can start in this state.
    pub fn can_start(self) -> bool {
        matches!(self, Self::Ready | Self::ApiKey)
    }
}

/// What a fix button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ActionId {
    SignIn,
    SignOut,
    Update,
    Install,
}

/// A command that fixes or changes an agent CLI's setup, for the user to
/// run in a terminal tab. `command` is one line that the terminal accepts
/// from chat (see `terminal::shell::checked_command`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAction {
    pub id: ActionId,
    pub label: &'static str,
    pub command: String,
}

/// An agent CLI's setup, for the GUI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSetup {
    pub agent: AgentKind,
    pub label: &'static str,
    pub state: SetupState,
    pub version: Option<String>,
    /// What is wrong, in a sentence. `None` when ready.
    pub message: Option<String>,
    /// The command that fixes it, for the user to run in a terminal. The
    /// command of the first action, when the state needs a fix.
    pub fix: Option<String>,
    /// The CLI that was checked. `None` when none was found, or the
    /// location the user set is not valid.
    pub program: Option<String>,
    /// True when `program` is the location the user set, not a `PATH`
    /// lookup.
    pub from_override: bool,
    /// The location the user set, valid or not. `None` to use `PATH`.
    pub location: Option<String>,
    /// Whether new sessions offer this agent.
    pub enabled: bool,
    /// The commands the user can run from Settings > Coding agents, first
    /// the one that fixes the state.
    pub actions: Vec<AgentAction>,
    /// Why there are no actions when the state would have some: the
    /// program's path cannot be written as a terminal command.
    pub actions_problem: Option<String>,
    /// The account Claude Code is signed in to. Always `None` for Codex and
    /// Cursor, whose accounts are read on request (see
    /// [`account::read_codex_account`] and [`account::read_cursor_account`]).
    pub account: Option<AgentAccount>,
    /// The plan checked, by id. `None` for the Default plan.
    pub plan: Option<String>,
    /// The plan's label. `None` for the Default plan.
    pub plan_label: Option<String>,
}

/// Which CLI a session of an agent runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProgramChoice {
    /// The CLI to run, and whether it is the location the user set.
    Found { program: PathBuf, from_override: bool },
    /// No location set and none on `PATH`.
    NotFound,
    /// The location the user set cannot run. The message names the path.
    Invalid(String),
}

/// `kind`'s settings in `settings`.
pub fn cli_settings(settings: &Settings, kind: AgentKind) -> &AgentCli {
    match kind {
        AgentKind::Claude => &settings.agent_clis.claude,
        AgentKind::Codex => &settings.agent_clis.codex,
        AgentKind::Cursor => &settings.agent_clis.cursor,
    }
}

/// Check a location the user set for an agent CLI: a full path to a file
/// that exists and, on Unix, that someone may run. Returns the path, or
/// why it cannot be used. Reads the file's metadata.
///
/// On Unix the file it resolves to must also be safe from other users,
/// because sessions run it with the user's sign-in: it must be owned by
/// the user or root, and neither it nor its folder may be writable by
/// everyone. A group-writable file or folder is allowed, since macOS makes
/// `/usr/local/bin` writable by the admin group.
pub fn check_location(location: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(location);
    if !path.is_absolute() {
        return Err(format!("'{}' is not a full path.", location));
    }
    let meta = std::fs::metadata(&path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("'{}' does not exist.", location),
        _ => format!("Could not read '{}': {}", location, e),
    })?;
    if !meta.is_file() {
        return Err(format!("'{}' is not a file.", location));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return Err(format!("'{}' is not executable.", location));
        }
        check_ownership(location, &path)?;
    }
    Ok(path)
}

/// Refuse a location whose real file is owned by another user, or whose
/// real file or folder anyone can write. Checks the file a symlink points
/// to, since that is what runs.
#[cfg(unix)]
fn check_ownership(location: &str, path: &Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let target = path
        .canonicalize()
        .map_err(|e| format!("Could not resolve '{}': {}", location, e))?;
    let shown = if target == path { format!("'{}'", location) } else { format!("'{}' (the file '{}' links to)", target.display(), location) };
    let meta = std::fs::metadata(&target).map_err(|e| format!("Could not read {}: {}", shown, e))?;
    let folder = target.parent().unwrap_or(Path::new("/"));
    let folder_meta = std::fs::metadata(folder).map_err(|e| format!("Could not read '{}': {}", folder.display(), e))?;
    // Safety: getuid has no preconditions and cannot fail.
    let user = unsafe { libc::getuid() };
    match ownership_problem(&shown, folder, meta.uid(), meta.mode(), folder_meta.mode(), user) {
        Some(problem) => Err(problem),
        None => Ok(()),
    }
}

/// Why a program file owned by `owner` with `mode`, in `folder` with
/// `folder_mode`, is not safe to run for `user`, or `None`. Group write is
/// allowed; write for everyone, or another owner than `user` or root, is not.
#[cfg(unix)]
fn ownership_problem(shown: &str, folder: &Path, owner: u32, mode: u32, folder_mode: u32, user: u32) -> Option<String> {
    if owner != user && owner != 0 {
        return Some(format!("{} belongs to another user, so they could change what runs.", shown));
    }
    if mode & 0o002 != 0 {
        return Some(format!("{} can be changed by anyone on this computer.", shown));
    }
    if folder_mode & 0o002 != 0 {
        return Some(format!(
            "The folder '{}' can be changed by anyone on this computer, so the program in it could be replaced.",
            folder.display()
        ));
    }
    None
}

/// The CLI a session of `kind` runs, given its settings `cli`. A location
/// that is set must pass [`check_location`]; a wrong one is never
/// replaced by `lookup`. With no location, `lookup` searches `PATH` for
/// the binary name.
pub fn choose_program(kind: AgentKind, cli: &AgentCli, lookup: impl FnOnce(&str) -> Option<PathBuf>) -> ProgramChoice {
    match cli.path.as_deref() {
        Some(location) => match check_location(location) {
            Ok(program) => ProgramChoice::Found { program, from_override: true },
            Err(problem) => ProgramChoice::Invalid(format!(
                "The {} location you set cannot be used: {} Change it in Settings > Coding agents.",
                kind.label(),
                problem
            )),
        },
        None => match lookup(kind.binary()) {
            Some(program) => ProgramChoice::Found { program, from_override: false },
            None => ProgramChoice::NotFound,
        },
    }
}

/// What [`check_install`] found: the CLI, new enough to run, or why not.
enum InstallCheck {
    Installed { program: PathBuf, from_override: bool, version: String },
    Failed { found: Option<(PathBuf, bool)>, state: SetupState, version: Option<String>, message: Option<String> },
}

/// Find and version-check `kind`'s CLI, with its settings `cli`. Blocks.
fn check_install(kind: AgentKind, cli: &AgentCli) -> InstallCheck {
    let failed = |found: Option<(PathBuf, bool)>, state, version, message| InstallCheck::Failed { found, state, version, message };
    let (program, from_override) = match choose_program(kind, cli, crate::core::tools::find_binary_on_path_or_reprobe) {
        ProgramChoice::Found { program, from_override } => (program, from_override),
        ProgramChoice::NotFound => return failed(None, SetupState::NotInstalled, None, None),
        ProgramChoice::Invalid(message) => return failed(None, SetupState::LocationInvalid, None, Some(message)),
    };
    let found = Some((program.clone(), from_override));
    let output = match launch::read_version(&program) {
        Ok(output) => output,
        Err(message) => return failed(found, SetupState::Unknown, None, Some(message)),
    };
    match launch::check_version(kind, &output) {
        Ok((major, minor, patch)) => InstallCheck::Installed { program, from_override, version: format!("{}.{}.{}", major, minor, patch) },
        Err(message) => match launch::parse_version(&output) {
            Some(_) => failed(found, SetupState::TooOld, Some(output.trim().to_string()), None),
            None => failed(found, SetupState::Unknown, None, Some(message)),
        },
    }
}

/// The setup of `plan` (`None`: the Default plan) given what
/// [`check_install`] found. Runs the sign-in check when the CLI is
/// installed. Blocks.
fn plan_setup(kind: AgentKind, cli: &AgentCli, plan: Option<&AgentPlan>, install: &InstallCheck) -> AgentSetup {
    match install {
        InstallCheck::Failed { found, state, version, message } => {
            let found = found.as_ref().map(|(program, from_override)| (program.as_path(), *from_override));
            let mut checked = setup(kind, cli, found, *state, version.clone(), plan);
            if message.is_some() {
                checked.message = message.clone();
            }
            checked
        }
        InstallCheck::Installed { program, from_override, version } => {
            let found = Some((program.as_path(), *from_override));
            if let Some(missing) = plan.and_then(|p| missing_plan_folder(kind, p)) {
                // Signing in would make the folder again without Automatic's
                // permissions, so no action is offered: the plan is removed
                // and added again instead.
                let mut checked = setup(kind, cli, found, SetupState::SignedOut, Some(version.clone()), plan);
                checked.actions = Vec::new();
                checked.fix = None;
                checked.actions_problem = Some(missing.clone());
                checked.message = Some(missing);
                return checked;
            }
            match read_sign_in(kind, program, plan) {
                Ok((state, account)) => {
                    let mut checked = setup(kind, cli, found, state, Some(version.clone()), plan);
                    checked.account = account;
                    checked
                }
                Err(message) => unknown(kind, cli, found, Some(version.clone()), message, plan),
            }
        }
    }
}

/// Find, version-check and sign-in-check `kind`'s CLI for `plan` (`None`:
/// the Default plan), with its settings `cli`. Blocks.
pub fn check_agent(kind: AgentKind, cli: &AgentCli, plan: Option<&AgentPlan>) -> AgentSetup {
    plan_setup(kind, cli, plan, &check_install(kind, cli))
}

/// [`check_agent`] for the Default plan and then each of `cli`'s plans, in
/// the order they were added. The CLI is found and version-checked once.
/// Blocks.
pub fn check_agent_plans(kind: AgentKind, cli: &AgentCli) -> Vec<AgentSetup> {
    let install = check_install(kind, cli);
    std::iter::once(None)
        .chain(cli.plans.iter().map(Some))
        .map(|plan| plan_setup(kind, cli, plan, &install))
        .collect()
}

/// Save where `kind`'s CLI is. An empty or blank `path` clears the
/// location, so the CLI is found on `PATH`. A new location is saved only
/// when [`check_location`] accepts it, and its error is returned
/// otherwise. A location the same as the stored one is left as it is,
/// unchecked; [`check_agent`] reports it either way. The comparison and
/// the check run against the settings the write is checked against, so a
/// concurrent change cannot slip past them. Nothing else changes.
pub fn save_cli_location(kind: AgentKind, path: Option<String>) -> Result<(), String> {
    let path = path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
    crate::core::try_update_settings(crate::core::SettingsRead::Strict, |mut settings| {
        let cli = cli_settings_mut(&mut settings, kind);
        if let Some(location) = &path {
            if cli.path.as_ref() != Some(location) {
                check_location(location)?;
            }
        }
        cli.path = path.clone();
        Ok(settings)
    })
}

/// Save whether new sessions offer `kind`. Nothing else changes, so a
/// page that read the location earlier cannot write it back.
pub fn save_cli_enabled(kind: AgentKind, enabled: bool) -> Result<(), String> {
    crate::core::update_settings(crate::core::SettingsRead::Strict, |mut settings| {
        cli_settings_mut(&mut settings, kind).enabled = enabled;
        settings
    })
}

fn cli_settings_mut(settings: &mut Settings, kind: AgentKind) -> &mut AgentCli {
    match kind {
        AgentKind::Claude => &mut settings.agent_clis.claude,
        AgentKind::Codex => &mut settings.agent_clis.codex,
        AgentKind::Cursor => &mut settings.agent_clis.cursor,
    }
}

/// `id`'s plan among `cli`'s plans. `None` for the Default plan. Refuses an
/// id that is not there, such as a plan the user removed.
pub fn find_plan<'a>(kind: AgentKind, cli: &'a AgentCli, id: Option<&str>) -> Result<Option<&'a AgentPlan>, String> {
    let Some(id) = id else { return Ok(None) };
    cli.plans.iter().find(|p| p.id == id).map(Some).ok_or_else(|| {
        format!(
            "The plan {} was removed from {}. Start a new session with another plan, or add the plan again in Settings > Coding agents.",
            id,
            kind.label()
        )
    })
}

/// The CLI a session of `kind` on `plan` (`None`: the Default plan) runs,
/// and the plan, refused unless a session can start. Reads the agent's
/// settings, and fails when they cannot be read rather than guess. Refuses
/// a plan that was removed. Blocks.
pub fn ready_program(kind: AgentKind, plan: Option<&str>) -> Result<(PathBuf, Option<AgentPlan>), String> {
    let settings = crate::core::read_settings()?;
    let cli = cli_settings(&settings, kind);
    let plan = find_plan(kind, cli, plan)?.cloned();
    if let Some(plan) = &plan {
        check_plan_folder(kind, plan)?;
    }
    let checked = check_agent(kind, cli, plan.as_ref());
    if !checked.state.can_start() {
        let message = checked.message.unwrap_or_else(|| format!("{} is not ready", plan_name(kind, plan.as_ref())));
        return Err(match checked.fix {
            Some(fix) => format!("{} Run: {}", message, fix),
            None => message,
        });
    }
    let program = checked
        .program
        .map(PathBuf::from)
        .ok_or_else(|| format!("{} was checked, but its path was not kept", kind.label()))?;
    Ok((program, plan))
}

/// The name of `kind` on `plan` for messages: "Claude Code" for the
/// Default plan, "Claude Code · Work" for a plan labelled Work.
pub fn plan_name(kind: AgentKind, plan: Option<&AgentPlan>) -> String {
    match plan {
        None => kind.label().to_string(),
        Some(plan) => format!("{} · {}", kind.label(), plan.label),
    }
}

/// The variables that point `kind`'s CLI at `plan`'s folder:
/// `CLAUDE_CONFIG_DIR` for Claude Code, `CODEX_HOME` for Codex. None for
/// the Default plan, which keeps whatever the login shell set, and none
/// for an agent without plans.
pub fn plan_env(kind: AgentKind, plan: Option<&AgentPlan>) -> Vec<(String, String)> {
    match (plan, plan_env_name(kind)) {
        (Some(plan), Some(name)) => vec![(name.to_string(), plan.home.clone())],
        _ => Vec::new(),
    }
}

/// The variable that names a plan's folder for `kind`'s CLI. `None` for an
/// agent without plans.
pub fn plan_env_name(kind: AgentKind) -> Option<&'static str> {
    match kind {
        AgentKind::Claude => Some("CLAUDE_CONFIG_DIR"),
        AgentKind::Codex => Some("CODEX_HOME"),
        AgentKind::Cursor => None,
    }
}

/// The folder every plan folder is in: `<automatic dir>/agent-homes`. A
/// plan's folder is `<root>/<agent>/<id>`.
pub fn agent_homes_root() -> Result<PathBuf, String> {
    Ok(crate::core::get_automatic_dir()?.join("agent-homes"))
}

/// The longest plan label, in characters.
pub const MAX_PLAN_LABEL: usize = 40;

/// `label`, trimmed, when it can name a new plan of `kind` among `cli`'s
/// plans, or why not. It must be 1 to [`MAX_PLAN_LABEL`] characters on one
/// line, not "Default", and not the label of another plan, ignoring case.
/// `renaming` is the id of the plan being renamed, whose own label is
/// allowed.
pub fn checked_plan_label(kind: AgentKind, cli: &AgentCli, label: &str, renaming: Option<&str>) -> Result<String, String> {
    let label = label.trim();
    if label.is_empty() {
        return Err("Give the plan a name.".into());
    }
    let length = label.chars().count();
    if length > MAX_PLAN_LABEL {
        return Err(format!("A plan name can be at most {} characters. This one has {}.", MAX_PLAN_LABEL, length));
    }
    if label.chars().any(char::is_control) {
        return Err("A plan name must be one line of text.".into());
    }
    if label.eq_ignore_ascii_case("default") {
        return Err("\"Default\" is the name of the plan the CLI uses on its own. Choose another name.".into());
    }
    let folded = label.to_lowercase();
    if cli.plans.iter().any(|p| Some(p.id.as_str()) != renaming && p.label.to_lowercase() == folded) {
        return Err(format!("{} already has a plan called \"{}\". Choose another name.", kind.label(), label));
    }
    Ok(label.to_string())
}

/// Add a plan called `label` to `kind`: make its folder under
/// [`agent_homes_root`], readable only by the user, and save it. Returns
/// the plan. The folder is removed again when the save fails. The new plan
/// is signed out until the user signs in with its Sign in action.
pub fn add_plan(kind: AgentKind, label: &str) -> Result<AgentPlan, String> {
    let root = agent_homes_root()?;
    add_plan_in(&root, kind, label, &uuid::Uuid::new_v4().simple().to_string())
}

/// [`add_plan`] with the folder root and the new id given.
fn add_plan_in(root: &Path, kind: AgentKind, label: &str, id: &str) -> Result<AgentPlan, String> {
    if !kind.has_plans() {
        return Err(format!("{} can be signed in to one account only, so it has no other plans.", kind.label()));
    }
    // Checked before the folder is made, so a refused name leaves nothing.
    checked_plan_label(kind, cli_settings(&crate::core::read_settings()?, kind), label, None)?;
    let home = root.join(kind.id()).join(id);
    let text = home.to_string_lossy().into_owned();
    if let Some(bad) = text.chars().find(|c| !is_safe_path_char(*c)) {
        return Err(format!(
            "The plan folder '{}' holds '{}', so Automatic could not sign it in from a terminal tab.",
            text,
            bad.escape_default()
        ));
    }
    make_private_folder(&home)?;
    let added = std::cell::RefCell::new(None);
    let saved = crate::core::try_update_settings(crate::core::SettingsRead::Strict, |mut settings| {
        let cli = cli_settings_mut(&mut settings, kind);
        let label = checked_plan_label(kind, cli, label, None)?;
        let plan = AgentPlan { id: id.to_string(), label, home: text.clone() };
        cli.plans.push(plan.clone());
        *added.borrow_mut() = Some(plan);
        Ok(settings)
    });
    match (saved, added.into_inner()) {
        (Ok(()), Some(plan)) => {
            // The new folder gets the user-level config global sync keeps.
            // A failure leaves the plan usable and shows as drift.
            for error in crate::sync::plan_homes::sync_new_plan(kind, &plan) {
                eprintln!("[automatic] the new plan {} did not get all its settings: {}", plan.label, error);
            }
            Ok(plan)
        }
        (Ok(()), None) => Err("The plan was not saved.".into()),
        (Err(e), _) => {
            if let Err(cleanup) = std::fs::remove_dir(&home) {
                eprintln!("[automatic] could not remove the unused plan folder {}: {}", home.display(), cleanup);
            }
            Err(e)
        }
    }
}

/// Make `folder`, which must not exist, and any missing parents. On Unix
/// they are made readable only by the user, since the folder holds a sign-in.
fn make_private_folder(folder: &Path) -> Result<(), String> {
    let parent = folder.parent().ok_or_else(|| format!("{} has no parent folder", folder.display()))?;
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .recursive(true)
        .create(parent)
        .map_err(|e| format!("Could not create {}: {}", parent.display(), e))?;
    builder
        .recursive(false)
        .create(folder)
        .map_err(|e| format!("Could not create {}: {}", folder.display(), e))
}

/// Rename `kind`'s plan `id` to `label`, checked as for a new plan.
pub fn rename_plan(kind: AgentKind, id: &str, label: &str) -> Result<(), String> {
    crate::core::try_update_settings(crate::core::SettingsRead::Strict, |mut settings| {
        let cli = cli_settings_mut(&mut settings, kind);
        let label = checked_plan_label(kind, cli, label, Some(id))?;
        let plan = cli
            .plans
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| format!("{} has no plan {}. It may have been removed.", kind.label(), id))?;
        plan.label = label;
        Ok(settings)
    })
}

/// Remove `kind`'s plan `id`. Refused while `in_use` says a running session
/// uses it. With `delete_folder`, its folder goes too, with the sign-in and
/// the sessions the CLI kept there; see [`delete_plan_folder`]. The plan is
/// removed from the settings first, so no session starts on it meanwhile.
pub fn remove_plan(kind: AgentKind, id: &str, delete_folder: bool, in_use: impl Fn(&str) -> bool) -> Result<(), String> {
    if in_use(id) {
        return Err("A running session uses this plan. Stop the session, then remove the plan.".into());
    }
    let removed: std::cell::RefCell<Option<AgentPlan>> = std::cell::RefCell::new(None);
    crate::core::try_update_settings(crate::core::SettingsRead::Strict, |mut settings| {
        let cli = cli_settings_mut(&mut settings, kind);
        let at = cli
            .plans
            .iter()
            .position(|p| p.id == id)
            .ok_or_else(|| format!("{} has no plan {}. It may have been removed already.", kind.label(), id))?;
        *removed.borrow_mut() = Some(cli.plans.remove(at));
        Ok(settings)
    })?;
    match removed.into_inner() {
        Some(plan) if delete_folder => delete_plan_folder(&agent_homes_root()?, kind, &plan),
        _ => Ok(()),
    }
}

/// Delete `plan`'s folder, only when it is `<root>/<agent>/<id>` itself:
/// the folder must not be a symlink, and its real path must be that path
/// under the real `root`. A settings file edited by hand therefore cannot
/// make this delete anything else. A folder that is already gone is fine.
pub fn delete_plan_folder(root: &Path, kind: AgentKind, plan: &AgentPlan) -> Result<(), String> {
    let home = Path::new(&plan.home);
    match real_plan_folder(root, kind, plan) {
        Ok(None) => Ok(()),
        Ok(Some(real_home)) => std::fs::remove_dir_all(&real_home)
            .map_err(|e| format!("The plan was removed, but its folder {} could not be deleted: {}", home.display(), e)),
        Err(why) => Err(format!("The plan was removed, but its folder {} was kept: {}", home.display(), why)),
    }
}

/// The real path of `plan`'s folder when it is `<root>/<agent>/<id>`
/// itself, `None` when it does not exist, or why it cannot be used: an id
/// Automatic does not make, a link, not a folder, or a real path anywhere
/// else. A settings file edited by hand therefore cannot point a CLI at,
/// or have Automatic delete, any other folder.
fn real_plan_folder(root: &Path, kind: AgentKind, plan: &AgentPlan) -> Result<Option<PathBuf>, String> {
    if !crate::core::is_plan_id(&plan.id) {
        return Err("its id is not one Automatic makes.".into());
    }
    let home = Path::new(&plan.home);
    let meta = match std::fs::symlink_metadata(home) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    if meta.file_type().is_symlink() {
        return Err("it is a link.".into());
    }
    if !meta.is_dir() {
        return Err("it is not a folder.".into());
    }
    let real_root = root.canonicalize().map_err(|e| format!("could not resolve {}: {}", root.display(), e))?;
    let real_home = home.canonicalize().map_err(|e| e.to_string())?;
    if real_home != real_root.join(kind.id()).join(&plan.id) {
        return Err("it is not inside Automatic's plan folders.".into());
    }
    Ok(Some(real_home))
}

/// Why `plan`'s folder is missing, when it is: the user deleted it. `None`
/// when it is there, or when it cannot be checked (the launch check says
/// why then).
fn missing_plan_folder(kind: AgentKind, plan: &AgentPlan) -> Option<String> {
    let root = agent_homes_root().ok()?;
    match real_plan_folder(&root, kind, plan) {
        Ok(None) => check_plan_folder(kind, plan).err(),
        _ => None,
    }
}

/// Refuse `plan` unless its folder is the one Automatic made for it under
/// [`agent_homes_root`] and still exists. Every CLI run for a plan checks
/// this first, so the CLI never gets another folder, or makes a missing
/// one with its own permissions.
pub fn check_plan_folder(kind: AgentKind, plan: &AgentPlan) -> Result<(), String> {
    let name = plan_name(kind, Some(plan));
    match real_plan_folder(&agent_homes_root()?, kind, plan) {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(format!(
            "The folder of {} is missing, so it has no sign-in. Remove the plan in Settings > Coding agents and add it again.",
            name
        )),
        Err(why) => Err(format!("The folder of {} cannot be used: {} Remove the plan and add it again.", name, why)),
    }
}

/// Refuse to start a CLI on `plan` unless `kind` still has it, with the
/// same folder, and the folder passes [`check_plan_folder`]. The registry
/// runs this under its lock, which [`remove_plan`]'s caller also holds, so
/// a removal and a start cannot interleave. Reads the settings. Blocks.
pub fn confirm_plan(kind: AgentKind, plan: &AgentPlan) -> Result<(), String> {
    let settings = crate::core::read_settings()?;
    let stored = find_plan(kind, cli_settings(&settings, kind), Some(&plan.id))?;
    if stored.map(|p| p.home.as_str()) != Some(plan.home.as_str()) {
        return Err(format!("The folder of {} changed while the session started. Try again.", plan_name(kind, Some(plan))));
    }
    check_plan_folder(kind, plan)
}

/// The setup for `state`. `found` is the CLI checked and whether it is the
/// location the user set; `None` when there is none.
fn setup(kind: AgentKind, cli: &AgentCli, found: Option<(&Path, bool)>, state: SetupState, version: Option<String>, plan: Option<&AgentPlan>) -> AgentSetup {
    let (actions, actions_problem) = match actions(kind, state, found.map(|(program, _)| program), plan) {
        Ok(actions) => (actions, None),
        Err(problem) => (Vec::new(), Some(problem)),
    };
    let fix = if state == SetupState::Ready { None } else { actions.first().map(|a| a.command.clone()) };
    AgentSetup {
        agent: kind,
        label: kind.label(),
        state,
        version,
        message: advice(kind, state, plan),
        fix,
        program: found.map(|(program, _)| program.to_string_lossy().into_owned()),
        from_override: found.is_some_and(|(_, from_override)| from_override),
        location: cli.path.clone(),
        enabled: cli.enabled,
        actions,
        actions_problem,
        account: None,
        plan: plan.map(|p| p.id.clone()),
        plan_label: plan.map(|p| p.label.clone()),
    }
}

fn unknown(kind: AgentKind, cli: &AgentCli, found: Option<(&Path, bool)>, version: Option<String>, message: String, plan: Option<&AgentPlan>) -> AgentSetup {
    let mut checked = setup(kind, cli, found, SetupState::Unknown, version, plan);
    checked.message = Some(message);
    checked
}

/// The sentence that says what is wrong in `state`. `None` when ready.
/// [`check_agent`] replaces it for [`SetupState::LocationInvalid`] and
/// [`SetupState::Unknown`], whose cause it knows. A sign-in message names
/// `plan` when it is not the Default plan.
pub fn advice(kind: AgentKind, state: SetupState, plan: Option<&AgentPlan>) -> Option<String> {
    let (min_major, min_minor, min_patch) = kind.minimum_version();
    let label = kind.label();
    let signed_in = plan_name(kind, plan);
    match state {
        SetupState::Ready => None,
        SetupState::NotInstalled => Some(format!("{} is not installed.", label)),
        SetupState::TooOld => Some(format!("{} is older than {}.{}.{}.", label, min_major, min_minor, min_patch)),
        SetupState::SignedOut => Some(format!("{} is not signed in.", signed_in)),
        SetupState::ApiKey => Some(match kind {
            AgentKind::Claude => format!("{} is signed in with an API key, so sessions bill your API account, not your Claude plan.", signed_in),
            AgentKind::Codex => format!("{} is signed in with an API key, so sessions bill your API account, not your ChatGPT plan.", signed_in),
            AgentKind::Cursor => format!("{} is signed in with an API key, so sessions bill your API account, not your Cursor plan.", signed_in),
        }),
        SetupState::LocationInvalid => Some(format!("The {} location you set cannot be used.", label)),
        SetupState::Unknown => Some(format!("{} did not answer as expected.", label)),
    }
}

/// The command that installs `kind`'s CLI. `None` when Automatic offers no
/// install action.
fn install_command(kind: AgentKind) -> Option<&'static str> {
    match kind {
        AgentKind::Claude => Some("curl -fsSL https://claude.ai/install.sh | bash"),
        AgentKind::Codex => Some("npm install -g @openai/codex"),
        // TODO(agent-sessions): offer `curl https://cursor.com/install -fsS | bash`
        // once Cursor's docs confirm it. On 2026-12-21 cursor.com/install
        // served Cursor's installer, but Cursor's CLI docs redirected to
        // another vendor's site, so the command could not be checked
        // against Cursor's own documentation.
        AgentKind::Cursor => None,
    }
}

/// The CLI's arguments for each action.
fn action_args(kind: AgentKind, id: ActionId) -> &'static str {
    match (kind, id) {
        (AgentKind::Claude, ActionId::SignIn) => "auth login",
        (AgentKind::Claude, ActionId::SignOut) => "auth logout",
        (AgentKind::Codex, ActionId::SignIn) => "login",
        (AgentKind::Codex, ActionId::SignOut) => "logout",
        (AgentKind::Cursor, ActionId::SignIn) => "login",
        (AgentKind::Cursor, ActionId::SignOut) => "logout",
        (_, ActionId::Update) => "update",
        // Install runs no CLI; see `install_command`.
        (_, ActionId::Install) => "",
    }
}

/// The actions for `state`, first the one that fixes it. Each runs the CLI
/// at `program`, in single quotes. Errors when `program` holds a character
/// outside [`is_safe_path_char`], so the quoted path means the same in
/// bash, zsh and fish, or when the command is not one the terminal accepts.
///
/// For a `plan` other than the Default, Sign in and Sign out start with the
/// plan's variable, as `CLAUDE_CONFIG_DIR='<folder>' '<program>' auth login`,
/// so they act on that plan's folder. Its folder must pass
/// [`is_safe_path_char`] too. Update runs as for the Default plan: it
/// changes the one program every plan shares.
///
/// TODO(agent-sessions): on Windows the terminal runs PowerShell, where a
/// quoted path needs `& '<path>' args` to run. Agent sessions exclude
/// Windows for now (see `launch::terminate_group`), so the actions are
/// built for POSIX shells only.
pub fn actions(kind: AgentKind, state: SetupState, program: Option<&Path>, plan: Option<&AgentPlan>) -> Result<Vec<AgentAction>, String> {
    let wanted: &[(ActionId, &'static str)] = match state {
        SetupState::Ready => &[(ActionId::Update, "Update"), (ActionId::SignIn, "Switch account"), (ActionId::SignOut, "Sign out")],
        SetupState::ApiKey => &[(ActionId::SignIn, "Sign in with your plan")],
        SetupState::SignedOut => &[(ActionId::SignIn, "Sign in")],
        SetupState::TooOld => &[(ActionId::Update, "Update")],
        SetupState::NotInstalled => &[(ActionId::Install, "Install")],
        SetupState::LocationInvalid | SetupState::Unknown => &[],
    };
    wanted
        .iter()
        .filter(|(id, _)| *id != ActionId::Install || install_command(kind).is_some())
        .map(|&(id, label)| {
            let command = match (id, program) {
                (ActionId::Install, _) => install_command(kind).unwrap_or_default().to_string(),
                (_, Some(program)) => {
                    let text = program.to_string_lossy();
                    if let Some(bad) = text.chars().find(|c| !is_safe_path_char(*c)) {
                        return Err(format!(
                            "The path of {} holds '{}', so Automatic cannot run it safely from a terminal tab. Run the command yourself, or move {} to a path without it.",
                            kind.label(),
                            bad.escape_default(),
                            kind.binary()
                        ));
                    }
                    let run = format!("{} {}", shell_quote(&text), action_args(kind, id));
                    match plan.filter(|_| matches!(id, ActionId::SignIn | ActionId::SignOut)) {
                        Some(plan) => {
                            if let Some(bad) = plan.home.chars().find(|c| !is_safe_path_char(*c)) {
                                return Err(format!(
                                    "The folder of the plan {} holds '{}', so Automatic cannot sign it in safely from a terminal tab.",
                                    plan.label,
                                    bad.escape_default()
                                ));
                            }
                            let name = plan_env_name(kind).ok_or_else(|| format!("{} has no plans.", kind.label()))?;
                            format!("{}={} {}", name, shell_quote(&plan.home), run)
                        }
                        None => run,
                    }
                }
                (_, None) => return Err(format!("No {} program was found to run.", kind.label())),
            };
            let command = crate::terminal::shell::checked_command(&command)
                .map_err(|problem| format!("The path of {} cannot be run from a terminal tab. {}", kind.label(), problem))?
                .to_string();
            Ok(AgentAction { id, label, command })
        })
        .collect()
}

/// Whether a program path may hold `c` in a fix command. Letters, digits,
/// space and `/ . _ - + @ ~ ,` only: inside single quotes none of them is
/// special to bash, zsh or fish. Fish reads `\` and `'` as escapes even
/// there, so they are refused with every other shell character.
pub fn is_safe_path_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, ' ' | '/' | '.' | '_' | '-' | '+' | '@' | '~' | ',')
}

/// `text` as one POSIX shell word: in single quotes, with each single
/// quote written as `'\''`.
pub fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// Run the CLI's sign-in status command in a new private folder, with the
/// same environment a session gets, so the answer matches what the session will use, `plan`'s
/// folder included. Blocks, for at most [`launch::CLI_CHECK_LIMIT`].
fn read_sign_in(kind: AgentKind, program: &Path, plan: Option<&AgentPlan>) -> Result<(SetupState, Option<AgentAccount>), String> {
    let args: &[&str] = match kind {
        AgentKind::Claude => &["auth", "status", "--json"],
        AgentKind::Codex => &["login", "status"],
        AgentKind::Cursor => &["status", "--format", "json"],
    };
    // A private working folder, so no folder's own agent config is read.
    let folder = launch::private_check_folder()?;
    let mut command = crate::spawn_safe::safe_command_captured(program);
    command.args(args).current_dir(folder.path());
    for name in REMOVED_ENV {
        command.env_remove(name);
    }
    if let Some(plan) = plan {
        check_plan_folder(kind, plan)?;
    }
    for (name, value) in plan_env(kind, plan) {
        command.env(name, value);
    }
    let what = format!("the {} sign-in check", kind.label());
    let output = launch::output_within(command, launch::CLI_CHECK_LIMIT, &what)
        .map_err(|e| format!("Could not check whether {} is signed in: {}", kind.label(), e))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    match kind {
        AgentKind::Claude => Ok((parse_claude_auth(&stdout)?, account::parse_claude_account(&stdout))),
        AgentKind::Codex => Ok((parse_codex_login(output.status.success(), &stdout), None)),
        AgentKind::Cursor => Ok((parse_cursor_status(&stdout)?, None)),
    }
}

/// The account `kind`'s CLI at `program` is signed in to on `plan`, or
/// `None` when it is signed out. Claude Code answers through its sign-in
/// status; Codex through its app-server, which takes about a second. Each
/// is time-limited to [`launch::CLI_CHECK_LIMIT`].
pub async fn read_account(kind: AgentKind, program: PathBuf, plan: Option<AgentPlan>) -> Result<Option<AgentAccount>, String> {
    match kind {
        AgentKind::Claude => tokio::task::spawn_blocking(move || read_sign_in(kind, &program, plan.as_ref()))
            .await
            .map_err(|e| format!("Could not check the Claude Code account: {}", e))?
            .map(|(_, account)| account),
        AgentKind::Codex => {
            if let Some(plan) = &plan {
                check_plan_folder(kind, plan)?;
            }
            account::read_codex_account(program, plan_env(kind, plan.as_ref())).await
        }
        AgentKind::Cursor => {
            if plan.is_some() {
                return Err("Cursor has only its Default plan.".into());
            }
            account::read_cursor_account(program).await
        }
    }
}

/// How much of `plan` (`None`: the Default plan) is used, asked of `kind`'s
/// CLI at `program`. Starts no session and sends no message, so it uses no
/// quota. Claude Code and Codex ask their servers, which takes several
/// seconds. Cursor reports no limits, so only its account is read.
pub async fn read_plan_usage(kind: AgentKind, program: PathBuf, plan: Option<AgentPlan>) -> Result<PlanUsage, String> {
    if let Some(plan) = &plan {
        check_plan_folder(kind, plan)?;
    }
    let env = plan_env(kind, plan.as_ref());
    match kind {
        AgentKind::Claude => claude_plan_usage(&model_list::read_claude_usage(program, env).await?),
        AgentKind::Codex => account::read_codex_usage(program, env).await,
        AgentKind::Cursor => {
            let account = read_account(kind, program, plan).await?;
            Ok(PlanUsage { plan: None, account, limits: Vec::new() })
        }
    }
}

/// `claude auth status --json`: `loggedIn`, and `authMethod` of
/// `claude.ai` for a plan login.
pub fn parse_claude_auth(stdout: &str) -> Result<SetupState, String> {
    let json: Value = serde_json::from_str(stdout.trim())
        .map_err(|_| "Could not read the output of `claude auth status`".to_string())?;
    match (json.get("loggedIn").and_then(Value::as_bool), json.get("authMethod").and_then(Value::as_str)) {
        (Some(false), _) => Ok(SetupState::SignedOut),
        (Some(true), Some("claude.ai")) => Ok(SetupState::Ready),
        (Some(true), _) => Ok(SetupState::ApiKey),
        (None, _) => Err("`claude auth status` did not say whether it is signed in".to_string()),
    }
}

/// `cursor-agent status --format json`: `isAuthenticated`, and
/// `hasAccessToken` for a sign-in with the user's Cursor account. A sign-in
/// with no access token is read as an API key: Cursor's status does not
/// name the method (checked with 2026.10.22), and an API key holds no
/// account token.
pub fn parse_cursor_status(stdout: &str) -> Result<SetupState, String> {
    let json: Value = serde_json::from_str(stdout.trim())
        .map_err(|_| "Could not read the output of `cursor-agent status`".to_string())?;
    match (json.get("isAuthenticated").and_then(Value::as_bool), json.get("hasAccessToken").and_then(Value::as_bool)) {
        (Some(false), _) => Ok(SetupState::SignedOut),
        (Some(true), Some(false)) => Ok(SetupState::ApiKey),
        (Some(true), _) => Ok(SetupState::Ready),
        (None, _) => Err("`cursor-agent status` did not say whether it is signed in".to_string()),
    }
}

/// `codex login status`: exits 0 when signed in and names the method,
/// such as "Logged in using ChatGPT".
pub fn parse_codex_login(success: bool, stdout: &str) -> SetupState {
    if !success {
        return SetupState::SignedOut;
    }
    if stdout.to_lowercase().contains("api key") {
        SetupState::ApiKey
    } else {
        SetupState::Ready
    }
}

/// Stand-in agent CLIs for tests that run them.
#[cfg(all(test, unix))]
pub(crate) mod test_cli {
    use std::path::{Path, PathBuf};

    use super::AgentKind;

    /// A stub of `kind`'s CLI in `dir`, new enough and signed in with a
    /// plan. Claude Code's sign-in names the plan folder it was given as the
    /// email, and its `get_usage` says one weekly limit is 58% used. Codex's
    /// app-server answers `account/read` with the folder as the email,
    /// `account/rateLimits/read` sent after it with one weekly limit 71%
    /// used, and `model/list` with one model named after the folder.
    /// Cursor's `status` and `about` answer signed in as "default", and its
    /// `acp` answers `initialize`, and `session/new` and
    /// `cursor/list_available_models` with one model, Auto.
    pub(crate) fn stub(dir: &Path, kind: AgentKind) -> PathBuf {
        let body = match kind {
            AgentKind::Claude => r#"case "$1" in
  --version) echo "9.9.9 (Claude Code)" ;;
  auth) printf '{"loggedIn":true,"authMethod":"claude.ai","email":"%s"}\n' "${CLAUDE_CONFIG_DIR:-default}" ;;
  *)
    while read -r line; do
      case "$line" in
        *'"subtype":"get_usage"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"plan-usage","response":{"subscription_type":"max","rate_limits_available":true,"rate_limits":{"limits":[{"group":"weekly","percent":58}]}}}}' ;;
      esac
    done ;;
esac
"#
            .to_string(),
            AgentKind::Codex => r#"case "$1" in
  --version) echo "codex-cli 9.9.9" ;;
  login) echo "Logged in using ChatGPT" ;;
  app-server)
    while read -r line; do
      case "$line" in
        *'"id":1,'*|*'"id":1}'*) echo '{"jsonrpc":"2.0","id":1,"result":{}}' ;;
        *'"method":"account/read"'*) printf '{"jsonrpc":"2.0","id":2,"result":{"account":{"email":"%s"}}}\n' "${CODEX_HOME:-default}" ;;
        *'"method":"account/rateLimits/read"'*) echo '{"jsonrpc":"2.0","id":3,"result":{"rateLimits":{"limitId":"codex","planType":"plus","primary":{"usedPercent":71,"windowDurationMins":10080}}}}' ;;
        *'"method":"model/list"'*) printf '{"jsonrpc":"2.0","id":2,"result":{"data":[{"model":"m%s"}]}}\n' "$(basename "${CODEX_HOME:-default}")" ;;
      esac
    done ;;
esac
"#
            .to_string(),
            AgentKind::Cursor => r#"case "$1" in
  --version) echo "2026.12.15-abc1234" ;;
  status) echo '{"status":"authenticated","isAuthenticated":true,"hasAccessToken":true,"userInfo":{"email":"default"}}' ;;
  about) echo '{"cliVersion":"2026.12.15-abc1234","subscriptionTier":"Pro+","userEmail":"default"}' ;;
  acp)
    while read -r line; do
      case "$line" in
        *'"method":"initialize"'*) echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}' ;;
        *'"method":"session/new"'*) echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s","models":{"currentModelId":"default[]","availableModels":[{"modelId":"default[]","name":"Auto"}]}}}' ;;
        *'"method":"cursor/list_available_models"'*) echo '{"jsonrpc":"2.0","id":2,"result":{"models":[{"value":"default","name":"Auto","configOptions":[]}]}}' ;;
      esac
    done ;;
esac
"#
            .to_string(),
        };
        let path = dir.join(kind.binary());
        std::fs::write(&path, format!("#!/bin/sh\n{}", body)).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_claude_sign_in_states() {
        assert_eq!(
            parse_claude_auth(r#"{"loggedIn":true,"authMethod":"claude.ai"}"#),
            Ok(SetupState::Ready)
        );
        assert_eq!(
            parse_claude_auth(r#"{"loggedIn":true,"authMethod":"console"}"#),
            Ok(SetupState::ApiKey)
        );
        assert_eq!(
            parse_claude_auth(r#"{"loggedIn":false,"authMethod":"none"}"#),
            Ok(SetupState::SignedOut)
        );
        assert!(parse_claude_auth("Not JSON").is_err());
        assert!(parse_claude_auth("{}").is_err());
    }

    #[test]
    fn reads_codex_sign_in_states() {
        assert_eq!(parse_codex_login(true, "Logged in using ChatGPT\n"), SetupState::Ready);
        assert_eq!(parse_codex_login(true, "Logged in using an API key - sk-***\n"), SetupState::ApiKey);
        assert_eq!(parse_codex_login(false, "Not logged in\n"), SetupState::SignedOut);
    }

    #[test]
    fn every_blocking_state_has_a_message_and_a_fix() {
        let program = Path::new("/usr/local/bin/agent");
        for kind in AgentKind::ALL {
            for state in [SetupState::NotInstalled, SetupState::TooOld, SetupState::SignedOut, SetupState::ApiKey] {
                let found = (state != SetupState::NotInstalled).then_some((program, false));
                let checked = setup(kind, &AgentCli::default(), found, state, None, None);
                // TODO(agent-sessions): Cursor has no Install action yet; see `install_command`.
                let no_install = kind == AgentKind::Cursor && state == SetupState::NotInstalled;
                assert!(checked.message.is_some() && (checked.fix.is_some() || no_install), "{:?} {:?}", kind, state);
                assert_eq!(checked.fix.as_deref(), checked.actions.first().map(|a| a.command.as_str()));
            }
            let ready = setup(kind, &AgentCli::default(), Some((program, false)), SetupState::Ready, None, None);
            assert_eq!((ready.message, ready.fix), (None, None));
        }
    }

    #[test]
    fn each_state_offers_its_actions() {
        let program = Some(Path::new("/opt/bin/claude"));
        let ids = |state| actions(AgentKind::Claude, state, program, None).unwrap().iter().map(|a| (a.id, a.label)).collect::<Vec<_>>();
        assert_eq!(
            ids(SetupState::Ready),
            vec![(ActionId::Update, "Update"), (ActionId::SignIn, "Switch account"), (ActionId::SignOut, "Sign out")]
        );
        assert_eq!(ids(SetupState::ApiKey), vec![(ActionId::SignIn, "Sign in with your plan")]);
        assert_eq!(ids(SetupState::SignedOut), vec![(ActionId::SignIn, "Sign in")]);
        assert_eq!(ids(SetupState::TooOld), vec![(ActionId::Update, "Update")]);
        assert!(ids(SetupState::LocationInvalid).is_empty());
        assert!(ids(SetupState::Unknown).is_empty());
        let install = actions(AgentKind::Codex, SetupState::NotInstalled, None, None).unwrap();
        assert_eq!(install[0].command, "npm install -g @openai/codex");
    }

    #[test]
    fn action_commands_run_the_chosen_program() {
        let claude = actions(AgentKind::Claude, SetupState::Ready, Some(Path::new("/opt/bin/claude")), None).unwrap();
        let commands: Vec<&str> = claude.iter().map(|a| a.command.as_str()).collect();
        assert_eq!(commands, ["'/opt/bin/claude' update", "'/opt/bin/claude' auth login", "'/opt/bin/claude' auth logout"]);
        let codex = actions(AgentKind::Codex, SetupState::Ready, Some(Path::new("/opt/bin/codex")), None).unwrap();
        let commands: Vec<&str> = codex.iter().map(|a| a.command.as_str()).collect();
        assert_eq!(commands, ["'/opt/bin/codex' update", "'/opt/bin/codex' login", "'/opt/bin/codex' logout"]);
    }

    #[test]
    fn quotes_paths_with_spaces() {
        assert_eq!(shell_quote("/Applications/My Tools/claude"), "'/Applications/My Tools/claude'");
        assert_eq!(shell_quote("/Users/o'brien/bin/claude"), "'/Users/o'\\''brien/bin/claude'");
        let checked = actions(AgentKind::Claude, SetupState::SignedOut, Some(Path::new("/Users/me/My Tools/claude")), None).unwrap();
        assert_eq!(checked[0].command, "'/Users/me/My Tools/claude' auth login");
        let checked = actions(AgentKind::Claude, SetupState::SignedOut, Some(Path::new("/opt/a+b/x@1,y~/claude-2.1_x")), None).unwrap();
        assert_eq!(checked[0].command, "'/opt/a+b/x@1,y~/claude-2.1_x' auth login");
    }

    #[test]
    fn a_path_with_shell_characters_gives_no_actions() {
        for bad in ["\\", "'", "\"", "$", "`", ";", "&", "|", "<", ">", "(", ")", "*", "?", "[", "]", "{", "}", "!", "#", "\n", "\t"] {
            let path = format!("/Users/me/x{}y/claude", bad);
            let err = actions(AgentKind::Claude, SetupState::Ready, Some(Path::new(&path)), None).unwrap_err();
            assert!(err.contains("cannot run it safely"), "{:?}: {}", bad, err);
        }
        // The fish break-out from the review: `\'` then a command.
        let err = actions(AgentKind::Codex, SetupState::SignedOut, Some(Path::new("/tmp/a\\';touch x;'/codex")), None).unwrap_err();
        assert!(err.contains("cannot run it safely"), "{}", err);
        let checked = setup(AgentKind::Claude, &AgentCli::default(), Some((Path::new("/x/$(id)/claude"), true)), SetupState::Ready, None, None);
        assert!(checked.actions.is_empty() && checked.actions_problem.is_some());
        // Install runs no path, so it is still offered.
        assert_eq!(actions(AgentKind::Codex, SetupState::NotInstalled, None, None).unwrap().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn quoted_paths_reach_the_shell_as_one_word() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("my tools");
        std::fs::create_dir(&folder).unwrap();
        let script = folder.join("agent");
        std::fs::write(&script, "#!/bin/sh\necho \"ran $1 $2\"\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let command = actions(AgentKind::Claude, SetupState::SignedOut, Some(&script), None).unwrap().remove(0).command;
        let output = std::process::Command::new("/bin/sh").args(["-c", &command]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout), "ran auth login\n");
    }

    #[test]
    fn a_path_the_terminal_refuses_gives_no_actions() {
        let err = actions(AgentKind::Claude, SetupState::SignedOut, Some(Path::new("/Users/zoë/bin/claude")), None).unwrap_err();
        assert!(err.contains("cannot run it safely"), "{}", err);
        let checked = setup(AgentKind::Claude, &AgentCli::default(), Some((Path::new("/Users/zoë/bin/claude"), true)), SetupState::SignedOut, None, None);
        assert!(checked.actions.is_empty() && checked.fix.is_none() && checked.actions_problem.is_some());
    }

    #[test]
    fn without_a_location_the_path_lookup_decides() {
        let cli = AgentCli::default();
        let found = choose_program(AgentKind::Codex, &cli, |name| Some(PathBuf::from(format!("/usr/bin/{}", name))));
        assert_eq!(found, ProgramChoice::Found { program: PathBuf::from("/usr/bin/codex"), from_override: false });
        assert_eq!(choose_program(AgentKind::Codex, &cli, |_| None), ProgramChoice::NotFound);
    }

    #[cfg(unix)]
    #[test]
    fn a_valid_location_wins_over_path() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("claude");
        std::fs::write(&program, "#!/bin/sh\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cli = AgentCli { path: Some(program.to_string_lossy().into_owned()), enabled: true, plans: Vec::new() };
        let chosen = choose_program(AgentKind::Claude, &cli, |_| panic!("PATH is not searched"));
        assert_eq!(chosen, ProgramChoice::Found { program, from_override: true });
    }

    #[test]
    fn a_wrong_location_never_falls_back_to_path() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing");
        let cases = [
            ("claude".to_string(), "is not a full path"),
            (missing.to_string_lossy().into_owned(), "does not exist"),
            (dir.path().to_string_lossy().into_owned(), "is not a file"),
        ];
        for (location, problem) in cases {
            let cli = AgentCli { path: Some(location.clone()), enabled: true, plans: Vec::new() };
            match choose_program(AgentKind::Claude, &cli, |_| panic!("PATH is not searched")) {
                ProgramChoice::Invalid(message) => {
                    assert!(message.contains(&location) && message.contains(problem), "{}", message)
                }
                other => panic!("{:?} for {}", other, location),
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_location_that_cannot_run_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("claude");
        std::fs::write(&program, "not a program").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o644)).unwrap();
        let err = check_location(&program.to_string_lossy()).unwrap_err();
        assert!(err.contains("is not executable"), "{}", err);
    }

    #[test]
    fn an_invalid_location_cannot_start_and_says_why() {
        let cli = AgentCli { path: Some("/nowhere/claude".into()), enabled: true, plans: Vec::new() };
        let checked = check_agent(AgentKind::Claude, &cli, None);
        assert_eq!(checked.state, SetupState::LocationInvalid);
        assert!(!checked.state.can_start());
        assert!(checked.message.unwrap().contains("/nowhere/claude"));
        assert_eq!((checked.program, checked.location.as_deref()), (None, Some("/nowhere/claude")));
        assert!(checked.actions.is_empty() && checked.fix.is_none());
    }

    #[test]
    fn only_plan_and_api_key_logins_can_start() {
        assert!(SetupState::Ready.can_start());
        assert!(SetupState::ApiKey.can_start());
        for state in [SetupState::SignedOut, SetupState::TooOld, SetupState::NotInstalled, SetupState::LocationInvalid, SetupState::Unknown] {
            assert!(!state.can_start());
        }
    }

    /// An executable at `dir/name` running `body`, mode 0755.
    #[cfg(unix)]
    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{}", body)).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    #[test]
    fn saving_a_location_checks_it_and_changes_nothing_else() {
        let _home = crate::core::temp_test_home();
        crate::core::update_settings(crate::core::SettingsRead::Strict, |s| Settings { sync_mode: "copy".into(), ..s }).unwrap();
        save_cli_enabled(AgentKind::Codex, false).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let program = script(dir.path(), "codex", "");
        let location = program.to_string_lossy().into_owned();

        save_cli_location(AgentKind::Codex, Some(format!("  {}  ", location))).unwrap();
        let stored = crate::core::read_settings().unwrap();
        assert_eq!(stored.agent_clis.codex, AgentCli { path: Some(location.clone()), enabled: false, plans: Vec::new() }, "the switch is kept");
        assert_eq!(stored.agent_clis.claude, AgentCli::default());
        assert_eq!(stored.sync_mode, "copy");

        // A wrong new location is refused and nothing changes.
        let err = save_cli_location(AgentKind::Codex, Some("/nowhere/codex".into())).unwrap_err();
        assert!(err.contains("/nowhere/codex"), "{}", err);
        assert_eq!(crate::core::read_settings().unwrap().agent_clis.codex.path.as_deref(), Some(location.as_str()));

        // Saving the stored location again is not checked, even once it went wrong.
        std::fs::remove_file(&program).unwrap();
        save_cli_location(AgentKind::Codex, Some(location.clone())).unwrap();

        // Blank clears it.
        save_cli_location(AgentKind::Codex, Some("   ".into())).unwrap();
        assert_eq!(crate::core::read_settings().unwrap().agent_clis.codex, AgentCli { path: None, enabled: false, plans: Vec::new() });
    }

    #[cfg(unix)]
    #[test]
    fn the_switch_changes_only_enabled() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        let location = script(dir.path(), "claude", "").to_string_lossy().into_owned();
        save_cli_location(AgentKind::Claude, Some(location.clone())).unwrap();
        save_cli_enabled(AgentKind::Claude, false).unwrap();
        assert_eq!(
            crate::core::read_settings().unwrap().agent_clis.claude,
            AgentCli { path: Some(location.clone()), enabled: false, plans: Vec::new() }
        );
        // The location went wrong meanwhile: the switch still saves and keeps it.
        std::fs::remove_dir_all(dir.path()).unwrap();
        save_cli_enabled(AgentKind::Claude, true).unwrap();
        assert_eq!(crate::core::read_settings().unwrap().agent_clis.claude, AgentCli { path: Some(location), enabled: true, plans: Vec::new() });
    }

    #[cfg(unix)]
    #[test]
    fn a_location_anyone_can_change_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let program = script(dir.path(), "claude", "");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o777)).unwrap();
        let err = check_location(&program.to_string_lossy()).unwrap_err();
        assert!(err.contains("can be changed by anyone"), "{}", err);

        let open = dir.path().join("open");
        std::fs::create_dir(&open).unwrap();
        let inside = script(&open, "claude", "");
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).unwrap();
        let err = check_location(&inside.to_string_lossy()).unwrap_err();
        assert!(err.contains("The folder") && err.contains("can be changed by anyone"), "{}", err);

        // A link is judged by the file it points to.
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&inside, &link).unwrap();
        let err = check_location(&link.to_string_lossy()).unwrap_err();
        assert!(err.contains("can be changed by anyone"), "{}", err);
    }

    #[cfg(unix)]
    #[test]
    fn a_group_writable_location_is_allowed() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("bin");
        std::fs::create_dir(&folder).unwrap();
        let program = script(&folder, "claude", "");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o775)).unwrap();
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o775)).unwrap();
        assert!(check_location(&program.to_string_lossy()).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_or_root_may_own_the_program() {
        let folder = Path::new("/opt/bin");
        assert_eq!(ownership_problem("'x'", folder, 501, 0o755, 0o755, 501), None);
        assert_eq!(ownership_problem("'x'", folder, 0, 0o755, 0o775, 501), None, "root, and a group-writable folder");
        let other = ownership_problem("'x'", folder, 502, 0o755, 0o755, 501).unwrap();
        assert!(other.contains("belongs to another user"), "{}", other);
        assert!(ownership_problem("'x'", folder, 501, 0o757, 0o755, 501).unwrap().contains("anyone"));
        assert!(ownership_problem("'x'", folder, 501, 0o755, 0o1777, 501).unwrap().contains("The folder '/opt/bin'"));
    }

    #[cfg(unix)]
    #[test]
    fn ready_program_refuses_a_saved_location_that_is_wrong() {
        let _home = crate::core::temp_test_home();
        save_cli_enabled(AgentKind::Claude, true).unwrap();
        crate::core::update_settings(crate::core::SettingsRead::Strict, |mut s| {
            s.agent_clis.claude.path = Some("/nowhere/claude".into());
            s
        })
        .unwrap();
        let err = ready_program(AgentKind::Claude, None).unwrap_err();
        assert!(err.contains("/nowhere/claude") && err.contains("cannot be used"), "{}", err);
    }

    #[cfg(unix)]
    #[test]
    fn ready_program_runs_the_saved_location_and_reads_its_account() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        let program = script(
            dir.path(),
            "claude",
            r#"case "$1" in
  --version) echo "9.9.9 (Claude Code)" ;;
  auth) echo '{"loggedIn":true,"authMethod":"claude.ai","email":"you@example.com","planTier":"max_5x"}' ;;
  *) exit 2 ;;
esac
"#,
        );
        save_cli_location(AgentKind::Claude, Some(program.to_string_lossy().into_owned())).unwrap();
        assert_eq!(ready_program(AgentKind::Claude, None).unwrap(), (program.clone(), None));

        let settings = crate::core::read_settings().unwrap();
        let checked = check_agent(AgentKind::Claude, cli_settings(&settings, AgentKind::Claude), None);
        assert_eq!(checked.state, SetupState::Ready);
        assert!(checked.from_override);
        assert_eq!(checked.version.as_deref(), Some("9.9.9"));
        let account = checked.account.expect("the account from auth status");
        assert_eq!((account.email.as_str(), account.plan.as_deref()), ("you@example.com", Some("Max (5x)")));
    }
    // ── Plans ────────────────────────────────────────────────────────────────

    fn plan(id: &str, label: &str, home: &str) -> AgentPlan {
        AgentPlan { id: id.into(), label: label.into(), home: home.into() }
    }

    const PLAN_ID: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn plan_labels_are_checked() {
        let cli = AgentCli { plans: vec![plan(PLAN_ID, "Work", "/h")], ..AgentCli::default() };
        let check = |label: &str, renaming: Option<&str>| checked_plan_label(AgentKind::Claude, &cli, label, renaming);
        assert_eq!(check("  Personal  ", None), Ok("Personal".to_string()));
        assert!(check("   ", None).unwrap_err().contains("Give the plan a name"));
        assert!(check(&"x".repeat(41), None).unwrap_err().contains("at most 40"));
        assert_eq!(check(&"é".repeat(40), None).map(|l| l.chars().count()), Ok(40), "characters, not bytes");
        assert!(check("default", None).unwrap_err().contains("Default"));
        assert!(check("DEFAULT", None).is_err());
        assert!(check("work", None).unwrap_err().contains("already has a plan"));
        assert!(check("a\nb", None).unwrap_err().contains("one line"));
        assert_eq!(check("WORK", Some(PLAN_ID)), Ok("WORK".to_string()), "a plan may keep its own name");
    }

    #[test]
    fn the_plan_env_names_each_cli_folder() {
        let work = plan(PLAN_ID, "Work", "/homes/work");
        assert_eq!(plan_env(AgentKind::Claude, Some(&work)), vec![("CLAUDE_CONFIG_DIR".to_string(), "/homes/work".to_string())]);
        assert_eq!(plan_env(AgentKind::Codex, Some(&work)), vec![("CODEX_HOME".to_string(), "/homes/work".to_string())]);
        assert!(plan_env(AgentKind::Claude, None).is_empty(), "the Default plan sets nothing");
    }

    #[test]
    fn plan_actions_sign_in_with_the_plan_folder() {
        let work = plan(PLAN_ID, "Work", "/Users/me/.automatic/agent-homes/claude/x");
        let claude = actions(AgentKind::Claude, SetupState::Ready, Some(Path::new("/opt/bin/claude")), Some(&work)).unwrap();
        let commands: Vec<&str> = claude.iter().map(|a| a.command.as_str()).collect();
        assert_eq!(
            commands,
            [
                "'/opt/bin/claude' update",
                "CLAUDE_CONFIG_DIR='/Users/me/.automatic/agent-homes/claude/x' '/opt/bin/claude' auth login",
                "CLAUDE_CONFIG_DIR='/Users/me/.automatic/agent-homes/claude/x' '/opt/bin/claude' auth logout",
            ]
        );
        let codex = actions(AgentKind::Codex, SetupState::SignedOut, Some(Path::new("/opt/bin/codex")), Some(&work)).unwrap();
        assert_eq!(codex[0].command, "CODEX_HOME='/Users/me/.automatic/agent-homes/claude/x' '/opt/bin/codex' login");
        let bad = plan(PLAN_ID, "Work", "/Users/x$(id)/h");
        let err = actions(AgentKind::Claude, SetupState::SignedOut, Some(Path::new("/opt/bin/claude")), Some(&bad)).unwrap_err();
        assert!(err.contains("plan Work") && err.contains("cannot sign it in safely"), "{}", err);
    }

    #[cfg(unix)]
    #[test]
    fn a_plan_action_reaches_the_cli_with_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let program = script(dir.path(), "claude", "echo \"$CLAUDE_CONFIG_DIR $1 $2\"\n");
        let home = dir.path().join("my plan");
        let work = plan(PLAN_ID, "Work", &home.to_string_lossy());
        let command = actions(AgentKind::Claude, SetupState::SignedOut, Some(&program), Some(&work)).unwrap().remove(0).command;
        let output = std::process::Command::new("/bin/sh").args(["-c", &command]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout), format!("{} auth login\n", home.display()));
    }

    #[test]
    fn a_plan_setup_names_its_plan() {
        let work = plan(PLAN_ID, "Work", "/h");
        let checked = setup(AgentKind::Codex, &AgentCli::default(), Some((Path::new("/opt/codex"), false)), SetupState::SignedOut, None, Some(&work));
        assert_eq!((checked.plan.as_deref(), checked.plan_label.as_deref()), (Some(PLAN_ID), Some("Work")));
        assert_eq!(checked.message.as_deref(), Some("Codex · Work is not signed in."));
        let default = setup(AgentKind::Codex, &AgentCli::default(), Some((Path::new("/opt/codex"), false)), SetupState::SignedOut, None, None);
        assert_eq!((default.plan, default.plan_label), (None, None));
        assert_eq!(default.message.as_deref(), Some("Codex is not signed in."));
    }

    #[cfg(unix)]
    #[test]
    fn plans_are_added_renamed_and_removed() {
        use std::os::unix::fs::PermissionsExt;
        let _home = crate::core::temp_test_home();
        let added = add_plan(AgentKind::Claude, " Work ").unwrap();
        assert_eq!(added.label, "Work");
        assert!(crate::core::is_plan_id(&added.id));
        let root = agent_homes_root().unwrap();
        assert_eq!(PathBuf::from(&added.home), root.join("claude").join(&added.id));
        let mode = std::fs::metadata(&added.home).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "only the user can read the sign-in");

        assert!(add_plan(AgentKind::Claude, "work").unwrap_err().contains("already has a plan"));
        assert!(add_plan(AgentKind::Codex, "work").is_ok(), "labels are unique per agent only");
        assert_eq!(std::fs::read_dir(root.join("claude")).unwrap().count(), 1, "a refused name makes no folder");

        rename_plan(AgentKind::Claude, &added.id, "Team").unwrap();
        assert!(rename_plan(AgentKind::Claude, "ffffffffffffffffffffffffffffffff", "X").is_err());
        let settings = crate::core::read_settings().unwrap();
        assert_eq!(settings.agent_clis.claude.plans[0].label, "Team");

        // Kept folder: the plan goes, the sign-in stays on disk.
        let kept = add_plan(AgentKind::Claude, "Spare").unwrap();
        remove_plan(AgentKind::Claude, &kept.id, false, |_| false).unwrap();
        assert!(Path::new(&kept.home).is_dir());

        let err = remove_plan(AgentKind::Claude, &added.id, true, |id| id == added.id).unwrap_err();
        assert!(err.contains("running session"), "{}", err);
        assert_eq!(crate::core::read_settings().unwrap().agent_clis.claude.plans.len(), 1, "nothing removed while live");

        remove_plan(AgentKind::Claude, &added.id, true, |_| false).unwrap();
        assert!(!Path::new(&added.home).exists());
        assert!(crate::core::read_settings().unwrap().agent_clis.claude.plans.is_empty());
        assert!(remove_plan(AgentKind::Claude, &added.id, true, |_| false).is_err(), "already gone");
    }

    #[cfg(unix)]
    #[test]
    fn a_plan_folder_outside_the_root_is_never_deleted() {
        let root = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let outside = elsewhere.path().join(PLAN_ID);
        std::fs::create_dir(&outside).unwrap();
        let err = delete_plan_folder(root.path(), AgentKind::Claude, &plan(PLAN_ID, "W", &outside.to_string_lossy())).unwrap_err();
        assert!(err.contains("not inside"), "{}", err);
        assert!(outside.is_dir());

        // A link inside the root that points out is refused too.
        std::fs::create_dir(root.path().join("claude")).unwrap();
        let link = root.path().join("claude").join(PLAN_ID);
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        let err = delete_plan_folder(root.path(), AgentKind::Claude, &plan(PLAN_ID, "W", &link.to_string_lossy())).unwrap_err();
        assert!(err.contains("is a link"), "{}", err);
        assert!(outside.is_dir());

        // Another agent's folder, or a path that climbs out, is not this plan's.
        std::fs::remove_file(&link).unwrap();
        std::fs::create_dir(&link).unwrap();
        let err = delete_plan_folder(root.path(), AgentKind::Codex, &plan(PLAN_ID, "W", &link.to_string_lossy())).unwrap_err();
        assert!(err.contains("not inside"), "{}", err);
        let climbing = root.path().join("claude").join("..").join("..").join(elsewhere.path().file_name().unwrap()).join(PLAN_ID);
        assert!(delete_plan_folder(root.path(), AgentKind::Claude, &plan(PLAN_ID, "W", &climbing.to_string_lossy())).is_err());
        assert!(outside.is_dir());
        // A made-up id is refused before anything is read.
        assert!(delete_plan_folder(root.path(), AgentKind::Claude, &plan("..", "W", &link.to_string_lossy())).is_err());

        delete_plan_folder(root.path(), AgentKind::Claude, &plan(PLAN_ID, "W", &link.to_string_lossy())).unwrap();
        assert!(!link.exists());
        delete_plan_folder(root.path(), AgentKind::Claude, &plan(PLAN_ID, "W", &link.to_string_lossy())).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn ready_program_runs_the_plan_and_refuses_a_removed_one() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        // Signed in only when the plan's folder is set.
        let program = script(
            dir.path(),
            "claude",
            r#"case "$1" in
  --version) echo "9.9.9 (Claude Code)" ;;
  auth) if [ -n "$CLAUDE_CONFIG_DIR" ] && [ "$CLAUDE_CONFIG_DIR" != "$DEFAULT_DIR" ]; then
          echo '{"loggedIn":true,"authMethod":"claude.ai","email":"work@example.com"}'
        else
          echo '{"loggedIn":false}'
        fi ;;
  *) exit 2 ;;
esac
"#,
        );
        save_cli_location(AgentKind::Claude, Some(program.to_string_lossy().into_owned())).unwrap();
        let work = add_plan(AgentKind::Claude, "Work").unwrap();
        assert_eq!(ready_program(AgentKind::Claude, Some(&work.id)).unwrap(), (program.clone(), Some(work.clone())));

        let settings = crate::core::read_settings().unwrap();
        let all = check_agent_plans(AgentKind::Claude, cli_settings(&settings, AgentKind::Claude));
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].plan.as_deref(), Some(work.id.as_str()));
        assert_eq!(all[1].account.as_ref().map(|a| a.email.as_str()), Some("work@example.com"));

        remove_plan(AgentKind::Claude, &work.id, true, |_| false).unwrap();
        let err = ready_program(AgentKind::Claude, Some(&work.id)).unwrap_err();
        assert!(err.contains(&format!("The plan {} was removed", work.id)), "{}", err);
    }
    #[cfg(unix)]
    #[test]
    fn a_plan_folder_outside_the_root_or_missing_never_runs() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        let program = test_cli::stub(dir.path(), AgentKind::Claude);
        save_cli_location(AgentKind::Claude, Some(program.to_string_lossy().into_owned())).unwrap();
        let work = add_plan(AgentKind::Claude, "Work").unwrap();
        // A hand-edited settings file points the plan elsewhere.
        let elsewhere = tempfile::tempdir().unwrap();
        crate::core::update_settings(crate::core::SettingsRead::Strict, |mut s| {
            s.agent_clis.claude.plans[0].home = elsewhere.path().to_string_lossy().into_owned();
            s
        })
        .unwrap();
        let err = ready_program(AgentKind::Claude, Some(&work.id)).unwrap_err();
        assert!(err.contains("cannot be used") && err.contains("not inside"), "{}", err);
        let settings = crate::core::read_settings().unwrap();
        let checked = check_agent_plans(AgentKind::Claude, cli_settings(&settings, AgentKind::Claude));
        assert_eq!(checked[1].state, SetupState::Unknown, "the sign-in check never runs there");
        assert!(checked[1].account.is_none());

        // Back in place, but the folder was deleted: the CLI would make it again.
        crate::core::update_settings(crate::core::SettingsRead::Strict, |mut s| {
            s.agent_clis.claude.plans[0].home = work.home.clone();
            s
        })
        .unwrap();
        assert!(ready_program(AgentKind::Claude, Some(&work.id)).is_ok());
        std::fs::remove_dir_all(&work.home).unwrap();
        let err = ready_program(AgentKind::Claude, Some(&work.id)).unwrap_err();
        assert!(err.contains("is missing"), "{}", err);
        assert!(!Path::new(&work.home).exists(), "the check makes nothing");
    }

    #[cfg(unix)]
    #[test]
    fn confirm_plan_refuses_a_removed_or_moved_plan() {
        let _home = crate::core::temp_test_home();
        let work = add_plan(AgentKind::Codex, "Work").unwrap();
        assert!(confirm_plan(AgentKind::Codex, &work).is_ok());
        let moved = AgentPlan { home: "/tmp".into(), ..work.clone() };
        assert!(confirm_plan(AgentKind::Codex, &moved).unwrap_err().contains("changed"));
        remove_plan(AgentKind::Codex, &work.id, false, |_| false).unwrap();
        assert!(confirm_plan(AgentKind::Codex, &work).unwrap_err().contains("was removed"));
    }

    #[test]
    fn reads_cursor_sign_in_states() {
        assert_eq!(parse_cursor_status(r#"{"status":"unauthenticated","isAuthenticated":false}"#), Ok(SetupState::SignedOut));
        assert_eq!(
            parse_cursor_status(r#"{"status":"authenticated","isAuthenticated":true,"hasAccessToken":true}"#),
            Ok(SetupState::Ready)
        );
        assert_eq!(
            parse_cursor_status(r#"{"status":"authenticated","isAuthenticated":true,"hasAccessToken":false}"#),
            Ok(SetupState::ApiKey)
        );
        assert!(parse_cursor_status(r#"{"status":"authenticated"}"#).is_err());
        assert!(parse_cursor_status("Not logged in").is_err());
    }

    #[test]
    fn cursor_signs_in_and_out_without_plans() {
        let program = Some(Path::new("/opt/bin/cursor-agent"));
        let ready = actions(AgentKind::Cursor, SetupState::Ready, program, None).unwrap();
        let commands: Vec<&str> = ready.iter().map(|a| a.command.as_str()).collect();
        assert_eq!(commands, ["'/opt/bin/cursor-agent' update", "'/opt/bin/cursor-agent' login", "'/opt/bin/cursor-agent' logout"]);
        assert!(actions(AgentKind::Cursor, SetupState::NotInstalled, None, None).unwrap().is_empty());
        assert!(plan_env(AgentKind::Cursor, Some(&plan(PLAN_ID, "Work", "/h"))).is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cursor_is_checked_and_its_account_read_on_its_default_plan_only() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        let program = test_cli::stub(dir.path(), AgentKind::Cursor);
        assert_eq!(program.file_name().unwrap(), "cursor-agent");
        save_cli_location(AgentKind::Cursor, Some(program.to_string_lossy().into_owned())).unwrap();
        let settings = crate::core::read_settings().unwrap();
        let checked = check_agent(AgentKind::Cursor, cli_settings(&settings, AgentKind::Cursor), None);
        assert_eq!((checked.state, checked.version.as_deref()), (SetupState::Ready, Some("2026.12.15")));
        let account = read_account(AgentKind::Cursor, program.clone(), None).await.unwrap().unwrap();
        assert_eq!((account.email.as_str(), account.plan.as_deref()), ("default", Some("Pro+")));
        let work = plan(PLAN_ID, "Work", "/h");
        assert!(read_account(AgentKind::Cursor, program, Some(work)).await.is_err());
        assert!(add_plan(AgentKind::Cursor, "Work").unwrap_err().contains("one account only"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn codex_reads_the_account_of_the_plan_it_is_given() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        let program = test_cli::stub(dir.path(), AgentKind::Codex);
        let work = add_plan(AgentKind::Codex, "Work").unwrap();
        let account = read_account(AgentKind::Codex, program.clone(), Some(work.clone())).await.unwrap().unwrap();
        assert_eq!(account.email, work.home);
        let account = read_account(AgentKind::Codex, program, None).await.unwrap().unwrap();
        assert_eq!(account.email, "default", "the Default plan sets no folder");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn plan_usage_is_read_for_the_plan_it_is_given() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        let shown = |usage: &PlanUsage| usage.limits.iter().map(|l| (l.label.clone(), l.percent)).collect::<Vec<_>>();

        let claude = test_cli::stub(dir.path(), AgentKind::Claude);
        let usage = read_plan_usage(AgentKind::Claude, claude, None).await.unwrap();
        assert_eq!((usage.plan.as_deref(), shown(&usage)), (Some("Max"), vec![("Weekly".to_string(), 58.0)]));

        let codex = test_cli::stub(dir.path(), AgentKind::Codex);
        let work = add_plan(AgentKind::Codex, "Work").unwrap();
        let usage = read_plan_usage(AgentKind::Codex, codex, Some(work.clone())).await.unwrap();
        assert_eq!(shown(&usage), vec![("Weekly".to_string(), 71.0)]);
        assert_eq!(usage.account.unwrap().email, work.home, "it ran in the plan's folder");

        let cursor = test_cli::stub(dir.path(), AgentKind::Cursor);
        let usage = read_plan_usage(AgentKind::Cursor, cursor, None).await.unwrap();
        assert!(usage.limits.is_empty());
        assert_eq!(usage.account.unwrap().plan.as_deref(), Some("Pro+"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn plan_usage_fails_when_the_cli_stops_or_the_plan_folder_is_gone() {
        use std::os::unix::fs::PermissionsExt;
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        let stops = dir.path().join("stops");
        std::fs::write(&stops, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&stops, std::fs::Permissions::from_mode(0o755)).unwrap();
        for kind in [AgentKind::Claude, AgentKind::Codex] {
            let err = read_plan_usage(kind, stops.clone(), None).await.unwrap_err();
            assert!(err.contains("report its plan limits") || err.contains("Could not write"), "{:?}: {}", kind, err);
        }

        let claude = test_cli::stub(dir.path(), AgentKind::Claude);
        let work = add_plan(AgentKind::Claude, "Work").unwrap();
        std::fs::remove_dir_all(&work.home).unwrap();
        let err = read_plan_usage(AgentKind::Claude, claude, Some(work)).await.unwrap_err();
        assert!(err.contains("is missing"), "{}", err);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn codex_limits_stand_without_its_account() {
        use std::os::unix::fs::PermissionsExt;
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("codex");
        // The limits come first, and the account call fails.
        let script = r#"#!/bin/sh
while read -r line; do
  case "$line" in
    *'"method":"initialize"'*) echo '{"id":1,"result":{}}' ;;
    *'"method":"account/rateLimits/read"'*)
      echo '{"id":3,"result":{"rateLimits":{"primary":{"usedPercent":5,"windowDurationMins":300}}}}'
      echo '{"id":2,"error":{"message":"no account"}}' ;;
  esac
done
"#;
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let usage = read_plan_usage(AgentKind::Codex, program, None).await.unwrap();
        assert_eq!((usage.limits[0].label.as_str(), usage.limits[0].percent), ("5-hour", 5.0));
        assert_eq!(usage.account, None);
    }

    #[cfg(unix)]
    #[test]
    fn a_plan_whose_folder_was_deleted_shows_as_signed_out_with_no_sign_in() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        let program = test_cli::stub(dir.path(), AgentKind::Claude);
        save_cli_location(AgentKind::Claude, Some(program.to_string_lossy().into_owned())).unwrap();
        let work = add_plan(AgentKind::Claude, "Work").unwrap();
        std::fs::remove_dir_all(&work.home).unwrap();
        let settings = crate::core::read_settings().unwrap();
        let checked = check_agent(AgentKind::Claude, cli_settings(&settings, AgentKind::Claude), Some(&work));
        assert_eq!(checked.state, SetupState::SignedOut);
        assert!(checked.actions.is_empty() && checked.fix.is_none());
        assert!(checked.message.unwrap().contains("is missing"));
        assert!(!Path::new(&work.home).exists(), "the check never makes the folder again");
    }
}
