use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use super::*;

// ── Project Profiles ─────────────────────────────────────────────────────────
//
// A profile is the live counterpart of a project template. It holds the same
// library references a template holds (skills, MCP servers, providers, agents,
// sub-agents, commands, hooks, rules) plus contexts, but stays attached:
// saving it brings every attached project back in step. Stored as JSON files in
// `~/.automatic/library/profiles/{name}.json`.
//
// Profiles write their references into a project's own lists in
// `project.json`, so every existing mechanism (save → sync, drift detection,
// the `sync_projects_referencing_*` sweeps, autodetect) keeps working
// unchanged. `Project::profile_contributions` records every entry each
// profile provides, whether the profile added it or adopted an entry the
// project already had, so a later reconcile can remove exactly that. Entries
// no attached profile lists are the project's own and are never touched.
//
// The lists are committed but the record is not. Teammates can hold different
// profiles under one name, and each one's record covers only their own
// version, so the committed lists settle on the union of those versions.
//
// Contexts follow the same rules, with two additions. A slug in
// `Project::contexts` is only offered to agents when this checkout applies a
// profile that lists it (see `core::project_context_entries`), so a committed
// slug grants nothing by itself. And groups also provide contexts, so a slug
// either kind of provider still holds is never removed by the other.

/// The canonical `file_rules` key. Profile rules are attached here, the same
/// key the Rules tab and `apply_templates_to_project` use.
pub(super) const PROJECT_RULES_KEY: &str = "_project";

/// A profile: a named, live bundle of library references.
#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct ProjectProfile {
    pub name: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub codex_plugins: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub claude_plugins: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub droid_plugins: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pi_plugins: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub opencode_plugins: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub gemini_plugins: BTreeMap<String, bool>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub mcp_servers: Vec<String>,
    #[serde(default)]
    pub providers: Vec<String>,
    #[serde(default)]
    pub agents: Vec<String>,
    /// Workspace sub-agent machine names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub user_agents: Vec<String>,
    /// Workspace command machine names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub user_commands: Vec<String>,
    /// Hook machine names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hooks: Vec<String>,
    /// Rule machine names, attached to `file_rules["_project"]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<String>,
    /// Context slugs, added to `Project::contexts`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contexts: Vec<String>,
    /// Author/provider metadata for profiles installed from a remote source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub _author: Option<serde_json::Value>,
    /// Fields this version does not know, kept so a save from here does not
    /// drop what a newer version wrote.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

// ── Default profile ──────────────────────────────────────────────────────────

const DEFAULT_PROFILE_NAME: &str = "Automatic Defaults";
const DEFAULT_PROFILE_MARKER: &str = "default_profile_seeded";
const DEFAULT_PROFILE_DESCRIPTION: &str = "The rules and skills Automatic recommends.";
const DEFAULT_PROFILE_RULES: &[&str] = &[
    "automatic-process",
    "automatic-code",
    "automatic-general",
    "automatic-service",
];
const DEFAULT_PROFILE_SKILLS: &[&str] = &[
    "automatic-code-review",
    "automatic-debugging",
    "automatic-documentation",
    "automatic-qa-review",
    "automatic-refactoring",
    "automatic-security-review",
    "automatic-subagent-workflow",
    "automatic-testing",
];

/// Create the default profile once, on first install or the first launch
/// after an update. After that it belongs to the user: later launches never
/// change it, and a deleted profile stays deleted.
///
/// Nothing attaches the profile, so no project changes. It is not recorded as
/// recently added, because existing users did not add it themselves.
///
/// The record of this is a marker file, not a settings field. `mcp-serve`
/// processes run this while other processes write `settings.json`, and a torn
/// read of that file returns defaults, which would then be written back.
pub fn seed_default_profile() -> Result<(), String> {
    let marker = default_profile_marker_path()?;
    if marker.exists() {
        return Ok(());
    }
    create_default_profile_file()?;
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&marker)
    {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(format!("Could not write {}: {}", marker.display(), e)),
    }
}

fn default_profile_marker_path() -> Result<PathBuf, String> {
    Ok(get_automatic_dir()?.join(DEFAULT_PROFILE_MARKER))
}

/// Write the default profile unless a file with its name exists. The GUI and
/// `mcp-serve` can run startup together, and either may find a user's profile
/// of the same name, so this must never overwrite.
///
/// The bytes go to a temporary file that then moves into place. The move
/// fails if the target exists, and a crash cannot leave a partial profile.
fn create_default_profile_file() -> Result<(), String> {
    let profile = ProjectProfile {
        name: DEFAULT_PROFILE_NAME.to_string(),
        description: DEFAULT_PROFILE_DESCRIPTION.to_string(),
        skills: DEFAULT_PROFILE_SKILLS.iter().map(|s| s.to_string()).collect(),
        rules: DEFAULT_PROFILE_RULES.iter().map(|s| s.to_string()).collect(),
        ..ProjectProfile::default()
    };
    let pretty = serde_json::to_string_pretty(&profile).map_err(|e| e.to_string())?;

    fs::create_dir_all(get_profiles_dir()?)
        .map_err(|e| format!("Could not create the profiles folder: {}", e))?;
    let path = profile_path(DEFAULT_PROFILE_NAME)?;
    let mut temp = tempfile::NamedTempFile::new_in(get_profiles_dir()?)
        .map_err(|e| format!("Could not create a temporary profile: {}", e))?;
    temp.write_all(pretty.as_bytes())
        .map_err(|e| format!("Could not write the temporary profile: {}", e))?;
    temp.as_file()
        .sync_all()
        .map_err(|e| format!("Could not flush the temporary profile: {}", e))?;

    match temp.persist_noclobber(&path) {
        Ok(_) => Ok(()),
        Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(format!("Could not create {}: {}", path.display(), e.error)),
    }
}

// ── Storage ──────────────────────────────────────────────────────────────────

pub fn get_profiles_dir() -> Result<PathBuf, String> {
    Ok(super::paths::get_library_dir()?.join("profiles"))
}

pub(super) fn profile_path(name: &str) -> Result<PathBuf, String> {
    Ok(get_profiles_dir()?.join(format!("{}.json", name)))
}

pub fn list_project_profiles() -> Result<Vec<String>, String> {
    let dir = get_profiles_dir()?;
    if !dir.exists() {
        return Ok(Vec::new());
    }

    let mut names = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().is_some_and(|ext| ext == "json") {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                if is_valid_name(stem) {
                    names.push(stem.to_string());
                }
            }
        }
    }
    names.sort();
    Ok(names)
}

/// Read a profile as JSON text. The `name` field always reflects the file
/// stem, which is the name projects reference.
pub fn read_project_profile(name: &str) -> Result<String, String> {
    let profile = read_project_profile_parsed(name)?;
    serde_json::to_string(&profile).map_err(|e| e.to_string())
}

/// Read and parse a profile. Fails when the file does not exist.
pub fn read_project_profile_parsed(name: &str) -> Result<ProjectProfile, String> {
    if !is_valid_name(name) {
        return Err("Invalid profile name".into());
    }
    let path = profile_path(name)?;
    if !path.exists() {
        return Err(format!("Profile '{}' not found", name));
    }
    let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut profile: ProjectProfile =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid profile data: {}", e))?;
    profile.name = name.to_string();
    if profile._author.is_none() {
        profile._author = super::remote_sources::get_provenance_author("profile", name);
    }
    Ok(profile)
}

#[derive(Clone, Copy)]
pub(super) enum PluginHost {
    Codex,
    Claude,
    Droid,
    Pi,
    OpenCode,
    Gemini,
}

impl PluginHost {
    pub(super) fn validate(self, id: &str) -> Result<(), String> {
        let valid = match self {
            Self::Codex | Self::Claude => valid_plugin_id(id),
            Self::Droid => super::valid_droid_plugin(id),
            Self::Pi => super::PI_BUILTINS.contains(&id),
            Self::OpenCode => super::OPENCODE_BUILTINS.contains(&id),
            Self::Gemini => super::valid_extension_name(id),
        };
        if valid {
            return Ok(());
        }
        let name = match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude Code",
            Self::Droid => "Droid",
            Self::Pi => "Pi / ThinkRail",
            Self::OpenCode => "OpenCode 2",
            Self::Gemini => "Gemini CLI",
        };
        Err(format!("Invalid {name} plugin ID: {id}"))
    }
}

pub(super) fn valid_plugin_id(id: &str) -> bool {
    let valid = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    };
    id.split_once('@')
        .is_some_and(|(name, market)| valid(name) && valid(market))
}

// The contribution record triggers sweeps. Only confirmed local library files
// can authorize switches, never values supplied by the repository.
pub(super) fn profile_plugin_choices(
    project: &Project,
    host: PluginHost,
) -> Result<BTreeMap<String, bool>, String> {
    let mut choices = BTreeMap::<String, bool>::new();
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
                    .is_some_and(|c| match host {
                        PluginHost::Codex => !c.codex_plugins.is_empty(),
                        PluginHost::Claude => !c.claude_plugins.is_empty(),
                        PluginHost::Droid => !c.droid_plugins.is_empty(),
                        PluginHost::Pi => !c.pi_plugins.is_empty(),
                        PluginHost::OpenCode => !c.opencode_plugins.is_empty(),
                        PluginHost::Gemini => !c.gemini_plugins.is_empty(),
                    })
                {
                    return Err(err);
                }
                continue;
            }
        };
        let plugins = match host {
            PluginHost::Codex => profile.codex_plugins,
            PluginHost::Claude => profile.claude_plugins,
            PluginHost::Droid => profile.droid_plugins,
            PluginHost::Pi => profile.pi_plugins,
            PluginHost::OpenCode => profile.opencode_plugins,
            PluginHost::Gemini => profile.gemini_plugins,
        };
        for (id, enabled) in plugins {
            host.validate(&id)?;
            *choices.entry(id).or_default() |= enabled;
        }
    }
    Ok(choices)
}

pub fn save_project_profile(name: &str, data: &str) -> Result<(), String> {
    if !is_valid_name(name) {
        return Err("Invalid profile name".into());
    }

    let mut profile: ProjectProfile =
        serde_json::from_str(data).map_err(|e| format!("Invalid profile data: {}", e))?;
    for id in profile.codex_plugins.keys() {
        PluginHost::Codex.validate(id)?;
    }
    for id in profile.claude_plugins.keys() {
        PluginHost::Claude.validate(id)?;
    }
    for id in profile.droid_plugins.keys() {
        PluginHost::Droid.validate(id)?;
    }
    for id in profile.pi_plugins.keys() {
        PluginHost::Pi.validate(id)?;
    }
    for id in profile.opencode_plugins.keys() {
        PluginHost::OpenCode.validate(id)?;
    }
    for id in profile.gemini_plugins.keys() {
        PluginHost::Gemini.validate(id)?;
    }
    profile.name = name.to_string();
    let pretty = serde_json::to_string_pretty(&profile).map_err(|e| e.to_string())?;

    let dir = get_profiles_dir()?;
    if !dir.exists() {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    }

    let path = dir.join(format!("{}.json", name));
    let is_new = !path.exists();
    fs::write(&path, pretty).map_err(|e| e.to_string())?;

    if is_new {
        record_recently_added("profiles", name);
    }

    Ok(())
}

pub fn delete_project_profile(name: &str) -> Result<(), String> {
    if !is_valid_name(name) {
        return Err("Invalid profile name".into());
    }
    let path = profile_path(name)?;
    if path.exists() {
        fs::remove_file(&path).map_err(|e| e.to_string())?;
    }
    remove_recently_added("profiles", name);
    Ok(())
}

pub fn rename_project_profile(old_name: &str, new_name: &str) -> Result<(), String> {
    if !is_valid_name(old_name) {
        return Err("Invalid current profile name".into());
    }
    if !is_valid_name(new_name) {
        return Err("Invalid new profile name".into());
    }
    if old_name == new_name {
        return Ok(());
    }

    let old_path = profile_path(old_name)?;
    let new_path = profile_path(new_name)?;
    if !old_path.exists() {
        return Err(format!("Profile '{}' not found", old_name));
    }
    if new_path.exists() {
        return Err(format!("A profile named '{}' already exists", new_name));
    }

    let raw = fs::read_to_string(&old_path).map_err(|e| e.to_string())?;
    let mut profile: ProjectProfile =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid profile data: {}", e))?;
    profile.name = new_name.to_string();
    let pretty = serde_json::to_string_pretty(&profile).map_err(|e| e.to_string())?;
    fs::write(&new_path, pretty).map_err(|e| e.to_string())?;
    fs::remove_file(&old_path).map_err(|e| e.to_string())?;

    Ok(())
}

// ── Resource kinds ───────────────────────────────────────────────────────────

/// The kinds of library reference a profile can carry. Each maps to one list
/// on `ProjectProfile`, one on `ProfileContribution`, and one on `Project`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileResourceKind {
    Skill,
    McpServer,
    Provider,
    Agent,
    UserAgent,
    UserCommand,
    Hook,
    Rule,
    Context,
}

impl ProfileResourceKind {
    pub const ALL: [ProfileResourceKind; 9] = [
        ProfileResourceKind::Skill,
        ProfileResourceKind::McpServer,
        ProfileResourceKind::Provider,
        ProfileResourceKind::Agent,
        ProfileResourceKind::UserAgent,
        ProfileResourceKind::UserCommand,
        ProfileResourceKind::Hook,
        ProfileResourceKind::Rule,
        ProfileResourceKind::Context,
    ];

    pub(crate) fn profile_list<'a>(&self, profile: &'a ProjectProfile) -> &'a Vec<String> {
        match self {
            Self::Skill => &profile.skills,
            Self::McpServer => &profile.mcp_servers,
            Self::Provider => &profile.providers,
            Self::Agent => &profile.agents,
            Self::UserAgent => &profile.user_agents,
            Self::UserCommand => &profile.user_commands,
            Self::Hook => &profile.hooks,
            Self::Rule => &profile.rules,
            Self::Context => &profile.contexts,
        }
    }

    fn profile_list_mut<'a>(&self, profile: &'a mut ProjectProfile) -> &'a mut Vec<String> {
        match self {
            Self::Skill => &mut profile.skills,
            Self::McpServer => &mut profile.mcp_servers,
            Self::Provider => &mut profile.providers,
            Self::Agent => &mut profile.agents,
            Self::UserAgent => &mut profile.user_agents,
            Self::UserCommand => &mut profile.user_commands,
            Self::Hook => &mut profile.hooks,
            Self::Rule => &mut profile.rules,
            Self::Context => &mut profile.contexts,
        }
    }

    pub(crate) fn contribution<'a>(&self, c: &'a ProfileContribution) -> &'a Vec<String> {
        match self {
            Self::Skill => &c.skills,
            Self::McpServer => &c.mcp_servers,
            Self::Provider => &c.providers,
            Self::Agent => &c.agents,
            Self::UserAgent => &c.user_agents,
            Self::UserCommand => &c.user_commands,
            Self::Hook => &c.hooks,
            Self::Rule => &c.rules,
            Self::Context => &c.contexts,
        }
    }

    pub(crate) fn contribution_mut<'a>(&self, c: &'a mut ProfileContribution) -> &'a mut Vec<String> {
        match self {
            Self::Skill => &mut c.skills,
            Self::McpServer => &mut c.mcp_servers,
            Self::Provider => &mut c.providers,
            Self::Agent => &mut c.agents,
            Self::UserAgent => &mut c.user_agents,
            Self::UserCommand => &mut c.user_commands,
            Self::Hook => &mut c.hooks,
            Self::Rule => &mut c.rules,
            Self::Context => &mut c.contexts,
        }
    }

    /// The project list this kind lives in. Rules live under
    /// `file_rules["_project"]`, created on demand.
    pub(crate) fn project_list_mut<'a>(&self, project: &'a mut Project) -> &'a mut Vec<String> {
        match self {
            Self::Skill => &mut project.skills,
            Self::McpServer => &mut project.mcp_servers,
            Self::Provider => &mut project.providers,
            Self::Agent => &mut project.agents,
            Self::UserAgent => &mut project.user_agents,
            Self::UserCommand => &mut project.user_commands,
            Self::Hook => &mut project.hooks,
            Self::Context => &mut project.contexts,
            Self::Rule => project
                .file_rules
                .entry(PROJECT_RULES_KEY.to_string())
                .or_default(),
        }
    }

    /// Name equality for this kind. MCP server names are matched without
    /// case, mirroring `enrich_project` (the registry is keyed by filename on
    /// a case-insensitive filesystem).
    pub(crate) fn same(&self, a: &str, b: &str) -> bool {
        match self {
            Self::McpServer => a.eq_ignore_ascii_case(b),
            _ => a == b,
        }
    }

    pub(crate) fn contains(&self, list: &[String], item: &str) -> bool {
        list.iter().any(|x| self.same(x, item))
    }
}

// ── Reconcile ────────────────────────────────────────────────────────────────

/// Put `profile`'s record and items from `stored` back on `incoming`, for a
/// save that cannot reconcile. A pending profile is not rebuilt, so a stale
/// copy would otherwise drop these. Everything here was already on `stored`,
/// so this grants nothing.
pub(crate) fn restore_profile_items(incoming: &mut Project, stored: &Project, profile: &str) {
    let Some(contribution) = stored.profile_contributions.get(profile) else {
        return;
    };
    for kind in ProfileResourceKind::ALL {
        let list = kind.project_list_mut(incoming);
        for item in kind.contribution(contribution) {
            if !kind.contains(list, item) {
                list.push(item.clone());
            }
        }
    }
    let rules_empty = incoming.file_rules.get(PROJECT_RULES_KEY).is_some_and(Vec::is_empty);
    if rules_empty {
        incoming.file_rules.remove(PROJECT_RULES_KEY);
    }
    incoming.profile_contributions.insert(profile.to_string(), contribution.clone());
}

/// What `reconcile_project_profiles` did.
#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct ProfileReconcileReport {
    /// `true` when any project list or contribution record changed.
    pub changed: bool,
    /// Names in `project.profiles` whose file could not be read. Their
    /// recorded contributions are left untouched.
    pub missing_profiles: Vec<String>,
    /// Names in `project.profiles` this checkout has not confirmed. They are
    /// treated like missing profiles. See `core::profile_confirmation`.
    pub pending_profiles: Vec<String>,
}

/// Bring a project's lists in step with its attached profiles.
///
/// - Profiles whose record is still present but which are no longer in
///   `project.profiles` are detached: the items they added are removed.
/// - For each attached profile, items it no longer lists are removed and
///   every item it lists is recorded as its contribution: added to the
///   project when missing, adopted in place when the project already had it.
/// - An item another attached profile already records stays with that
///   profile. An item another attached profile still lists is never removed;
///   its record is handed to that profile instead.
/// - Integrations follow, by the same rules. An item stays while a profile or
///   an integration provides it. They run here so that no caller can bring
///   one in step without the other.
///
/// Only touches the in-memory project. Callers persist and sync.
pub fn reconcile_project_profiles(project: &mut Project) -> ProfileReconcileReport {
    let mut report = ProfileReconcileReport::default();

    // Defensive: a duplicated name would make a profile contribute twice.
    // Dropping a pending name's duplicate stays in memory: a sweep must not
    // rewrite a committed config for a profile this checkout has not taken.
    let unconfirmed = unconfirmed_profiles(project);
    let mut seen = std::collections::HashSet::new();
    let mut confirmed_duplicate = false;
    project.profiles.retain(|name| {
        let first = seen.insert(name.clone());
        confirmed_duplicate |= !first && !unconfirmed.contains(name);
        first
    });
    report.changed |= confirmed_duplicate;

    let mut loaded: Vec<ProjectProfile> = Vec::new();
    for name in &project.profiles {
        match read_project_profile_parsed(name) {
            Ok(_) if unconfirmed.contains(name) => report.pending_profiles.push(name.clone()),
            Ok(profile) => loaded.push(profile),
            Err(_) => report.missing_profiles.push(name.clone()),
        }
    }

    // Detached profiles: recorded, but no longer attached.
    let detached: Vec<String> = project
        .profile_contributions
        .keys()
        .filter(|name| !project.profiles.contains(name))
        .cloned()
        .collect();
    for name in detached {
        let Some(contribution) = project.profile_contributions.remove(&name) else {
            continue;
        };
        for kind in ProfileResourceKind::ALL {
            for item in kind.contribution(&contribution) {
                release_item(project, &loaded, kind, item, &name);
            }
        }
        report.changed = true;
    }

    // Attached profiles, in attach order.
    for profile in &loaded {
        let prev = project
            .profile_contributions
            .get(&profile.name)
            .cloned()
            .unwrap_or_default();
        let mut next = ProfileContribution {
            codex_plugins: profile.codex_plugins.clone(),
            claude_plugins: profile.claude_plugins.clone(),
            droid_plugins: profile.droid_plugins.clone(),
            pi_plugins: profile.pi_plugins.clone(),
            opencode_plugins: profile.opencode_plugins.clone(),
            gemini_plugins: profile.gemini_plugins.clone(),
            ..Default::default()
        };

        for kind in ProfileResourceKind::ALL {
            let wanted = kind.profile_list(profile);

            for item in kind.contribution(&prev) {
                if !kind.contains(wanted, item) {
                    release_item(project, &loaded, kind, item, &profile.name);
                    report.changed = true;
                }
            }

            for item in wanted {
                let list = kind.project_list_mut(project);
                let Some(existing) = list.iter().find(|x| kind.same(x, item)).cloned() else {
                    list.push(item.clone());
                    kind.contribution_mut(&mut next).push(item.clone());
                    report.changed = true;
                    continue;
                };
                // The project already has it. Adopt it unless another profile
                // (attached earlier, or missing on disk) already records it.
                // Recording the project's own spelling keeps the record equal
                // to the list entry, which the editor matches by exact name.
                let owned_elsewhere = project.profile_contributions.iter().any(|(name, c)| {
                    name != &profile.name && kind.contains(kind.contribution(c), item)
                });
                if !owned_elsewhere {
                    kind.contribution_mut(&mut next).push(existing);
                }
            }
        }

        if next != prev {
            report.changed = true;
        }
        if next.is_empty() {
            project.profile_contributions.remove(&profile.name);
        } else {
            project
                .profile_contributions
                .insert(profile.name.clone(), next);
        }
    }

    // Keep `file_rules` tidy: the Rules tab drops an empty `_project` key too.
    if project
        .file_rules
        .get(PROJECT_RULES_KEY)
        .is_some_and(|rules| rules.is_empty())
    {
        project.file_rules.remove(PROJECT_RULES_KEY);
    }

    report.changed |= super::integrations::reconcile_project_integrations(project, &loaded);
    report
}

/// Take `name` out of `project.profiles`, ready for the reconcile that removes
/// its entries. Returns `false` when the project neither attaches nor records
/// the profile.
///
/// The record is local to each checkout, so a fresh clone has none until its
/// first reconcile. Reconciling first records what the profile provides, or
/// the detach would leave those entries behind.
pub fn release_profile(project: &mut Project, name: &str) -> bool {
    let attached = project.profiles.iter().any(|p| p == name);
    if !attached && !project.profile_contributions.contains_key(name) {
        return false;
    }
    if attached {
        reconcile_project_profiles(project);
    }
    project.profiles.retain(|p| p != name);
    true
}

/// Drop `item` from the project because `from` no longer provides it. When
/// another attached profile still lists the item it stays, and the record
/// moves to that profile. A context a group records also stays: the group
/// reconcile decides about it. Keeping a slug grants nothing. So does an item
/// an attached integration records, which the integration reconcile decides
/// about.
fn release_item(
    project: &mut Project,
    loaded: &[ProjectProfile],
    kind: ProfileResourceKind,
    item: &str,
    from: &str,
) {
    let other = loaded
        .iter()
        .find(|p| p.name != from && kind.contains(kind.profile_list(p), item));

    if let Some(other) = other {
        let entry = project
            .profile_contributions
            .entry(other.name.clone())
            .or_default();
        if !kind.contains(kind.contribution(entry), item) {
            kind.contribution_mut(entry).push(item.to_string());
        }
        return;
    }
    if kind == ProfileResourceKind::Context && group_records_context(project, item) {
        return;
    }
    if super::integrations::is_recorded(project, kind, item) {
        return;
    }

    let list = kind.project_list_mut(project);
    list.retain(|x| !kind.same(x, item));
}

fn group_records_context(project: &Project, slug: &str) -> bool {
    project
        .group_context_contributions
        .values()
        .any(|slugs| slugs.iter().any(|s| s == slug))
}

/// Context slugs the profiles in `project.profiles` provide on this checkout,
/// as recorded. Used by the group reconcile, which must not remove them.
pub(crate) fn profile_recorded_contexts(project: &Project) -> Vec<String> {
    project
        .profile_contributions
        .iter()
        .filter(|(name, _)| project.profiles.contains(name))
        .flat_map(|(_, contribution)| contribution.contexts.iter().cloned())
        .collect()
}

/// Profiles this checkout applies, read from the library, in attach order.
/// A name that is pending (see `core::profile_confirmation`) or whose file
/// cannot be read is left out, so it grants nothing.
pub(crate) fn applied_profiles(project: &Project) -> Vec<ProjectProfile> {
    applied_profiles_in(project, &LazyJoinedGroups::new(project))
}

/// [`applied_profiles`] with the joined groups read through `joined`.
pub(crate) fn applied_profiles_in(project: &Project, joined: &LazyJoinedGroups) -> Vec<ProjectProfile> {
    let unconfirmed = unconfirmed_profiles_in(project, joined);
    project
        .profiles
        .iter()
        .filter(|name| !unconfirmed.contains(name))
        .filter_map(|name| read_project_profile_parsed(name).ok())
        .collect()
}

/// The first applied profile that lists context `slug`. The profile's
/// library file decides, not the record: a repository can commit a record.
pub fn profile_providing_context(project: &Project, slug: &str) -> Option<String> {
    applied_profiles(project)
        .into_iter()
        .find(|profile| profile.contexts.iter().any(|c| c == slug))
        .map(|profile| profile.name)
}

// ── Library maintenance ──────────────────────────────────────────────────────
//
// Profiles reference library assets by name, so they need the same hygiene
// projects get when an asset is deleted or renamed.

/// Remove `name` from every profile's list for `kind`. Returns the profiles
/// that changed.
pub(crate) fn prune_asset_from_profiles(kind: ProfileResourceKind, name: &str) -> Vec<String> {
    rewrite_profiles(|profile| {
        let list = kind.profile_list_mut(profile);
        let before = list.len();
        list.retain(|x| !kind.same(x, name));
        list.len() != before
    })
}

/// Rename `old` to `new` in every profile's list for `kind`. When `new` is
/// already present the `old` entry is dropped instead. Returns the profiles
/// that changed.
pub(crate) fn rename_asset_in_profiles(
    kind: ProfileResourceKind,
    old: &str,
    new: &str,
) -> Vec<String> {
    rewrite_profiles(|profile| rename_in_list(kind, kind.profile_list_mut(profile), old, new))
}

fn rewrite_profiles(mut edit: impl FnMut(&mut ProjectProfile) -> bool) -> Vec<String> {
    let _writes = super::hold_library_writes();
    let names = match list_project_profiles() {
        Ok(names) => names,
        Err(e) => {
            eprintln!("Failed to list profiles for library maintenance: {}", e);
            return Vec::new();
        }
    };

    let mut changed = Vec::new();
    for name in names {
        let mut profile = match read_project_profile_parsed(&name) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("Failed to read profile '{}': {}", name, e);
                continue;
            }
        };
        if !edit(&mut profile) {
            continue;
        }
        match serde_json::to_string_pretty(&profile) {
            Ok(data) => match save_project_profile(&name, &data) {
                Ok(()) => changed.push(name),
                Err(e) => eprintln!("Failed to save profile '{}': {}", name, e),
            },
            Err(e) => eprintln!("Failed to serialise profile '{}': {}", name, e),
        }
    }
    changed
}

fn rename_in_list(kind: ProfileResourceKind, list: &mut Vec<String>, old: &str, new: &str) -> bool {
    if !kind.contains(list, old) {
        return false;
    }
    if kind.contains(list, new) {
        list.retain(|x| !kind.same(x, old));
    } else {
        for entry in list.iter_mut() {
            if kind.same(entry, old) {
                *entry = new.to_string();
            }
        }
    }
    true
}

/// Forget `name` in every contribution record on `project`, those of profiles
/// and of integrations. Used alongside
/// the `prune_*_from_projects` helpers so a deleted asset leaves no stale
/// provenance behind. Returns `true` when anything changed.
pub(crate) fn strip_contribution(
    project: &mut Project,
    kind: ProfileResourceKind,
    name: &str,
) -> bool {
    let mut changed = false;
    for records in [&mut project.profile_contributions, &mut project.integration_contributions] {
        records.retain(|_, contribution| {
            let list = kind.contribution_mut(contribution);
            let before = list.len();
            list.retain(|x| !kind.same(x, name));
            if list.len() != before {
                changed = true;
            }
            !contribution.is_empty()
        });
    }
    changed
}

/// Rename `old` to `new` in every contribution record on `project`, those of
/// profiles and of integrations.
pub(crate) fn rename_contribution(
    project: &mut Project,
    kind: ProfileResourceKind,
    old: &str,
    new: &str,
) -> bool {
    let mut changed = false;
    let records = project
        .profile_contributions
        .values_mut()
        .chain(project.integration_contributions.values_mut());
    for contribution in records {
        if rename_in_list(kind, kind.contribution_mut(contribution), old, new) {
            changed = true;
        }
    }
    changed
}

/// Rename a profile inside a project's `profiles` list, its contribution
/// map, and the record of which group provides it.
pub(crate) fn rename_profile_in_project(project: &mut Project, old: &str, new: &str) -> bool {
    let mut changed = rename_group_profile_contribution(project, old, new);
    for entry in project.profiles.iter_mut() {
        if entry == old {
            *entry = new.to_string();
            changed = true;
        }
    }
    if let Some(contribution) = project.profile_contributions.remove(old) {
        project
            .profile_contributions
            .insert(new.to_string(), contribution);
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::with_test_home;

    fn empty_project() -> Project {
        Project {
            name: "test-project".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            ..Default::default()
        }
    }

    fn write_profile(profile: &ProjectProfile) {
        let data = serde_json::to_string(profile).expect("serialise profile");
        save_project_profile(&profile.name, &data).expect("save profile");
    }

    fn profile(name: &str) -> ProjectProfile {
        ProjectProfile {
            name: name.into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_profile_without_contexts_reads_as_empty_and_keeps_unknown_fields() {
        let temp = tempfile::tempdir().expect("home");
        with_test_home(temp.path().to_path_buf(), || {
            let raw = r#"{"name":"old","skills":["a"],"later":{"x":1}}"#;
            save_project_profile("old", raw).expect("save");
            let profile = read_project_profile_parsed("old").expect("read");
            assert!(profile.contexts.is_empty());
            assert_eq!(profile.extra["later"], serde_json::json!({"x": 1}));

            let written = serde_json::to_string(&profile).expect("serialise");
            assert!(!written.contains("\"contexts\""), "empty list is omitted: {written}");
            save_project_profile("old", &written).expect("save again");
            let again = read_project_profile_parsed("old").expect("read");
            assert_eq!(again.extra["later"], serde_json::json!({"x": 1}));
        });
    }

    fn rules(project: &Project) -> Vec<String> {
        project
            .file_rules
            .get(PROJECT_RULES_KEY)
            .cloned()
            .unwrap_or_default()
    }

    #[test]
    fn seeding_creates_the_default_profile_and_records_it() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            seed_default_profile().expect("seed");

            let seeded = read_project_profile_parsed(DEFAULT_PROFILE_NAME).expect("read");
            assert_eq!(seeded.rules, DEFAULT_PROFILE_RULES);
            assert_eq!(seeded.skills, DEFAULT_PROFILE_SKILLS);
            // The sub-agent workflow ships as a skill, not as a rule.
            assert!(seeded.skills.iter().any(|s| s == "automatic-subagent-workflow"));
            assert!(!seeded.rules.iter().any(|r| r == "automatic-workflow"));
            assert!(seeded.mcp_servers.is_empty());
            assert!(default_profile_marker_path().expect("marker").exists());
            // Only the profile: the temporary file must be gone.
            let files = fs::read_dir(get_profiles_dir().expect("dir")).expect("read dir");
            assert_eq!(files.count(), 1);
        });
    }

    #[test]
    fn erasing_app_data_restores_the_default_profile() {
        // Erasing clears the gateway token, an account gateway tests fault.
        let _store = crate::core::custom_gateway::test_support::gateway_store_lock();
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            seed_default_profile().expect("seed");
            delete_project_profile(DEFAULT_PROFILE_NAME).expect("delete");

            erase_app_data().expect("erase");

            assert!(read_project_profile_parsed(DEFAULT_PROFILE_NAME).is_ok());
        });
    }

    #[test]
    fn default_profile_names_are_all_bundled() {
        let skills = auto_install_skill_names();
        for skill in DEFAULT_PROFILE_SKILLS {
            assert!(skills.iter().any(|n| n == skill), "missing skill {skill}");
        }

        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            install_default_rules().expect("install rules");
            for rule in DEFAULT_PROFILE_RULES {
                assert!(read_rule(rule).is_ok(), "missing rule {rule}");
            }
        });
    }

    #[test]
    fn seeding_again_keeps_the_users_edits() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            seed_default_profile().expect("seed");
            let mut edited = read_project_profile_parsed(DEFAULT_PROFILE_NAME).expect("read");
            edited.rules = vec!["automatic-code".into()];
            write_profile(&edited);

            seed_default_profile().expect("seed again");

            let read = read_project_profile_parsed(DEFAULT_PROFILE_NAME).expect("read");
            assert_eq!(read.rules, vec!["automatic-code"]);
        });
    }

    #[test]
    fn seeding_never_overwrites_a_profile_with_the_same_name() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            let mut own = profile(DEFAULT_PROFILE_NAME);
            own.description = "Mine".into();
            write_profile(&own);

            seed_default_profile().expect("seed");

            let read = read_project_profile_parsed(DEFAULT_PROFILE_NAME).expect("read");
            assert_eq!(read.description, "Mine");
            assert!(read.rules.is_empty());
            assert!(default_profile_marker_path().expect("marker").exists());
        });
    }

    #[test]
    fn an_update_seeds_the_profile_and_keeps_existing_settings() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            let automatic_dir = get_automatic_dir().expect("dir");
            fs::create_dir_all(&automatic_dir).expect("create dir");
            fs::write(
                automatic_dir.join("settings.json"),
                r#"{"sync_mode":"copy","wizard_completed":true}"#,
            )
            .expect("write settings");

            seed_default_profile().expect("seed");

            assert!(read_project_profile_parsed(DEFAULT_PROFILE_NAME).is_ok());
            let settings = read_settings().expect("settings");
            assert_eq!(settings.sync_mode, "copy");
            assert!(settings.wizard_completed);
        });
    }

    #[test]
    fn a_settings_reset_does_not_bring_back_a_deleted_profile() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            seed_default_profile().expect("seed");
            delete_project_profile(DEFAULT_PROFILE_NAME).expect("delete");

            reset_settings().expect("reset");
            seed_default_profile().expect("seed again");

            assert!(list_project_profiles().expect("list").is_empty());
        });
    }

    #[test]
    fn a_deleted_default_profile_stays_deleted() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            seed_default_profile().expect("seed");
            delete_project_profile(DEFAULT_PROFILE_NAME).expect("delete");

            seed_default_profile().expect("seed again");

            assert!(list_project_profiles().expect("list").is_empty());
        });
    }

    #[test]
    fn crud_round_trip_rename_and_delete() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            assert!(list_project_profiles().expect("list").is_empty());

            let mut p = profile("baseline");
            p.description = "Shared baseline".into();
            p.skills = vec!["react".into()];
            p.rules = vec!["automatic-process".into()];
            write_profile(&p);

            assert_eq!(list_project_profiles().expect("list"), vec!["baseline"]);
            let read = read_project_profile_parsed("baseline").expect("read");
            assert_eq!(read.description, "Shared baseline");
            assert_eq!(read.skills, vec!["react"]);
            assert_eq!(read.rules, vec!["automatic-process"]);

            // The stored `name` field never overrides the file stem.
            let mut mismatched = profile("wrong-name");
            mismatched.skills = vec!["x".into()];
            let data = serde_json::to_string(&mismatched).unwrap();
            save_project_profile("stem-wins", &data).expect("save");
            assert_eq!(read_project_profile_parsed("stem-wins").unwrap().name, "stem-wins");

            rename_project_profile("baseline", "base").expect("rename");
            assert!(read_project_profile_parsed("baseline").is_err());
            assert_eq!(read_project_profile_parsed("base").unwrap().name, "base");
            assert!(rename_project_profile("base", "stem-wins").is_err());

            delete_project_profile("base").expect("delete");
            assert_eq!(list_project_profiles().expect("list"), vec!["stem-wins"]);
            assert!(save_project_profile("bad name!", "{}").is_err());
        });
    }

    #[test]
    fn read_hydrates_author_from_remote_provenance() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            write_profile(&profile("remote"));
            super::super::remote_sources::record_provenance("profile", "remote", "octocat/profiles")
                .expect("record provenance");
            let read = read_project_profile_parsed("remote").expect("read");
            let author = read._author.expect("author");
            assert_eq!(author["repo"].as_str(), Some("octocat/profiles"));
        });
    }

    #[test]
    fn reconcile_adds_missing_items_and_records_them() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            let mut p = profile("baseline");
            p.skills = vec!["react".into()];
            p.mcp_servers = vec!["github".into()];
            p.providers = vec!["anthropic".into()];
            p.agents = vec!["claude".into()];
            p.user_agents = vec!["reviewer".into()];
            p.user_commands = vec!["deploy".into()];
            p.hooks = vec!["lint".into()];
            p.rules = vec!["automatic-process".into()];
            write_profile(&p);

            let mut project = empty_project();
            project.profiles = vec!["baseline".into()];
            project.local_confirmed_profiles = project.profiles.clone();
            let report = reconcile_project_profiles(&mut project);

            assert!(report.changed);
            assert!(report.missing_profiles.is_empty());
            assert_eq!(project.skills, vec!["react"]);
            assert_eq!(project.mcp_servers, vec!["github"]);
            assert_eq!(project.providers, vec!["anthropic"]);
            assert_eq!(project.agents, vec!["claude"]);
            assert_eq!(project.user_agents, vec!["reviewer"]);
            assert_eq!(project.user_commands, vec!["deploy"]);
            assert_eq!(project.hooks, vec!["lint"]);
            assert_eq!(rules(&project), vec!["automatic-process"]);

            let record = &project.profile_contributions["baseline"];
            assert_eq!(record.skills, vec!["react"]);
            assert_eq!(record.mcp_servers, vec!["github"]);
            assert_eq!(record.rules, vec!["automatic-process"]);
            assert_eq!(record.hooks, vec!["lint"]);
        });
    }

    #[test]
    fn reconcile_adopts_items_the_project_already_had() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            let mut p = profile("baseline");
            p.skills = vec!["react".into(), "vitest".into()];
            write_profile(&p);

            let mut project = empty_project();
            project.skills = vec!["own-skill".into(), "react".into()];
            project.profiles = vec!["baseline".into()];
            project.local_confirmed_profiles = project.profiles.clone();
            let report = reconcile_project_profiles(&mut project);

            assert!(report.changed);
            assert_eq!(project.skills, vec!["own-skill", "react", "vitest"]);
            assert_eq!(
                project.profile_contributions["baseline"].skills,
                vec!["react", "vitest"]
            );

            // Adoption settles in one pass.
            let second = reconcile_project_profiles(&mut project);
            assert!(!second.changed);
        });
    }

    #[test]
    fn reconcile_removes_items_the_profile_dropped() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            let mut p = profile("baseline");
            p.skills = vec!["react".into(), "vitest".into()];
            p.hooks = vec!["lint".into()];
            write_profile(&p);

            let mut project = empty_project();
            project.profiles = vec!["baseline".into()];
            project.local_confirmed_profiles = project.profiles.clone();
            reconcile_project_profiles(&mut project);
            assert_eq!(project.skills, vec!["react", "vitest"]);

            p.skills = vec!["react".into()];
            p.hooks.clear();
            write_profile(&p);
            let report = reconcile_project_profiles(&mut project);

            assert!(report.changed);
            assert_eq!(project.skills, vec!["react"]);
            assert!(project.hooks.is_empty());
            let record = &project.profile_contributions["baseline"];
            assert_eq!(record.skills, vec!["react"]);
            assert!(record.hooks.is_empty());
        });
    }

    #[test]
    fn detach_removes_everything_the_profile_provides() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            let mut p = profile("baseline");
            p.skills = vec!["react".into(), "vitest".into()];
            p.rules = vec!["automatic-process".into()];
            write_profile(&p);

            // `react` predates the profile; `own-skill` is not in the profile.
            let mut project = empty_project();
            project.skills = vec!["react".into(), "own-skill".into()];
            project.profiles = vec!["baseline".into()];
            project.local_confirmed_profiles = project.profiles.clone();
            reconcile_project_profiles(&mut project);
            assert_eq!(project.skills, vec!["react", "own-skill", "vitest"]);
            assert_eq!(rules(&project), vec!["automatic-process"]);

            project.profiles.clear();
            let report = reconcile_project_profiles(&mut project);

            assert!(report.changed);
            assert_eq!(project.skills, vec!["own-skill"]);
            assert!(rules(&project).is_empty());
            assert!(!project.file_rules.contains_key(PROJECT_RULES_KEY));
            assert!(project.profile_contributions.is_empty());
        });
    }

    #[test]
    fn detach_on_a_fresh_clone_removes_what_the_profile_provides() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            let mut p = profile("baseline");
            p.skills = vec!["react".into()];
            write_profile(&p);

            // Committed lists, and no record on this checkout. `vitest` came
            // from a teammate's version of the profile.
            let mut project = empty_project();
            project.skills = vec!["react".into(), "vitest".into()];
            project.profiles = vec!["baseline".into()];
            project.local_confirmed_profiles = vec!["baseline".into()];

            assert!(release_profile(&mut project, "baseline"));
            reconcile_project_profiles(&mut project);

            assert_eq!(project.skills, vec!["vitest"]);
            assert!(project.profiles.is_empty());
            assert!(project.profile_contributions.is_empty());
        });
    }

    #[test]
    fn release_reports_a_profile_the_project_does_not_use() {
        let mut project = empty_project();
        assert!(!release_profile(&mut project, "baseline"));

        // A record with no attachment still has entries to remove.
        project
            .profile_contributions
            .insert("baseline".into(), ProfileContribution::default());
        assert!(release_profile(&mut project, "baseline"));
    }

    #[test]
    fn item_listed_by_a_second_profile_is_handed_over_not_removed() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            let mut first = profile("first");
            first.skills = vec!["react".into()];
            write_profile(&first);
            let mut second = profile("second");
            second.skills = vec!["react".into()];
            write_profile(&second);

            // `first` is attached earlier, so it owns the record.
            let mut project = empty_project();
            project.profiles = vec!["first".into(), "second".into()];
            project.local_confirmed_profiles = project.profiles.clone();
            reconcile_project_profiles(&mut project);
            assert_eq!(project.profile_contributions["first"].skills, vec!["react"]);
            assert!(!project.profile_contributions.contains_key("second"));

            // Detach `first`: the skill stays and `second` takes the record.
            project.profiles = vec!["second".into()];
            project.local_confirmed_profiles = project.profiles.clone();
            reconcile_project_profiles(&mut project);
            assert_eq!(project.skills, vec!["react"]);
            assert_eq!(project.profile_contributions["second"].skills, vec!["react"]);
            assert!(!project.profile_contributions.contains_key("first"));

            // Same when the owner is attached later and drops the item.
            let mut project = empty_project();
            project.profiles = vec!["second".into(), "first".into()];
            project.local_confirmed_profiles = project.profiles.clone();
            reconcile_project_profiles(&mut project);
            assert_eq!(project.profile_contributions["second"].skills, vec!["react"]);
            second.skills.clear();
            write_profile(&second);
            reconcile_project_profiles(&mut project);
            assert_eq!(project.skills, vec!["react"]);
            assert_eq!(project.profile_contributions["first"].skills, vec!["react"]);
            assert!(!project.profile_contributions.contains_key("second"));
        });
    }

    #[test]
    fn pre_existing_item_is_adopted_by_the_first_profile_that_lists_it() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            let mut first = profile("first");
            first.skills = vec!["react".into()];
            write_profile(&first);
            let mut second = profile("second");
            second.skills = vec!["react".into()];
            write_profile(&second);

            let mut project = empty_project();
            project.skills = vec!["react".into()];
            project.profiles = vec!["first".into(), "second".into()];
            project.local_confirmed_profiles = project.profiles.clone();
            reconcile_project_profiles(&mut project);
            assert_eq!(project.profile_contributions["first"].skills, vec!["react"]);
            assert!(!project.profile_contributions.contains_key("second"));

            // Detach the owner: the skill stays and `second` takes the record.
            project.profiles = vec!["second".into()];
            project.local_confirmed_profiles = project.profiles.clone();
            reconcile_project_profiles(&mut project);
            assert_eq!(project.skills, vec!["react"]);
            assert_eq!(
                project.profile_contributions["second"].skills,
                vec!["react"]
            );

            // Detach the last profile that lists it: the skill goes too, even
            // though the project had it before either profile was attached.
            project.profiles.clear();
            reconcile_project_profiles(&mut project);
            assert!(project.skills.is_empty());
            assert!(project.profile_contributions.is_empty());
        });
    }

    #[test]
    fn missing_profile_is_reported_and_leaves_state_alone() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            let mut p = profile("baseline");
            p.skills = vec!["react".into()];
            write_profile(&p);

            let mut project = empty_project();
            project.profiles = vec!["baseline".into()];
            project.local_confirmed_profiles = project.profiles.clone();
            reconcile_project_profiles(&mut project);

            delete_project_profile("baseline").expect("delete");
            let report = reconcile_project_profiles(&mut project);

            assert_eq!(report.missing_profiles, vec!["baseline"]);
            assert!(!report.changed);
            assert_eq!(project.skills, vec!["react"]);
            assert_eq!(project.profile_contributions["baseline"].skills, vec!["react"]);
        });
    }

    #[test]
    fn mcp_server_membership_ignores_case() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            let mut p = profile("baseline");
            p.mcp_servers = vec!["Sentry".into()];
            write_profile(&p);

            let mut project = empty_project();
            project.mcp_servers = vec!["sentry".into()];
            project.profiles = vec!["baseline".into()];
            project.local_confirmed_profiles = project.profiles.clone();
            reconcile_project_profiles(&mut project);

            // The project's spelling is kept in both the list and the record.
            assert_eq!(project.mcp_servers, vec!["sentry"]);
            assert_eq!(
                project.profile_contributions["baseline"].mcp_servers,
                vec!["sentry"]
            );
            assert!(!reconcile_project_profiles(&mut project).changed);
        });
    }

    #[test]
    fn reconcile_is_idempotent_and_dedupes_the_profiles_list() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            let mut p = profile("baseline");
            p.skills = vec!["react".into()];
            write_profile(&p);

            let mut project = empty_project();
            project.profiles = vec!["baseline".into(), "baseline".into()];
            project.local_confirmed_profiles = project.profiles.clone();
            let first = reconcile_project_profiles(&mut project);
            assert!(first.changed);
            assert_eq!(project.profiles, vec!["baseline"]);
            assert_eq!(project.skills, vec!["react"]);

            let snapshot = project.clone();
            let second = reconcile_project_profiles(&mut project);
            assert!(!second.changed);
            assert_eq!(project.skills, snapshot.skills);
            assert_eq!(project.profile_contributions, snapshot.profile_contributions);
        });
    }

    #[test]
    fn prune_and_rename_rewrite_profile_files() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            let mut a = profile("a");
            a.skills = vec!["react".into(), "vitest".into()];
            a.mcp_servers = vec!["GitHub".into(), "sentry".into()];
            write_profile(&a);
            let mut b = profile("b");
            b.skills = vec!["python".into()];
            write_profile(&b);

            let changed = prune_asset_from_profiles(ProfileResourceKind::Skill, "react");
            assert_eq!(changed, vec!["a"]);
            assert_eq!(read_project_profile_parsed("a").unwrap().skills, vec!["vitest"]);
            assert_eq!(read_project_profile_parsed("b").unwrap().skills, vec!["python"]);

            let changed = rename_asset_in_profiles(ProfileResourceKind::McpServer, "github", "gh");
            assert_eq!(changed, vec!["a"]);
            assert_eq!(
                read_project_profile_parsed("a").unwrap().mcp_servers,
                vec!["gh", "sentry"]
            );

            // Renaming onto an existing entry collapses the old one.
            let changed = rename_asset_in_profiles(ProfileResourceKind::McpServer, "gh", "sentry");
            assert_eq!(changed, vec!["a"]);
            assert_eq!(read_project_profile_parsed("a").unwrap().mcp_servers, vec!["sentry"]);

            assert!(prune_asset_from_profiles(ProfileResourceKind::Hook, "nothing").is_empty());
        });
    }

    #[test]
    fn contribution_helpers_strip_rename_and_move_records() {
        let mut project = empty_project();
        project.profiles = vec!["baseline".into()];
        project.local_confirmed_profiles = project.profiles.clone();
        project.profile_contributions.insert(
            "baseline".into(),
            ProfileContribution {
                skills: vec!["react".into()],
                mcp_servers: vec!["github".into()],
                ..Default::default()
            },
        );

        assert!(rename_contribution(&mut project, ProfileResourceKind::McpServer, "github", "gh"));
        assert_eq!(project.profile_contributions["baseline"].mcp_servers, vec!["gh"]);
        assert!(!rename_contribution(&mut project, ProfileResourceKind::Skill, "none", "x"));

        assert!(strip_contribution(&mut project, ProfileResourceKind::Skill, "react"));
        assert_eq!(project.profile_contributions["baseline"].mcp_servers, vec!["gh"]);
        assert!(strip_contribution(&mut project, ProfileResourceKind::McpServer, "gh"));
        assert!(project.profile_contributions.is_empty());

        project.profile_contributions.insert("baseline".into(), ProfileContribution::default());
        assert!(rename_profile_in_project(&mut project, "baseline", "base"));
        assert_eq!(project.profiles, vec!["base"]);
        assert!(project.profile_contributions.contains_key("base"));
        assert!(!rename_profile_in_project(&mut project, "missing", "x"));
    }
}
