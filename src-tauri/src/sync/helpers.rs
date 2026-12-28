use std::collections::{BTreeSet, HashSet};

use serde_json::{json, Map, Value};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::core::store_reads::StoreRead;
use crate::core::{
    agent_machine_name, custom_agent_machine_name, custom_rule_slug, is_valid_asset_name,
    Project,
};

/// The part of an instruction file the user wrote: the raw text without
/// Automatic's managed, rules, groups, index and rules-folder blocks.
pub(crate) fn user_instruction_content(raw: &str) -> String {
    crate::core::strip_rules_folder_section(&crate::core::strip_index_section(
        &crate::core::strip_groups_section(&crate::core::strip_rules_section_pub(
            &crate::core::strip_managed_section_pub(raw),
        )),
    ))
}

/// Whether the user content of an instruction file changed since Automatic
/// last wrote it.  Drift and sync both decide with this, so a file sync
/// leaves alone is always one drift reports as a conflict.
///
/// The snapshot of the user content is the source of truth, so a change to
/// a managed block alone is not a change.  Without a snapshot, the hash of
/// the whole file stands in.  Returns `None` when Automatic has neither
/// record: the caller decides what an unknown file means.
pub(crate) fn instruction_user_content_changed(
    raw: &str,
    stored_hash: Option<&str>,
    snapshot: Option<&str>,
) -> Option<bool> {
    if let Some(snapshot) = snapshot {
        return Some(user_instruction_content(raw).trim() != snapshot.trim());
    }
    stored_hash.map(|stored| crate::core::compute_content_hash(raw) != stored)
}

/// Largest project file [`read_project_text`] reads, in bytes.
pub(crate) const MAX_PROJECT_READ_BYTES: u64 = 1024 * 1024;

/// Read a project file that drift detection compares, refusing anything that
/// is not plain project text.
///
/// Drift runs on a timer against cloned repositories, so a committed
/// symlink to `/dev/zero`, a FIFO, or a huge file must not hang or exhaust
/// the check, and nothing outside the project may reach the drift diff.
///
/// - The path is resolved in full, so a symlink anywhere along it (the file
///   itself or a parent such as `.claude -> ~/.claude`) counts.  It must end
///   at a regular file inside `root` and outside any `.git` directory.
///   Automatic's own links (`.claude/skills/x` -> `.agents/skills/x`) stay
///   inside the project, so they pass.
/// - Anything else (FIFO, socket, device, a dangling link, a link that
///   leaves the project) is refused.  Callers that treat a dangling link as
///   absent check `exists()` or `is_file()` first.
/// - At most [`MAX_PROJECT_READ_BYTES`] are read, and a larger file is
///   refused.  Non-UTF-8 content is refused too, as `read_to_string` does.
///
/// Returns `Ok(None)` when nothing exists at `path`, and `Err(reason)` when
/// the file is refused or cannot be read.  The type check uses `stat`, so a
/// FIFO is never opened.  A file swapped for a FIFO between that check and
/// the open can still block the open; closing that race needs `O_NONBLOCK`,
/// which std does not expose portably.  A swap to any other file is caught
/// by comparing the opened file with the checked one.
pub(crate) fn read_project_text(root: &Path, path: &Path) -> Result<Option<String>, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Failed to inspect {}: {e}", path.display())),
    }
    let target = project_file_target(root, path)?;
    let checked = fs::metadata(&target)
        .map_err(|e| format!("Failed to inspect {}: {e}", path.display()))?;
    if !checked.is_file() {
        return Err(format!("{} is not a regular file", path.display()));
    }

    let file =
        fs::File::open(&target).map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    let opened = file
        .metadata()
        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    if !same_file(&checked, &opened) {
        return Err(format!("{} changed while it was being read", path.display()));
    }
    let mut bytes = Vec::new();
    file.take(MAX_PROJECT_READ_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    if bytes.len() as u64 > MAX_PROJECT_READ_BYTES {
        return Err(format!(
            "{} is larger than {MAX_PROJECT_READ_BYTES} bytes",
            path.display()
        ));
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| format!("{} is not UTF-8 text", path.display()))
}

/// The fully resolved `path`, when it lies inside `root` and outside any
/// `.git` directory.  A `.git/config` target could carry credentials in a
/// remote URL, and drift shows file contents.
pub(super) fn project_file_target(root: &Path, path: &Path) -> Result<PathBuf, String> {
    let outside = || {
        format!(
            "{} resolves to something other than a file inside the project",
            path.display()
        )
    };
    let (Ok(target), Ok(root)) = (fs::canonicalize(path), fs::canonicalize(root)) else {
        return Err(outside());
    };
    if resolves_inside(&root, &target) {
        Ok(target)
    } else {
        Err(outside())
    }
}

/// `true` when the canonical `target` lies inside the canonical `root` and
/// outside any `.git` directory.
fn resolves_inside(root: &Path, target: &Path) -> bool {
    target.strip_prefix(root).is_ok_and(|rel| {
        !rel.components()
            .any(|c| c.as_os_str().eq_ignore_ascii_case(".git"))
    })
}

/// Why sync must not write a file or create a directory at `path`, or
/// `None` when it may.
///
/// The write-side twin of [`read_project_text`].  A cloned repository can
/// commit `CLAUDE.md -> ~/.bashrc`, `.cursor -> /elsewhere` or a FIFO, and a
/// plain `fs::write` follows the link or blocks.  So:
///
/// - An existing `path` is resolved in full and must land inside `root`,
///   outside any `.git` directory, on a regular file or a directory.  A
///   FIFO, socket or device is refused, and so is a dangling link, since
///   writing would create its target.  Links that stay inside the project
///   (`CLAUDE.md -> AGENTS.md`) pass.  A file where a directory is expected
///   (or the reverse) is left for the write itself to fail on: it cannot
///   reach outside the project.
/// - For an absent `path`, the nearest existing ancestor must resolve inside
///   `root`.  That catches a linked parent such as `.claude -> ~/.claude`.
/// - A `..` component is refused outright.  The ancestor walk is lexical, so
///   `new/../../x` would pass it at `root`, and `create_dir_all` would then
///   resolve the `..` and create `x` beside the project.  Names from the
///   committed config or from agent frontmatter can carry one.
///
/// The check runs before the write, so a path swapped in between is not
/// caught.  The threat is committed repository content, not a concurrent
/// attacker, and std has no portable `O_NOFOLLOW`/`openat` to close the gap.
pub(crate) fn project_write_refusal(root: &Path, path: &Path) -> Option<String> {
    let given_root = root;
    let Ok(root) = fs::canonicalize(root) else {
        return Some(format!("project directory {} cannot be resolved", root.display()));
    };
    let outside = || {
        format!(
            "{} resolves to somewhere outside the project",
            path.display()
        )
    };
    // Only the part below the root may not hold `..`: a project registered
    // as `/a/../proj` is the user's own choice of path.
    let below_root = path
        .strip_prefix(given_root)
        .or_else(|_| path.strip_prefix(&root))
        .unwrap_or(path);
    if below_root
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Some(format!("{} contains a `..` component", path.display()));
    }
    // Walk up from `path` to the first entry that exists.  NotADirectory
    // means a parent is a regular file (Cline's legacy `.clinerules` file
    // under `.clinerules/automatic.md`), which is still a step up.
    let mut candidate = path;
    loop {
        match fs::symlink_metadata(candidate) {
            Ok(_) => break,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                match candidate.parent() {
                    Some(parent) => candidate = parent,
                    None => return Some(outside()),
                }
            }
            Err(e) => return Some(format!("Failed to inspect {}: {e}", candidate.display())),
        }
    }
    let Ok(target) = fs::canonicalize(candidate) else {
        return Some(format!("{} is a link to nothing", candidate.display()));
    };
    if !resolves_inside(&root, &target) {
        return Some(outside());
    }
    let Ok(meta) = fs::metadata(&target) else {
        return Some(format!("{} cannot be inspected", candidate.display()));
    };
    if meta.is_file() || meta.is_dir() {
        None
    } else {
        Some(format!(
            "{} is not a regular file or directory",
            candidate.display()
        ))
    }
}

/// Write `contents` to `path` after [`project_write_refusal`] clears it,
/// creating missing parent directories.  A refusal is returned as `Err`.
pub(crate) fn write_project_file(
    root: &Path,
    path: &Path,
    contents: impl AsRef<[u8]>,
) -> Result<(), String> {
    if let Some(reason) = project_write_refusal(root, path) {
        return Err(format!("Refused to write {}: {reason}", path.display()));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
    }
    fs::write(path, contents).map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

/// `create_dir_all(dir)` after [`project_write_refusal`] clears it.
pub(crate) fn create_project_dir(root: &Path, dir: &Path) -> Result<(), String> {
    if let Some(reason) = project_write_refusal(root, dir) {
        return Err(format!("Refused to create {}: {reason}", dir.display()));
    }
    fs::create_dir_all(dir).map_err(|e| format!("Failed to create {}: {e}", dir.display()))
}

/// [`write_project_file`] for one file among many (a sub-agent, a command,
/// a rule).  A refused target is skipped with a log line so the other files
/// still sync; drift reports the refused file as unreadable.  Returns
/// whether the file was written.
pub(crate) fn write_project_file_or_skip(
    root: &Path,
    path: &Path,
    contents: impl AsRef<[u8]>,
) -> Result<bool, String> {
    if let Some(reason) = project_write_refusal(root, path) {
        eprintln!("[automatic] sync: not writing {}: {reason}", path.display());
        return Ok(false);
    }
    write_project_file(root, path, contents).map(|()| true)
}

/// The folder that holds a project's agent files: `.automatic/silent/` under
/// `dir` in Silent mode, and `dir` itself otherwise.  Sync, drift and the
/// instruction editor all read and write agent files here, so Silent mode
/// never touches the files in the project root.  Not checked: see
/// [`checked_project_write_dir`].
pub(crate) fn project_write_dir(dir: &Path, mode: &crate::core::ProjectMode) -> PathBuf {
    match mode {
        crate::core::ProjectMode::Silent => dir.join(".automatic").join("silent"),
        crate::core::ProjectMode::Normal => dir.to_path_buf(),
    }
}

/// [`project_write_dir`] for `project`, refused when the Silent folder
/// resolves outside the project (see [`escaped_silent_dir`]).  With
/// `create`, a missing Silent folder is made, through the contained
/// [`create_project_dir`].  Errors when the project has no folder.
pub(crate) fn checked_project_write_dir(
    project: &crate::core::Project,
    create: bool,
) -> Result<PathBuf, String> {
    if project.directory.is_empty() {
        return Err("Project has no directory configured".into());
    }
    let dir = PathBuf::from(&project.directory);
    let write_dir = project_write_dir(&dir, &project.mode);
    if let Some(reason) = escaped_silent_dir(&dir, &write_dir) {
        return Err(format!("Refused to use the Silent mode folder: {reason}"));
    }
    if create && write_dir != dir && dir.is_dir() {
        create_project_dir(&dir, &write_dir)?;
    }
    Ok(write_dir)
}

/// Why the Silent-mode directory `effective_dir` must not be used, or
/// `None` when it is the project root, absent, or inside the project.
///
/// A committed `.automatic/silent -> /elsewhere` (or a linked `.automatic`)
/// would otherwise send every synced file out of the project.
pub(crate) fn escaped_silent_dir(dir: &Path, effective_dir: &Path) -> Option<String> {
    if effective_dir == dir {
        return None;
    }
    if fs::symlink_metadata(effective_dir).is_err() {
        // Absent: the ancestors still matter, since creating the directory
        // would follow a linked `.automatic`.
        return project_write_refusal(dir, effective_dir);
    }
    let inside = match (fs::canonicalize(effective_dir), fs::canonicalize(dir)) {
        (Ok(silent), Ok(root)) => resolves_inside(&root, &silent),
        _ => false,
    };
    (!inside).then(|| {
        format!(
            "{} resolves to somewhere outside the project",
            effective_dir.display()
        )
    })
}

/// Why `agent`'s root MCP config files in `dir` must not be read, or `None`.
///
/// Shared by drift's Silent-mode problem check and autodetect's discovery,
/// which both read these files through the uncontained discovery reader.
pub(crate) fn refused_root_mcp_file(agent: &dyn crate::agent::Agent, dir: &Path) -> Option<String> {
    agent
        .mcp_merge_inputs(dir)
        .into_iter()
        .chain(agent.owned_config_paths(dir))
        // Absent and dangling paths fail discovery's own read harmlessly;
        // a FIFO or device must reach the check.
        .filter(|p| fs::metadata(p).is_ok_and(|m| !m.is_dir()))
        .find_map(|p| read_project_text(dir, &p).err())
}

/// `true` when `a` and `b` describe the same file.  Off unix there is no
/// stable file id in std, so only the type is compared.
fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        a.dev() == b.dev() && a.ino() == b.ino()
    }
    #[cfg(not(unix))]
    {
        a.is_file() == b.is_file()
    }
}

/// Load the configs of the named MCP servers from the Automatic registry.
///
/// Pass the names the caller goes on to look up in the returned map. Only
/// those servers are read, so a server that cannot be read blocks the
/// projects and agents that use it and no others. A name is matched against
/// the registry listing exactly, and a name with no registry entry is left
/// out of the map.
///
/// A selected server that exists but cannot be read is an error. Leaving it
/// out would make the caller treat it as deleted and drop it from agent
/// config files.
pub(crate) fn load_mcp_server_configs(
    server_names: &[String],
) -> Result<Map<String, Value>, String> {
    let wanted: HashSet<&str> = server_names.iter().map(String::as_str).collect();
    let mut servers = Map::new();

    for name in crate::core::list_mcp_server_configs()? {
        if !wanted.contains(name.as_str()) {
            continue;
        }
        let raw = crate::core::read_mcp_server_config_if_present(&name)
            .map_err(|e| format!("MCP server '{}' could not be read: {}", name, e))?;
        // Deleted between the listing and the read.
        let Some(raw) = raw else {
            continue;
        };
        let config = serde_json::from_str::<Value>(&raw)
            .map_err(|e| format!("MCP server '{}' holds invalid JSON: {}", name, e))?;
        servers.insert(name, config);
    }

    Ok(servers)
}

/// What [`project_mcp_selection`] decided for one project.
pub(crate) struct ProjectMcpSelection {
    /// Enabled servers the project may sync, in the project's order.
    pub names: Vec<String>,
    /// Library configs of those servers.
    pub configs: Map<String, Value>,
    /// Enabled servers the project lists that are limited to another project.
    /// Servers limited to the project's own `id` that this checkout has not
    /// accepted are left out too, but not listed here: the project's pending
    /// notice asks the user to accept them, and this list's problem advises
    /// making a server global, which would hand it to every project.
    pub other_project: Vec<String>,
    /// Enabled servers the project lists that hold an account this checkout
    /// has not picked for it.
    pub needs_integration: Vec<String>,
}

/// The servers `project` syncs, as names and library configs, plus the names
/// it lists that belong to another project.
///
/// Sync, drift and the problems check all start from this, so they agree on
/// what a project gets. A server limited to another project is left out of
/// the first two, as if it were not in the library: the project's committed
/// config can name any server, and this keeps another project's server, and
/// its secrets, out of this project's agent files.
///
/// The committed `id` can be copied too, so a project server counts as this
/// project's only once this checkout accepted the id (see
/// `core::accepted_mcp_scope_id`). Until then it is left out the same way.
///
/// A server an integration created for an account is left out unless this
/// checkout confirmed the integration and picked that account. An account
/// record that cannot be read is an error, because nothing then says which
/// servers those are.
pub(crate) fn project_mcp_selection(
    project: &Project,
) -> Result<ProjectMcpSelection, String> {
    let mut names = project.enabled_mcp_servers();
    let mut configs = load_mcp_server_configs(&names)?;
    let accepted = crate::core::accepted_mcp_scope_id(project);
    let mut other_project = Vec::new();
    let mut unaccepted = Vec::new();
    for name in &names {
        let Some(config) = configs.get(name.as_str()) else {
            continue;
        };
        if crate::core::config_visible_to(config, accepted) {
            continue;
        }
        let own_id = !project.id.is_empty()
            && crate::core::config_scope(config) == Some(project.id.as_str());
        if own_id {
            unaccepted.push(name.clone());
        } else {
            other_project.push(name.clone());
        }
    }
    if !other_project.is_empty() || !unaccepted.is_empty() {
        let hidden = |name: &String| other_project.contains(name) || unaccepted.contains(name);
        names.retain(|name| !hidden(name));
        configs.retain(|name, _| !hidden(name));
    }
    let remote: Vec<&str> = names
        .iter()
        .filter(|name| configs.get(name.as_str()).is_some_and(|c| c.get("url").is_some()))
        .map(String::as_str)
        .collect();
    let needs_integration = crate::core::integrations::servers_needing_attachment(project, &remote)?;
    names.retain(|name| !needs_integration.contains(name));
    configs.retain(|name, _| !needs_integration.contains(name));
    Ok(ProjectMcpSelection { names, configs, other_project, needs_integration })
}

/// Read all skill contents from the global registry for the given names.
///
/// Uses the raw SKILL.md content (without companion resource formatting) so
/// that the content written to project skill files during sync matches exactly
/// what drift detection compares against.  Companion files are handled
/// separately by `copy_skills_to_project` which copies the full directory.
pub(crate) fn load_skill_contents(skill_names: &[String]) -> Vec<(String, String)> {
    let mut contents = Vec::new();
    for name in skill_names {
        match crate::core::read_skill_raw(name) {
            Ok(content) if !content.is_empty() => {
                contents.push((name.clone(), content));
            }
            _ => {}
        }
    }
    contents
}

/// Build the combined skill contents and custom skill name list for a project,
/// deduplicating custom_skills entries whose names already appear in the
/// project's library-backed `skills` list.  Library wins because
/// `copy_skills_to_project` writes library content to disk; a stale
/// custom_skills snapshot would otherwise produce perpetual drift.
pub(crate) fn build_skill_contents(project: &Project) -> (Vec<(String, String)>, Vec<String>) {
    let mut skill_contents = load_skill_contents(&project.skills);
    let library_skill_names: HashSet<&str> = project.skills.iter().map(|s| s.as_str()).collect();
    let custom_skills = project.custom_skills.as_deref().unwrap_or(&[]);
    for cs in custom_skills {
        if library_skill_names.contains(cs.name.as_str()) {
            continue;
        }
        skill_contents.push((cs.name.clone(), cs.content.clone()));
    }
    let custom_skill_names: Vec<String> = custom_skills
        .iter()
        .filter(|s| !library_skill_names.contains(s.name.as_str()))
        .map(|s| s.name.clone())
        .collect();
    (skill_contents, custom_skill_names)
}

/// Prune `custom_skills` entries whose name already appears in the project's
/// library-backed `skills` list.  Returns `true` if any entries were removed.
pub(crate) fn prune_shadowed_custom_skills(project: &mut Project) -> bool {
    let library_names: HashSet<&str> = project.skills.iter().map(|s| s.as_str()).collect();
    let Some(custom) = project.custom_skills.as_mut() else {
        return false;
    };
    let before = custom.len();
    custom.retain(|cs| !library_names.contains(cs.name.as_str()));
    let changed = custom.len() != before;
    if custom.is_empty() {
        project.custom_skills = None;
    }
    changed
}

/// Which project-scoped custom asset kind diverged from disk.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomAssetKind {
    Skill,
    Rule,
    Agent,
    Command,
}

/// Conflict when a project-scoped custom asset's on-disk file differs from the
/// content stored in the project config.
///
/// Unlike library assets (Automatic is source of truth and overwrites on sync),
/// custom skills/rules/agents/commands are authored per-project. When disk and
/// stored content diverge, the user must choose: adopt the on-disk version into
/// Automatic, or overwrite disk with the stored version. Sync favours on-disk
/// and will not silently clobber it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CustomAssetConflict {
    pub kind: CustomAssetKind,
    /// Display / machine name of the asset (skill dir, rule name, agent name, command name).
    pub name: String,
    /// Relative path of the on-disk file from the project (or silent) root.
    pub path: String,
    pub disk_content: String,
    pub automatic_content: String,
}

/// Managed header written at the top of `.automatic/instructions/*.md` files.
const INSTRUCTIONS_MANAGED_HEADER: &str =
    "<!-- managed by Automatic — do not edit by hand -->\n\n";

fn strip_instructions_managed_header(content: &str) -> String {
    content
        .strip_prefix(INSTRUCTIONS_MANAGED_HEADER)
        .unwrap_or(content)
        .trim_end()
        .to_string()
}

/// A project-scoped custom asset whose on-disk file [`read_project_text`]
/// refused or could not read.
#[derive(Debug, Clone)]
pub(crate) struct UnreadableCustomAsset {
    pub kind: CustomAssetKind,
    pub name: String,
    /// Relative path of the on-disk file from the project (or silent) root.
    pub path: String,
    /// The agent whose directory holds the file, or `None` for a file in a
    /// location every agent shares (`.agents/`, `.automatic/instructions/`).
    pub agent_id: Option<String>,
    pub reason: String,
}

/// What [`collect_custom_asset_conflicts`] found on disk.
///
/// An unreadable file has no content to adopt, so it is not a conflict, but
/// sync must still leave it alone: writing would follow a symlink out of the
/// project.  [`conflicting_names`] therefore counts both lists.
#[derive(Debug, Default)]
pub(crate) struct CustomAssetScan {
    pub conflicts: Vec<CustomAssetConflict>,
    pub unreadable: Vec<UnreadableCustomAsset>,
}

impl CustomAssetScan {
    fn extend(&mut self, other: CustomAssetScan) {
        self.conflicts.extend(other.conflicts);
        self.unreadable.extend(other.unreadable);
    }

    fn push_unreadable(
        &mut self,
        kind: CustomAssetKind,
        name: &str,
        path: String,
        agent_id: Option<&str>,
        reason: String,
    ) {
        self.unreadable.push(UnreadableCustomAsset {
            kind,
            name: name.to_string(),
            path,
            agent_id: agent_id.map(str::to_string),
            reason,
        });
    }
}

/// Collect conflicts for all project-scoped custom assets (skills, rules,
/// agents, commands). Missing on-disk files are not conflicts — sync creates
/// them from the stored snapshot.
pub(crate) fn collect_custom_asset_conflicts(project: &Project, dir: &Path) -> CustomAssetScan {
    let mut scan = CustomAssetScan::default();
    scan.extend(collect_custom_skill_conflicts(project, dir));
    scan.extend(collect_custom_rule_conflicts(project, dir));
    scan.extend(collect_custom_agent_conflicts(project, dir));
    scan.extend(collect_custom_command_conflicts(project, dir));
    scan
}

/// Compare each non-library `custom_skills` entry against
/// `.agents/skills/<name>/SKILL.md` under `dir`.
pub(crate) fn collect_custom_skill_conflicts(project: &Project, dir: &Path) -> CustomAssetScan {
    let library_names: HashSet<&str> = project.skills.iter().map(|s| s.as_str()).collect();
    let custom = project.custom_skills.as_deref().unwrap_or(&[]);
    let mut scan = CustomAssetScan::default();

    for cs in custom {
        // Load refuses such a name; this guards a project built in memory.
        if library_names.contains(cs.name.as_str()) || !is_valid_asset_name(&cs.name) {
            continue;
        }
        let skill_md = dir
            .join(".agents")
            .join("skills")
            .join(&cs.name)
            .join("SKILL.md");
        let path = format!(".agents/skills/{}/SKILL.md", cs.name);
        let disk_content = match read_project_text(dir, &skill_md) {
            Ok(Some(c)) => c,
            Ok(None) => continue,
            Err(reason) => {
                scan.push_unreadable(CustomAssetKind::Skill, &cs.name, path, None, reason);
                continue;
            }
        };
        if disk_content == cs.content {
            continue;
        }
        scan.conflicts.push(CustomAssetConflict {
            kind: CustomAssetKind::Skill,
            name: cs.name.clone(),
            path,
            disk_content,
            automatic_content: cs.content.clone(),
        });
    }

    scan
}

/// Compare each `custom_rules` entry against
/// `.automatic/instructions/custom-<slug>.md` under the real project directory
/// (instructions always live at the project root, even in Silent mode).
pub(crate) fn collect_custom_rule_conflicts(project: &Project, _dir: &Path) -> CustomAssetScan {
    // Custom rule files always live under the real project directory.
    let root = Path::new(&project.directory);
    let mut scan = CustomAssetScan::default();

    for cr in &project.custom_rules {
        if cr.content.trim().is_empty() {
            continue;
        }
        let slug = custom_rule_slug(&cr.name);
        let file = root
            .join(".automatic")
            .join("instructions")
            .join(format!("custom-{}.md", slug));
        let path = format!(".automatic/instructions/custom-{}.md", slug);
        let raw = match read_project_text(root, &file) {
            Ok(Some(c)) => c,
            Ok(None) => continue,
            Err(reason) => {
                scan.push_unreadable(CustomAssetKind::Rule, &cr.name, path, None, reason);
                continue;
            }
        };
        let disk_body = strip_instructions_managed_header(&raw);
        let stored_body = cr.content.trim_end().to_string();
        if disk_body == stored_body {
            continue;
        }
        scan.conflicts.push(CustomAssetConflict {
            kind: CustomAssetKind::Rule,
            name: cr.name.clone(),
            path,
            disk_content: disk_body,
            automatic_content: stored_body,
        });
    }

    scan
}

/// Compare each `custom_agents` entry against its file under every
/// configured agent's `agents_dir`, reporting the first that differs or is
/// refused.
pub(crate) fn collect_custom_agent_conflicts(project: &Project, dir: &Path) -> CustomAssetScan {
    let custom = project.custom_agents.as_deref().unwrap_or(&[]);
    let mut scan = CustomAssetScan::default();

    for ca in custom {
        match scan_custom_agent(project, dir, ca) {
            Some(CustomAgentFinding::Conflict { conflict, .. }) => scan.conflicts.push(conflict),
            Some(CustomAgentFinding::Unreadable(unreadable)) => scan.unreadable.push(unreadable),
            None => {}
        }
    }

    scan
}

/// What [`scan_custom_agent`] found for one custom agent.
pub(crate) enum CustomAgentFinding {
    /// The first file that differs from the stored copy.  `agent` owns the
    /// directory that holds it, and knows the file's format.
    Conflict {
        agent: &'static dyn crate::agent::Agent,
        conflict: CustomAssetConflict,
    },
    /// The first file the scan refused to read.
    Unreadable(UnreadableCustomAsset),
}

/// Check one custom agent's file under every configured agent's
/// `agents_dir`.  Returns the first file that differs or is refused, or
/// `None` when every file there matches the stored copy or is absent.
/// Adopt calls this too, so it takes exactly the file the user was shown.
pub(crate) fn scan_custom_agent(
    project: &Project,
    dir: &Path,
    ca: &crate::core::CustomAgent,
) -> Option<CustomAgentFinding> {
    // Sync never writes a name that fails validation, and joining one could
    // read outside the agent directory.
    let Ok(machine_name) = custom_agent_machine_name(ca) else {
        return None;
    };

    for agent_id in &project.agents {
        let Some(agent_instance) = crate::agent::from_id(agent_id) else {
            continue;
        };
        let Some(agents_dir) = agent_instance.agents_dir(dir) else {
            continue;
        };
        // Read the file sync writes.  A compound name such as Copilot's
        // `{name}.agent.md` is not `{name}.{ext}`, and a scan that misses
        // the file lets the next sync overwrite a hand edit.
        let file_path = agents_dir.join(agent_instance.agent_file_name(&machine_name));
        let relative = file_path
            .strip_prefix(dir)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| file_path.display().to_string());
        let disk_content = match read_project_text(dir, &file_path) {
            Ok(Some(c)) => c,
            Ok(None) => continue,
            Err(reason) => {
                return Some(CustomAgentFinding::Unreadable(UnreadableCustomAsset {
                    kind: CustomAssetKind::Agent,
                    name: ca.name.clone(),
                    path: relative,
                    agent_id: Some(agent_id.clone()),
                    reason,
                }));
            }
        };
        let expected = agent_instance.convert_agent_content(&ca.content, &machine_name);
        let compared = agent_instance.without_retired_agent_fields(&disk_content, &ca.content);
        if agent_instance
            .agent_file_differences(&compared, &expected)
            .is_empty()
        {
            // Matches here.  Keep looking: a file in another agent's
            // directory can still differ, or be a link out of the
            // project that sync must not write through.
            continue;
        }
        return Some(CustomAgentFinding::Conflict {
            agent: agent_instance,
            conflict: CustomAssetConflict {
                kind: CustomAssetKind::Agent,
                name: ca.name.clone(),
                path: relative,
                disk_content,
                automatic_content: expected,
            },
        });
    }

    None
}

/// Compare each `custom_commands` entry against `.agents/commands/<name>.md`.
pub(crate) fn collect_custom_command_conflicts(project: &Project, dir: &Path) -> CustomAssetScan {
    let custom = project.custom_commands.as_deref().unwrap_or(&[]);
    let mut scan = CustomAssetScan::default();

    for cc in custom {
        if !is_valid_asset_name(&cc.name) {
            continue;
        }
        let cmd_path = dir
            .join(".agents")
            .join("commands")
            .join(format!("{}.md", cc.name));
        let path = format!(".agents/commands/{}.md", cc.name);
        let disk_content = match read_project_text(dir, &cmd_path) {
            Ok(Some(c)) => c,
            Ok(None) => continue,
            Err(reason) => {
                scan.push_unreadable(CustomAssetKind::Command, &cc.name, path, None, reason);
                continue;
            }
        };
        let expected = crate::agent::render_markdown_command(&cc.content);
        if disk_content == expected {
            continue;
        }
        scan.conflicts.push(CustomAssetConflict {
            kind: CustomAssetKind::Command,
            name: cc.name.clone(),
            path,
            disk_content,
            automatic_content: expected,
        });
    }

    scan
}

/// Names of assets of a given kind that sync must not write: those that
/// conflict with disk and those whose disk file is unreadable.
pub(crate) fn conflicting_names(scan: &CustomAssetScan, kind: CustomAssetKind) -> HashSet<String> {
    scan.conflicts
        .iter()
        .filter(|c| c.kind == kind)
        .map(|c| c.name.clone())
        .chain(
            scan.unreadable
                .iter()
                .filter(|u| u.kind == kind)
                .map(|u| u.name.clone()),
        )
        .collect()
}

/// Find the Automatic binary path.
///
/// Delegates to the canonical resolver so the sync engine, drift check, and
/// MCP registry all emit the identical path string regardless of how the
/// current process was invoked (GUI bundle vs CLI symlink).
pub(crate) fn find_automatic_binary() -> String {
    crate::core::automatic_binary_path()
}

/// Strip any legacy `<!-- automatic:skills:start -->…<!-- automatic:skills:end -->`
/// managed section from a project file.  Returns the path if the file was
/// modified, or None if no cleanup was needed.
pub(crate) fn clean_project_file(dir: &PathBuf, filename: &str) -> Result<Option<String>, String> {
    let path = dir.join(filename);
    if !path.exists() {
        return Ok(None);
    }

    let content = fs::read_to_string(&path).map_err(|e| e.to_string())?;

    if let Some(cleaned) = strip_legacy_skills_section(&content) {
        fs::write(&path, cleaned).map_err(|e| e.to_string())?;
        Ok(Some(path.display().to_string()))
    } else {
        Ok(None)
    }
}

/// The text [`clean_project_file`] writes over `content`: `content` without
/// its legacy `<!-- automatic:skills:start -->` section.  `None` when there
/// is no such section and the file is left alone.  Pure, so the instruction
/// preview sees the file as sync does.
pub(crate) fn strip_legacy_skills_section(content: &str) -> Option<String> {
    let start_marker = "<!-- automatic:skills:start -->";
    let end_marker = "<!-- automatic:skills:end -->";

    let (Some(start), Some(end)) = (content.find(start_marker), content.find(end_marker)) else {
        return None;
    };
    let before = &content[..start];
    let after = &content[end + end_marker.len()..];
    Some(format!(
        "{}{}",
        before.trim_end(),
        if after.trim().is_empty() {
            "\n".to_string()
        } else {
            format!("\n\n{}", after.trim_start())
        }
    ))
}

/// The `AUTOMATIC_PROJECT` value for a project's agent configs: the
/// project `id`. The id is committed with the repo and agent configs such
/// as `.mcp.json` are often committed too, so a machine-local `local_key`
/// would be wrong on every other machine. `mcp-serve` uses the working
/// directory to pick between checkouts that share an id.
///
/// A project with no id yet (its startup backfill failed) gets its name,
/// which `mcp-serve` still resolves. Its configs drift once the id exists,
/// and the next sync writes the id.
pub(crate) fn automatic_project_env_value(project: &crate::core::Project) -> &str {
    if project.id.is_empty() {
        &project.name
    } else {
        &project.id
    }
}

pub(crate) fn add_unique(items: &mut Vec<String>, value: &str) -> bool {
    if items.iter().any(|v| v == value) {
        false
    } else {
        items.push(value.to_string());
        true
    }
}

/// The `url` of a server config, or an empty string when it has none. A
/// server's OAuth token is filed under this URL.
fn server_url(config: &Value) -> &str {
    config.get("url").and_then(|v| v.as_str()).unwrap_or_default()
}

/// Automatic's own MCP server for the project with the `AUTOMATIC_PROJECT`
/// value `automatic_project` (see [`automatic_project_env_value`]).
pub(crate) fn automatic_server_entry(automatic_project: &str) -> Value {
    json!({
        "command": find_automatic_binary(),
        "args": ["mcp-serve"],
        "env": {
            "AUTOMATIC_PROJECT": automatic_project
        }
    })
}

/// Fields of a library config that a stub never carries. They say how to
/// reach or start the server, which the stub's own command replaces, or they
/// can hold a secret. Names other dialects use for the same thing are listed
/// too, because an imported config can still have them.
const FIELDS_THE_STUB_REPLACES: [&str; 20] = [
    "type",
    "transport",
    "transportType",
    "command",
    "args",
    "env",
    "env_vars",
    "environment",
    "cwd",
    "url",
    "serverUrl",
    "httpUrl",
    "headers",
    "http_headers",
    "env_http_headers",
    "requestInit",
    "oauth",
    "auth",
    "bearer_token",
    "bearer_token_env_var",
];

/// The entry an agent gets in place of a server's own config: the Automatic
/// binary with `verb` and the server's name. `verb` is `mcp-run` or
/// `mcp-proxy`, which read the config from the library when the agent starts
/// the server.
///
/// `forwarded` are the variables the agent must hand on. Each is written as
/// an empty value, the "inherit" marker that every agent writer renders in
/// its own way. Other settings, such as timeouts, are kept.
fn stub_entry(verb: &str, server_name: &str, config: Value, forwarded: BTreeSet<String>) -> Value {
    let mut stub = match config {
        Value::Object(fields) => fields,
        _ => Map::new(),
    };
    stub.retain(|field, _| !FIELDS_THE_STUB_REPLACES.contains(&field.as_str()));
    stub.insert("command".to_string(), json!(find_automatic_binary()));
    stub.insert("args".to_string(), json!([verb, server_name]));
    if !forwarded.is_empty() {
        let env = forwarded.into_iter().map(|name| (name, json!(""))).collect();
        stub.insert("env".to_string(), Value::Object(env));
    }
    Value::Object(stub)
}

/// What to do with a server whose `env` or `headers` holds a literal value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LiteralValues {
    /// Write a stub. Every map that ends in an agent's config file uses this.
    Stub,
    /// Keep the values. Only for a caller that hands them to a process it
    /// starts and never writes them to an agent's config file.
    Keep,
}

/// The entry for one library server, or `None` when sync leaves it out.
///
/// A config that cannot work is left out of every agent file. Drift
/// detection builds its expected map through this same function, so a
/// skipped server never reads as drift.
///
/// An HTTP or SSE server with a stored OAuth token always becomes an
/// `mcp-proxy` stub, so the token stays in the secret store. The store is
/// asked only when the answer matters: reading it is expensive, and a server
/// that gets a stub for its literal values gets the same one either way.
fn server_entry(
    server_name: &str,
    server_config: &Value,
    read: StoreRead,
    literals: LiteralValues,
) -> Result<Option<Value>, String> {
    use crate::core::mcp_literals::{
        forwarded_names_for_proxy, forwarded_names_for_run, has_literal_value, is_remote_server,
    };

    if crate::core::mcp_sync_block_reason(server_config).is_some() {
        return Ok(None);
    }
    let cleaned = strip_internal_fields(server_config.clone());
    let stub_literals = literals == LiteralValues::Stub && has_literal_value(&cleaned);

    if stub_literals && !is_remote_server(&cleaned) {
        let forwarded = forwarded_names_for_run(&cleaned);
        return Ok(Some(stub_entry("mcp-run", server_name, cleaned, forwarded)));
    }
    let can_have_token = matches!(cleaned.get("type").and_then(Value::as_str), Some("http" | "sse"));
    if stub_literals
        || (can_have_token
            && crate::proxy::oauth_token_presence(server_name, server_url(&cleaned), read)?)
    {
        let forwarded = forwarded_names_for_proxy(&cleaned);
        return Ok(Some(stub_entry("mcp-proxy", server_name, cleaned, forwarded)));
    }
    // Empty env values are left as they are: they are the canonical "inherit
    // from the environment" marker, and each agent renders them in its own
    // placeholder syntax via `agent::prepare_mcp_servers` at write time.
    Ok(Some(cleaned))
}

/// Build the selected MCP server map for a project, applying all
/// transformations that the sync engine uses: internal `_`-prefixed fields
/// are stripped, and a server that needs a secret becomes a stub.
///
/// The map never holds a literal `env` or `headers` value. A local server
/// that has one becomes an `mcp-run` stub and a remote one an `mcp-proxy`
/// stub. A remote server with a stored OAuth token is an `mcp-proxy` stub
/// too. The stub names the server, and Automatic adds the values when the
/// agent starts it. A stub whose server uses `${workspaceFolder}` has the project
/// folder as its `cwd`, because an agent may start servers in another folder.
///
/// Both `engine.rs` and `drift.rs` must use this function to ensure the
/// expected config matches what is actually written to disk.
///
/// `automatic_project` is the value of the `automatic` entry's
/// `AUTOMATIC_PROJECT` env var. Callers pass
/// [`automatic_project_env_value`].
///
/// An error means the secret store could not say whether an HTTP server has
/// an OAuth token. That decides between the proxy stub and the server's own
/// URL, so there is no map to return: writing the URL over a stub would cut
/// a signed-in server off from its token. The error names the server.
///
/// `read` says who is asking. A sync passes [`StoreRead::Now`]. The drift
/// check runs on a timer and passes [`StoreRead::Background`], so it does not
/// ask a store that has just failed.
///
/// `project_folder` is the project's own folder. In Silent mode it is not the
/// folder the config files go to, so a stub's start folder is set here.
pub(crate) fn build_selected_servers(
    automatic_project: &str,
    project_folder: &str,
    server_names: &[String],
    mcp_config: &Map<String, Value>,
    read: StoreRead,
) -> Result<Map<String, Value>, String> {
    let mut selected_servers = Map::new();

    // Always include the Automatic MCP server
    selected_servers.insert("automatic".to_string(), automatic_server_entry(automatic_project));

    for server_name in server_names.iter().filter(|name| *name != "automatic") {
        let Some(server_config) = mcp_config.get(server_name) else {
            continue;
        };
        if let Some(mut entry) = server_entry(server_name, server_config, read, LiteralValues::Stub)? {
            // `prepare_mcp_servers` drops the field for an agent that has
            // none. A server that is only limited to the project does not get
            // it: a copy of the file in another checkout would then pass the
            // check in `mcp_access`.
            if crate::agent::is_automatic_stub(server_name, &entry)
                && crate::agent::server_uses_workspace_folder(server_config)
            {
                entry["cwd"] = json!(project_folder);
            }
            selected_servers.insert(server_name.clone(), entry);
        }
    }

    Ok(selected_servers)
}

/// Build the selected MCP server map for a *global* (user-level) write, with
/// the same stubs as [`build_selected_servers`] but with the project-only
/// concerns removed:
///
/// - The `"automatic"` builtin is NOT injected — its config bakes in a
///   project name via `AUTOMATIC_PROJECT` and registering it at multiple
///   scopes makes Claude Code deduplicate and drop tools.  See the doc on
///   [`crate::core::ensure_automatic_in_global_mcp`].
/// - `AUTOMATIC_PROJECT` env is therefore absent from every entry.
///
/// A server an integration created for an account is left out too: only a
/// project picks an account.
///
/// An error means the same as it does for [`build_selected_servers`].
pub(crate) fn build_global_selected_servers(
    server_names: &[String],
    mcp_config: &Map<String, Value>,
) -> Result<Map<String, Value>, String> {
    unscoped_servers(server_names, mcp_config, LiteralValues::Stub)
}

/// The library servers `server_names` with their real `env` and `headers`
/// values, for a process Automatic starts itself and passes the values to
/// safely. The result holds secrets: never write it to an agent's config file.
///
/// Leaves out the same servers as [`build_global_selected_servers`]. A server
/// with a stored OAuth token is still an `mcp-proxy` stub, because only the
/// proxy can refresh the token.
pub(crate) fn build_servers_with_values(
    server_names: &[String],
    mcp_config: &Map<String, Value>,
) -> Result<Map<String, Value>, String> {
    unscoped_servers(server_names, mcp_config, LiteralValues::Keep)
}

/// The entries for the servers that are not limited to one project and hold no
/// account of an integration. A global agent config is shared by every
/// project, so neither kind goes in.
fn unscoped_servers(
    server_names: &[String],
    mcp_config: &Map<String, Value>,
    literals: LiteralValues,
) -> Result<Map<String, Value>, String> {
    let accounts = account_servers(server_names, mcp_config)?;
    let mut selected_servers = Map::new();
    for server_name in server_names.iter().filter(|name| *name != "automatic" && !accounts.contains(name)) {
        let Some(server_config) = mcp_config.get(server_name) else {
            continue;
        };
        if crate::core::config_scope(server_config).is_some() {
            continue;
        }
        if let Some(entry) = server_entry(server_name, server_config, StoreRead::Now, literals)? {
            selected_servers.insert(server_name.clone(), entry);
        }
    }
    Ok(selected_servers)
}

/// The servers among `server_names` that an integration created for an
/// account.
pub(crate) fn account_servers(
    server_names: &[String],
    mcp_config: &Map<String, Value>,
) -> Result<Vec<String>, String> {
    let remote: Vec<&str> = server_names
        .iter()
        .filter(|name| mcp_config.get(name.as_str()).is_some_and(|c| c.get("url").is_some()))
        .map(String::as_str)
        .collect();
    if remote.is_empty() {
        return Ok(Vec::new());
    }
    let accounts = crate::core::integrations::created_accounts(&remote)?;
    Ok(accounts.into_iter().map(|account| account.server).collect())
}

/// Validation messages for one MCP server, as reported after a sync.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct McpServerNote {
    pub server: String,
    pub messages: Vec<String>,
}

/// What config validation decided for a set of servers: which ones the sync
/// guard leaves out of agent files, and which ones sync with warnings.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct McpConfigSyncNotes {
    pub skipped: Vec<McpServerNote>,
    pub warnings: Vec<McpServerNote>,
    /// Servers the project lists that are limited to another project. Sync
    /// leaves them out of every agent file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_project: Vec<String>,
    /// Servers the project lists that hold an account of an integration the
    /// project does not use here. Sync leaves them out as well.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs_integration: Vec<String>,
}

impl McpConfigSyncNotes {
    pub fn is_empty(&self) -> bool {
        self.skipped.is_empty()
            && self.warnings.is_empty()
            && self.other_project.is_empty()
            && self.needs_integration.is_empty()
    }
}

/// Validate each named server and sort the results into skipped and warned.
/// A discovered config is never skipped, so its errors are listed with the
/// warnings.  Servers missing from the registry are ignored here; the sync
/// already drops them.
pub(crate) fn collect_mcp_config_notes(
    server_names: &[String],
    mcp_config: &Map<String, Value>,
) -> McpConfigSyncNotes {
    use crate::core::McpFindingSeverity;

    let mut notes = McpConfigSyncNotes::default();
    for server_name in server_names {
        let Some(config) = mcp_config.get(server_name) else {
            continue;
        };
        let validation = crate::core::validate_mcp_config(config);
        let errors = validation.messages(McpFindingSeverity::Error);
        let mut warnings = validation.messages(McpFindingSeverity::Warning);

        if crate::core::mcp_sync_block_reason(config).is_some() {
            notes.skipped.push(McpServerNote {
                server: server_name.clone(),
                messages: errors,
            });
            continue;
        }
        let mut messages = errors;
        messages.append(&mut warnings);
        if !messages.is_empty() {
            notes.warnings.push(McpServerNote {
                server: server_name.clone(),
                messages,
            });
        }
    }
    notes
}

/// Remove fields whose names start with `_` from a JSON object.
/// These are Automatic-internal metadata fields (e.g. `_author`) that should
/// never be written to agent configuration files.
pub(crate) fn strip_internal_fields(mut value: Value) -> Value {
    if let Value::Object(ref mut map) = value {
        map.retain(|key, _| !key.starts_with('_'));
    }
    value
}

/// Sync project-local custom agents to a project's agents directory.
///
/// For each custom agent:
/// 1. Extract the machine name from the agent's frontmatter
/// 2. Write to `agents_dir/{machine_name}.md`
///
/// Agents whose names appear in `skip_names` are left untouched on disk
/// (conflict: favour on-disk content until the user resolves it).
///
/// Every machine name is checked before anything is written, so one invalid
/// name fails the call with nothing written.
///
/// Returns the list of files written.
pub(crate) fn sync_custom_agents(
    root: &Path,
    agents_dir: &std::path::Path,
    custom_agents: &[crate::core::CustomAgent],
    agent: &dyn crate::agent::Agent,
    skip_names: &HashSet<String>,
) -> Result<Vec<String>, String> {
    if custom_agents.is_empty() {
        return Ok(Vec::new());
    }
    let machine_names = custom_agents
        .iter()
        .map(custom_agent_machine_name)
        .collect::<Result<Vec<_>, _>>()?;

    create_project_dir(root, agents_dir)?;

    let mut written = Vec::new();

    for (custom_agent, machine_name) in custom_agents.iter().zip(machine_names) {
        if skip_names.contains(&custom_agent.name) {
            continue;
        }
        let converted_content = agent.convert_agent_content(&custom_agent.content, &machine_name);
        let path = agents_dir.join(agent.agent_file_name(&machine_name));

        if !report_agent_content(agent, &machine_name, &custom_agent.content) {
            // A copy that cannot go is reported by drift and the problems
            // list, which check the disk; it must not stop the whole sync.
            match remove_managed_agent_file(root, &path) {
                Ok(true) => written.push(path.display().to_string()),
                Ok(false) => {}
                Err(e) => eprintln!("[automatic] {e}"),
            }
            continue;
        }
        if write_project_file_or_skip(root, &path, &converted_content)? {
            written.push(path.display().to_string());
        }
    }

    Ok(written)
}

/// What the user should hear about one sub-agent for `agent`, each line naming
/// both: notes on what was narrowed, and the refusal when it was not written.
/// Sync logs these, and the project's problems list shows them.
pub(crate) fn agent_content_notes(
    agent: &dyn crate::agent::Agent,
    machine_name: &str,
    content: &str,
) -> (Vec<String>, Option<String>) {
    let label = agent.label();
    let notes = agent
        .agent_content_warnings(content)
        .into_iter()
        .map(|warning| format!("{label} sub-agent `{machine_name}`: {warning}."))
        .collect();
    let refusal = agent
        .agent_content_refusal(content)
        .map(|reason| format!("{label} sub-agent `{machine_name}` was not written: {reason}."));
    (notes, refusal)
}

/// Log what the agent says about a sub-agent.  Returns `false` when it refused
/// the definition.
fn report_agent_content(
    agent: &dyn crate::agent::Agent,
    machine_name: &str,
    content: &str,
) -> bool {
    let (notes, refusal) = agent_content_notes(agent, machine_name, content);
    for line in notes.iter().chain(&refusal) {
        eprintln!("[automatic] {line}");
    }
    agent.agent_content_refusal(content).is_none()
}

/// Remove an earlier managed copy of a refused sub-agent, which may grant what
/// the definition now denies.  A file the user wrote is left alone.
fn remove_managed_agent_file(root: &Path, path: &Path) -> Result<bool, String> {
    if !crate::agent::is_regular_file_in(root, path) || !crate::agent::is_managed_agent_file(path) {
        return Ok(false);
    }
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("Failed to remove refused sub-agent {}: {e}", path.display())),
    }
}

/// `true` when one of the project's own agents has `machine_name`, so a
/// library agent of that name must not be written.  Both would use one file,
/// and the library copy may allow tools the project's agent denies.  Names are
/// compared without case, as macOS and Windows compare file names.
pub(crate) fn custom_agent_takes_name(custom_agent_names: &[String], machine_name: &str) -> bool {
    custom_agent_names.iter().any(|name| name.eq_ignore_ascii_case(machine_name))
}

/// Sync workspace user agents (from `~/.automatic/agents/`) to a project's
/// agents directory.
///
/// For each selected agent:
/// 1. Read the agent content from the global registry
/// 2. Convert to the target format if needed (e.g., TOML for Codex)
/// 3. Write to `agents_dir/{agent_file_name(machine_name)}`
/// 4. Remove stale *managed* agent files not in the selected list (but NOT
///    custom agents, and NOT anything the user placed there by hand)
///
/// A selected agent with the machine name of a custom one is skipped, see
/// [`custom_agent_takes_name`].
pub(crate) fn sync_user_agents(
    root: &Path,
    agents_dir: &std::path::Path,
    user_agent_names: &[String],
    custom_agent_names: &[String],
    agent: &dyn crate::agent::Agent,
) -> Result<Vec<String>, String> {
    // Read every selected agent and check its machine name before writing,
    // so one invalid name fails the call with nothing written.
    let mut selected = Vec::new();
    for name in user_agent_names {
        if let Ok(content) = crate::core::read_subagent(name) {
            let user_agent: crate::core::Subagent =
                serde_json::from_str(&content).map_err(|e| e.to_string())?;
            let machine_name = agent_machine_name("Sub-agent", &user_agent.content, name)?;
            if custom_agent_takes_name(custom_agent_names, &machine_name) {
                continue;
            }
            selected.push((user_agent, machine_name));
        }
    }

    create_project_dir(root, agents_dir)?;

    let mut written = Vec::new();
    // Full filenames, not bare machine names: `agent_file_name` may add a
    // compound extension (Copilot's `{name}.agent.md`), and `Path::extension`
    // only ever sees the last dot-segment, so comparing by filename is the
    // only way to recover the same name that went in — see
    // `Agent::agent_file_name`'s doc comment.
    let mut expected_file_names: std::collections::HashSet<String> =
        std::collections::HashSet::new();

    // Write each selected agent
    for (user_agent, machine_name) in selected {
        // A refused name stays out of the expected set, so the sweep below
        // removes any earlier managed copy.
        if !report_agent_content(agent, &machine_name, &user_agent.content) {
            continue;
        }
        let converted_content = agent.convert_agent_content(&user_agent.content, &machine_name);
        let file_name = agent.agent_file_name(&machine_name);
        let path = agents_dir.join(&file_name);

        if write_project_file_or_skip(root, &path, &converted_content)? {
            written.push(path.display().to_string());
        }
        expected_file_names.insert(file_name);
    }

    // Also add custom agent filenames to the expected set so they're not
    // removed as stale.
    for name in custom_agent_names {
        expected_file_names.insert(agent.agent_file_name(name));
    }

    // Remove stale *managed* agent files: not in the expected set, and
    // carrying the automatic-managed marker. A file that fails the marker
    // check is left alone unconditionally — it might be stale, or it might
    // be something the user wrote directly in this directory; without the
    // marker there is no way to tell, so the safe default is to preserve it.
    if agents_dir.exists() {
        if let Ok(entries) = fs::read_dir(agents_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                // A managed file rebuild could not read is not stale.  Without
                // this, rebuild dropping it would make sync delete it.  The
                // guarded check goes first: the marker check has no size limit.
                if expected_file_names.contains(file_name)
                    || super::rebuild::agent_file_is_refused(root, agent, &path)
                    || !crate::agent::is_managed_agent_file(&path)
                {
                    continue;
                }
                match fs::remove_file(&path) {
                    Ok(()) => written.push(path.display().to_string()),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    // Drift reports the file as stale, and the problems list
                    // names it when its definition was refused.
                    Err(e) => eprintln!(
                        "[automatic] could not remove stale sub-agent {}: {e}",
                        path.display()
                    ),
                }
            }
        }
    }

    Ok(written)
}

/// The machine name and content of a library agent, or `None` when the
/// library no longer holds it.
fn library_agent(id: &str) -> Option<(String, String)> {
    let raw = crate::core::read_subagent(id).ok()?;
    let agent: crate::core::Subagent = serde_json::from_str(&raw).ok()?;
    let machine_name = agent_machine_name("Sub-agent", &agent.content, id).ok()?;
    Some((machine_name, agent.content))
}

/// Delete the files of custom and library agents that `before` has and
/// `after` does not.  Call this before syncing `after`, so sync restores any
/// file that another source now provides under the same name.
///
/// Sync's stale sweep skips a file rebuild cannot read, and once this save
/// lands nothing records what such a file was.  So this is the one point
/// that can tell it apart from the user's own work.  Only a managed file that
/// still matches the stored render goes.  Anything else stays.  Only agent
/// tools in `after` are touched, because a tool the user removed with "Keep"
/// has stopped being synced, not been emptied.
///
/// Returns the deleted paths.  A file that cannot be deleted is logged.
pub(crate) fn remove_dropped_agent_files(
    before: &Project,
    after: &Project,
    dir: &Path,
) -> Result<Vec<String>, String> {
    crate::core::ensure_project_writable(after)?;
    let kept: HashSet<String> = after
        .custom_agents
        .iter()
        .flatten()
        .filter_map(|agent| custom_agent_machine_name(agent).ok())
        .chain(
            after
                .user_agents
                .iter()
                .filter_map(|id| library_agent(id).map(|(machine_name, _)| machine_name)),
        )
        .collect();

    let dropped_custom = before.custom_agents.iter().flatten().filter_map(|agent| {
        let machine_name = custom_agent_machine_name(agent).ok()?;
        Some((machine_name, agent.content.clone()))
    });
    let dropped_library = before
        .user_agents
        .iter()
        .filter(|id| !after.user_agents.contains(id))
        .filter_map(|id| library_agent(id));

    let mut removed = Vec::new();
    for (machine_name, content) in dropped_custom.chain(dropped_library) {
        if kept.contains(&machine_name) {
            continue;
        }
        for agent in after.agents.iter().filter_map(|id| crate::agent::from_id(id)) {
            let Some(agents_dir) = agent.agents_dir(dir) else {
                continue;
            };
            let path = agents_dir.join(agent.agent_file_name(&machine_name));
            let Ok(Some(disk)) = read_project_text(dir, &path) else {
                continue;
            };
            let expected = agent.convert_agent_content(&content, &machine_name);
            let compared = agent.without_retired_agent_fields(&disk, &content);
            if !crate::agent::is_managed_agent_content(&path, &disk)
                || !agent.agent_file_differences(&compared, &expected).is_empty()
            {
                continue;
            }
            if let Some(reason) = project_write_refusal(dir, &path) {
                eprintln!("[automatic] sync: not removing a dropped agent's file: {reason}");
                continue;
            }
            match fs::remove_file(&path) {
                Ok(()) => removed.push(path.display().to_string()),
                Err(e) => eprintln!(
                    "[automatic] sync: failed to remove {}: {e}",
                    path.display()
                ),
            }
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{ClaudeCode, GitHubCopilot};
    use crate::core::{save_subagent, CustomAgent};
    use tempfile::TempDir;

    // ── read_project_text ──────────────────────────────────────────────────

    #[test]
    fn read_project_text_reads_files_and_links_inside_the_project() {
        let project = tempfile::tempdir().unwrap();
        let file = project.path().join("AGENTS.md");
        fs::write(&file, "hello\n").unwrap();
        assert_eq!(
            read_project_text(project.path(), &file).unwrap().as_deref(),
            Some("hello\n")
        );
        assert_eq!(
            read_project_text(project.path(), &project.path().join("absent.md")).unwrap(),
            None
        );

        #[cfg(unix)]
        {
            let link = project.path().join("CLAUDE.md");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            assert_eq!(
                read_project_text(project.path(), &link).unwrap().as_deref(),
                Some("hello\n")
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn read_project_text_refuses_a_symlink_that_leaves_the_project() {
        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let secret = outside.path().join("secret.json");
        fs::write(&secret, "{}").unwrap();
        let link = project.path().join(".mcp.json");
        std::os::unix::fs::symlink(&secret, &link).unwrap();

        let err = read_project_text(project.path(), &link).unwrap_err();
        assert!(err.contains("inside the project"), "{err}");

        let dev_zero = project.path().join("zero.json");
        std::os::unix::fs::symlink("/dev/zero", &dev_zero).unwrap();
        assert!(read_project_text(project.path(), &dev_zero).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn read_project_text_refuses_a_symlink_into_dot_git() {
        let project = tempfile::tempdir().unwrap();
        fs::create_dir_all(project.path().join(".git")).unwrap();
        let config = project.path().join(".git").join("config");
        fs::write(&config, "[remote]\n").unwrap();
        let link = project.path().join("AGENTS.md");
        std::os::unix::fs::symlink(&config, &link).unwrap();

        assert!(read_project_text(project.path(), &link).is_err());
    }

    /// A FIFO would block `read_to_string` until a writer appears.  The
    /// refusal comes from its file type, so the read never opens it.
    #[cfg(unix)]
    #[test]
    fn read_project_text_refuses_a_fifo_without_blocking() {
        let project = tempfile::tempdir().unwrap();
        let fifo = project.path().join(".mcp.json");
        let status = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .expect("run mkfifo");
        assert!(status.success());

        let (tx, rx) = std::sync::mpsc::channel();
        let root = project.path().to_path_buf();
        std::thread::spawn(move || {
            let _ = tx.send(read_project_text(&root, &fifo));
        });
        let err = rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("read blocked on the FIFO")
            .unwrap_err();
        assert!(err.contains("not a regular file"), "{err}");
    }

    /// A parent directory linked out of the project counts, not only a link
    /// at the file itself.
    #[cfg(unix)]
    #[test]
    fn read_project_text_refuses_a_parent_directory_that_leaves_the_project() {
        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("x.md"), "SECRET").unwrap();
        std::os::unix::fs::symlink(outside.path(), project.path().join(".claude")).unwrap();

        let err = read_project_text(project.path(), &project.path().join(".claude/x.md"))
            .unwrap_err();
        assert!(err.contains("inside the project"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn read_project_text_refuses_a_dangling_symlink() {
        let project = tempfile::tempdir().unwrap();
        let link = project.path().join("AGENTS.md");
        std::os::unix::fs::symlink(project.path().join("gone.md"), &link).unwrap();

        assert!(read_project_text(project.path(), &link).is_err());
    }

    #[test]
    fn read_project_text_refuses_an_oversized_file() {
        let project = tempfile::tempdir().unwrap();
        let file = project.path().join("big.md");
        fs::write(&file, vec![b'a'; MAX_PROJECT_READ_BYTES as usize + 1]).unwrap();

        let err = read_project_text(project.path(), &file).unwrap_err();
        assert!(err.contains("larger than"), "{err}");

        fs::write(&file, vec![b'a'; MAX_PROJECT_READ_BYTES as usize]).unwrap();
        assert!(read_project_text(project.path(), &file).unwrap().is_some());
    }

    fn tmp() -> TempDir {
        tempfile::tempdir().expect("tempdir")
    }

    #[test]
    fn sync_custom_agents_refuses_a_deny_list_pi_cannot_honour() {
        let dir = tmp();
        let agents_dir = dir.path().join(".pi").join("agents");
        fs::create_dir_all(&agents_dir).unwrap();
        // An earlier sync wrote this copy before the definition denied Bash.
        let stale = agents_dir.join("planner.md");
        fs::write(&stale, "---\nname: planner\nautomatic-managed: true\n---\nOld.\n").unwrap();
        let denied = vec![CustomAgent {
            name: "planner".to_string(),
            content: "---\nname: planner\ndescription: d\ndisallowedTools: Bash\n---\nPlan.\n"
                .to_string(),
        }];

        sync_custom_agents(dir.path(), &agents_dir, &denied, &crate::agent::Pi, &HashSet::new())
            .expect("a refusal does not fail the sync");
        assert!(!stale.exists(), "a managed copy must not outlive the refusal");

        // A file the user wrote is not Automatic's to remove.
        fs::write(&stale, "---\nname: planner\n---\nMine.\n").unwrap();
        sync_custom_agents(dir.path(), &agents_dir, &denied, &crate::agent::Pi, &HashSet::new())
            .expect("sync");
        assert!(fs::read_to_string(&stale).unwrap().contains("Mine."));
    }

    #[test]
    fn sync_user_agents_refuses_a_deny_list_pi_cannot_honour() {
        let _home = crate::core::temp_test_home();
        let project = tmp();
        let agents_dir = project.path().join(".pi").join("agents");
        fs::create_dir_all(&agents_dir).unwrap();
        save_subagent(
            "planner",
            "planner",
            "---\nname: planner\ndescription: d\ndisallowedTools: Bash\n---\nPlan.\n",
        )
        .unwrap();
        let earlier = agents_dir.join("planner.md");
        fs::write(&earlier, "---\nname: planner\nautomatic-managed: true\n---\nOld.\n").unwrap();

        sync_user_agents(
            project.path(),
            &agents_dir,
            &["planner".to_string()],
            &[],
            &crate::agent::Pi,
        )
        .expect("a refusal does not fail the sync");

        assert!(!earlier.exists(), "the earlier copy must not outlive the refusal");
    }

    #[test]
    fn sync_custom_agents_writes_the_narrowed_tool_list() {
        let dir = tmp();
        let agents_dir = dir.path().join(".pi").join("agents");
        let agents = vec![CustomAgent {
            name: "planner".to_string(),
            content: "---\nname: planner\ndescription: d\ntools: Bash(git:*)\n---\nPlan.\n"
                .to_string(),
        }];

        sync_custom_agents(dir.path(), &agents_dir, &agents, &crate::agent::ThinkRail, &HashSet::new())
            .expect("sync");

        let written = fs::read_to_string(agents_dir.join("planner.md")).unwrap();
        assert!(written.contains("\ntools: []\n"), "{written}");
    }

    #[test]
    fn sync_custom_agents_uses_frontmatter_name_and_fallback_name() {
        let dir = tmp();
        let agents_dir = dir.path().join("agents");
        let custom_agents = vec![
            CustomAgent {
                name: "Display Name".to_string(),
                content: "---\nname: Planner Agent\n---\n\nPlan carefully.\n".to_string(),
            },
            CustomAgent {
                name: "Fallback Agent".to_string(),
                content: "No frontmatter here.\n".to_string(),
            },
        ];

        let written = sync_custom_agents(
            dir.path(),
            &agents_dir,
            &custom_agents,
            &ClaudeCode,
            &HashSet::new(),
        )
        .expect("sync");

        assert_eq!(written.len(), 2);
        assert!(agents_dir.join("planner-agent.md").exists());
        assert!(agents_dir.join("fallback-agent.md").exists());
        assert!(fs::read_to_string(agents_dir.join("planner-agent.md"))
            .expect("read planner")
            .contains("Plan carefully."));
    }

    #[test]
    fn sync_custom_agents_refuses_a_traversal_name_and_writes_nothing() {
        let dir = tmp();
        let root = dir.path().join("project");
        fs::create_dir_all(&root).expect("create project");
        let agents_dir = root.join(".claude").join("agents");
        let custom_agents = vec![
            CustomAgent {
                name: "Good".to_string(),
                content: "---\nname: good\n---\n\nFine.\n".to_string(),
            },
            CustomAgent {
                name: "Evil".to_string(),
                content: "---\nname: ../../../evil\n---\n\nEscape.\n".to_string(),
            },
        ];

        let err =
            sync_custom_agents(&root, &agents_dir, &custom_agents, &ClaudeCode, &HashSet::new())
                .expect_err("a traversal name must be refused");

        assert!(err.contains("Custom agent") && err.contains("Evil"), "{err}");
        assert!(!agents_dir.exists(), "nothing is written");
        assert!(!dir.path().join("evil.md").exists());
    }

    #[test]
    fn sync_user_agents_refuses_a_traversal_frontmatter_name() {
        let _home = crate::core::temp_test_home();
        let project = tmp();
        let agents_dir = project.path().join("agents");

        save_subagent("good", "Good", "---\nname: good\n---\n\nFine.\n")
            .expect("save good subagent");
        save_subagent(
            "imported",
            "Imported",
            "---\nname: ../escaped\n---\n\nEscape.\n",
        )
        .expect("save subagent");

        let err = sync_user_agents(
            project.path(),
            &agents_dir,
            &["good".to_string(), "imported".to_string()],
            &[],
            &ClaudeCode,
        )
        .expect_err("a traversal name must be refused");

        assert!(err.contains("Sub-agent"), "{err}");
        assert!(!project.path().join("escaped.md").exists());
        assert!(!agents_dir.exists(), "nothing is written, not even the valid agent");
    }

    #[test]
    fn custom_conflict_readers_skip_traversal_names() {
        let dir = tmp();
        let outside = dir.path().join("outside.md");
        fs::write(&outside, "secret").expect("write outside");
        fs::write(dir.path().join("SKILL.md"), "secret").expect("write outside skill");
        let project_dir = dir.path().join("project");
        fs::create_dir_all(&project_dir).expect("create project");
        let project = Project {
            name: "p".into(),
            directory: project_dir.to_str().unwrap().into(),
            agents: vec!["claude".into()],
            custom_commands: Some(vec![crate::core::CustomCommand {
                name: "../../../outside".into(),
                content: "x".into(),
            }]),
            custom_skills: Some(vec![crate::core::CustomSkill {
                name: "../../..".into(),
                content: "x".into(),
            }]),
            custom_agents: Some(vec![CustomAgent {
                name: "Evil".into(),
                content: "---\nname: ../../../outside\n---\n".into(),
            }]),
            ..Default::default()
        };

        let scan = collect_custom_asset_conflicts(&project, &project_dir);

        assert!(scan.conflicts.is_empty(), "{:?}", scan.conflicts);
        assert!(scan.unreadable.is_empty(), "{:?}", scan.unreadable);
    }

    #[test]
    fn sync_user_agents_writes_selected_and_removes_stale_non_custom_files() {
        let _home = crate::core::temp_test_home();
        let project = tmp();
        let agents_dir = project.path().join("agents");
        fs::create_dir_all(&agents_dir).expect("create agents dir");

        save_subagent(
            "reviewer-agent",
            "Reviewer Agent",
            "---\nname: Reviewer Agent\n---\n\nReview thoroughly.\n",
        )
        .expect("save reviewer subagent");

        // Simulates a file Automatic itself wrote in an earlier sync for a
        // user agent that has since been removed from the project: carries
        // the managed marker, so the stale sweep must remove it.
        let stale_managed_path = agents_dir.join("stale-agent.md");
        fs::write(
            &stale_managed_path,
            "---\nname: Stale Agent\nautomatic-managed: true\n---\n\nOld content.\n",
        )
        .expect("write stale managed agent");

        // A file the user placed in this directory directly — no marker.
        // Regardless of whether its name happens to collide with anything
        // expected, the stale sweep must never touch it: there is no way to
        // tell it apart from Automatic's own output without the marker, so
        // the safe default is to leave it alone.
        let hand_authored_path = agents_dir.join("hand-authored.md");
        fs::write(
            &hand_authored_path,
            "---\nname: Hand Authored\n---\n\nI wrote this myself.\n",
        )
        .expect("write hand-authored agent");

        let custom_path = agents_dir.join("custom-agent.md");
        fs::write(&custom_path, "---\nname: Custom Agent\n---\n\nKeep me.\n")
            .expect("write custom agent");

        let written = sync_user_agents(
            project.path(),
            &agents_dir,
            &["reviewer-agent".to_string()],
            &["custom-agent".to_string()],
            &ClaudeCode,
        )
        .expect("sync user agents");

        assert!(written.iter().any(|p| p.ends_with("reviewer-agent.md")));
        assert!(written.iter().any(|p| p.ends_with("stale-agent.md")));
        assert!(agents_dir.join("reviewer-agent.md").exists());
        assert!(!stale_managed_path.exists());
        assert!(hand_authored_path.exists());
        assert!(custom_path.exists());
        assert!(fs::read_to_string(agents_dir.join("reviewer-agent.md"))
            .expect("read synced user agent")
            .contains("Review thoroughly."));
    }

    /// GitHub Copilot's `{name}.agent.md` compound extension is exactly the
    /// case that broke the old `file_stem()`-based stale sweep: `mine.agent.md`
    /// stems to `mine.agent`, which fails `is_valid_agent_machine_name` and
    /// so was neither recognised as expected nor swept as stale. The marker
    /// gate now makes that moot — the file simply carries no
    /// `automatic-managed: true` marker, so it survives on that basis alone,
    /// regardless of whether its name happens to collide with Automatic's
    /// own convention.
    #[test]
    fn copilot_hand_written_agent_file_survives_the_stale_sweep() {
        let _home = crate::core::temp_test_home();
        let project = tmp();
        let agents_dir = project.path().join("agents");
        fs::create_dir_all(&agents_dir).expect("create agents dir");

        let hand_written_path = agents_dir.join("mine.agent.md");
        fs::write(
            &hand_written_path,
            "---\nname: Mine\n---\n\nI wrote this myself.\n",
        )
        .expect("write hand-written copilot agent");

        sync_user_agents(project.path(), &agents_dir, &[], &[], &GitHubCopilot)
            .expect("sync user agents");

        assert!(
            hand_written_path.exists(),
            "hand-written .github/agents/mine.agent.md must survive the stale sweep"
        );
    }

    #[test]
    fn automatic_project_is_the_id_or_the_name_without_one() {
        let mut project = crate::core::Project {
            name: "site".to_string(),
            id: "5b1f0c7e-0000-4000-8000-0000000000f1".to_string(),
            local_key: "5b1f0c7e-0000-4000-8000-0000000000f2".to_string(),
            ..Default::default()
        };
        assert_eq!(automatic_project_env_value(&project), project.id);
        let servers = build_selected_servers(automatic_project_env_value(&project), &project.directory, &[], &Map::new(), StoreRead::Now)
            .expect("no servers to check");
        assert_eq!(
            servers["automatic"]["env"]["AUTOMATIC_PROJECT"],
            project.id.as_str(),
            "the committed id, never the machine-local local_key"
        );

        project.id.clear();
        assert_eq!(automatic_project_env_value(&project), "site");
    }

    // ── project_mcp_selection ────────────────────────────────────────────────

    #[test]
    fn project_mcp_selection_leaves_out_another_projects_servers() {
        let home = tmp();
        crate::core::with_test_home(home.path().to_path_buf(), || {
            crate::core::save_mcp_server_config("shared", r#"{"command":"npx"}"#).expect("seed");
            crate::core::save_mcp_server_config("mine", r#"{"command":"npx","_project":"p-1"}"#)
                .expect("seed");
            crate::core::save_mcp_server_config("theirs", r#"{"command":"npx","_project":"p-2"}"#)
                .expect("seed");

            let project = Project {
                id: "p-1".to_string(),
                local_confirmed_project_servers_id: Some("p-1".to_string()),
                mcp_servers: names(&["shared", "mine", "theirs"]),
                ..Default::default()
            };
            let selection = project_mcp_selection(&project).expect("selection");
            assert_eq!(selection.names, names(&["shared", "mine"]));
            assert_eq!(selection.configs.keys().collect::<Vec<_>>(), vec!["mine", "shared"]);
            assert_eq!(selection.other_project, names(&["theirs"]));

            // Not accepted: its own servers are left out, but are not
            // reported as another project's.
            let unaccepted = Project { local_confirmed_project_servers_id: None, ..project.clone() };
            let selection = project_mcp_selection(&unaccepted).expect("selection");
            assert_eq!(selection.names, names(&["shared"]));
            assert_eq!(selection.other_project, names(&["theirs"]));

            // Accepted for an older id: the servers of the new id stay
            // hidden, and the old id's are another project's.
            let moved = Project { id: "p-2".to_string(), ..project.clone() };
            let selection = project_mcp_selection(&moved).expect("selection");
            assert_eq!(selection.names, names(&["shared"]));
            assert_eq!(selection.other_project, names(&["mine"]));

            // A project with no id yet sees global servers only.
            let unnamed = Project { mcp_servers: names(&["shared", "mine"]), ..Default::default() };
            let selection = project_mcp_selection(&unnamed).expect("selection");
            assert_eq!(selection.names, names(&["shared"]));
            assert_eq!(selection.other_project, names(&["mine"]));
        });
    }

    #[test]
    fn global_selection_never_includes_a_project_server() {
        let home = tmp();
        crate::core::with_test_home(home.path().to_path_buf(), || {
            crate::core::save_mcp_server_config("shared", r#"{"command":"npx"}"#).expect("seed");
            crate::core::save_mcp_server_config("mine", r#"{"command":"npx","_project":"p-1"}"#)
                .expect("seed");
            let wanted = names(&["shared", "mine"]);
            let configs = load_mcp_server_configs(&wanted).expect("load");
            let built = build_global_selected_servers(&wanted, &configs).expect("build");
            assert_eq!(built.keys().collect::<Vec<_>>(), vec!["shared"]);
        });
    }

    // ── load_mcp_server_configs ──────────────────────────────────────────────

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn load_mcp_server_configs_fails_for_a_selected_server_it_cannot_read() {
        let home = tmp();
        crate::core::with_test_home(home.path().to_path_buf(), || {
            crate::core::save_mcp_server_config("loader-good", r#"{"command":"npx"}"#)
                .expect("seed");
            crate::core::write_undecryptable_mcp_server_config("loader-locked");

            let err = load_mcp_server_configs(&names(&["loader-good", "loader-locked"]))
                .expect_err("a selected server that cannot be read must stop the load");
            assert!(
                err.contains("loader-locked"),
                "error names the server: {}",
                err
            );
        });
    }

    #[test]
    fn load_mcp_server_configs_ignores_an_unreadable_server_that_is_not_selected() {
        let home = tmp();
        crate::core::with_test_home(home.path().to_path_buf(), || {
            crate::core::save_mcp_server_config("loader-used", r#"{"command":"npx"}"#)
                .expect("seed");
            crate::core::write_undecryptable_mcp_server_config("loader-unused-locked");

            let loaded = load_mcp_server_configs(&names(&["loader-used"])).expect("load");
            assert_eq!(loaded.keys().collect::<Vec<_>>(), vec!["loader-used"]);
            assert_eq!(loaded["loader-used"]["command"], "npx");
        });
    }

    #[test]
    fn load_mcp_server_configs_skips_a_selected_name_with_no_registry_entry() {
        let home = tmp();
        crate::core::with_test_home(home.path().to_path_buf(), || {
            crate::core::save_mcp_server_config("loader-present", r#"{"command":"npx"}"#)
                .expect("seed");

            let loaded = load_mcp_server_configs(&names(&["loader-present", "loader-absent"]))
                .expect("load");
            assert_eq!(loaded.keys().collect::<Vec<_>>(), vec!["loader-present"]);
        });
    }

    #[test]
    fn load_mcp_server_configs_reads_nothing_for_an_empty_selection() {
        let home = tmp();
        crate::core::with_test_home(home.path().to_path_buf(), || {
            crate::core::write_undecryptable_mcp_server_config("loader-idle-locked");

            let loaded = load_mcp_server_configs(&[]).expect("load");
            assert!(loaded.is_empty());
        });
    }

    #[test]
    fn a_server_gets_a_proxy_stub_only_for_a_token_filed_under_its_url() {
        // The secret store is shared by the whole test process, so the
        // server name is one no other test uses.
        let server = "sync-stub-fixture";
        let names = vec![server.to_string()];
        let registry = |url: &str| {
            let mut registry = Map::new();
            registry.insert(server.to_string(), json!({ "type": "http", "url": url }));
            registry
        };
        crate::proxy::store_oauth_token(server, "https://mcp.example.com/mcp", "token")
            .expect("store token");

        let signed_in = build_selected_servers(
            "sync-stub-project",
            "/work/project",
            &names,
            &registry("https://mcp.example.com/mcp"),
            StoreRead::Now,
        )
        .expect("build");
        assert_eq!(signed_in[server]["args"], json!(["mcp-proxy", server]));

        let other_url = build_selected_servers(
            "sync-stub-project",
            "/work/project",
            &names,
            &registry("https://other.example/mcp"),
            StoreRead::Now,
        )
        .expect("build");
        assert_eq!(other_url[server]["url"], "https://other.example/mcp");
        assert!(other_url[server].get("command").is_none());
    }

    /// One HTTP server in a registry map, for the builders.
    fn http_registry(server: &str, url: &str) -> Map<String, Value> {
        let mut registry = Map::new();
        registry.insert(server.to_string(), json!({ "type": "http", "url": url }));
        registry
    }

    /// The store is asked about every HTTP server, signed in or not. A
    /// server that never had a token therefore also stops the build when the
    /// store cannot be read: nothing tells it apart from one whose token
    /// cannot be seen.
    #[test]
    fn a_server_that_never_signed_in_also_stops_the_build_when_the_store_cannot_be_read() {
        use crate::core::secret_store::{set_test_fault, TestFault};

        let server = "sync-stub-never-signed-in-fixture";
        let url = "https://mcp.example.com/mcp";
        let names = vec![server.to_string()];
        let registry = http_registry(server, url);
        let entry = crate::proxy::oauth_token_entry(server, url);

        set_test_fault(&entry, Some(TestFault::Unreadable));
        let built = build_selected_servers("sync-stub-project", "/work/project", &names, &registry, StoreRead::Now);
        set_test_fault(&entry, None);

        let err = built.expect_err("unreadable");
        assert!(err.contains(server), "the error names the server: {err}");
    }

    #[test]
    fn a_token_that_cannot_be_read_stops_the_build_and_is_not_remembered() {
        use crate::core::secret_store::{set_test_fault, TestFault};

        let server = "sync-stub-unreadable-fixture";
        let url = "https://mcp.example.com/mcp";
        let names = vec![server.to_string()];
        let registry = http_registry(server, url);
        // Stored straight into the store, so the presence cache has no
        // answer and the build has to read.
        let entry = crate::proxy::oauth_token_entry(server, url);
        crate::core::secret_store::store_secret(&entry, "token").expect("store token");

        set_test_fault(&entry, Some(TestFault::Unreadable));
        let project = build_selected_servers("sync-stub-project", "/work/project", &names, &registry, StoreRead::Now);
        let global = build_global_selected_servers(&names, &registry);
        set_test_fault(&entry, None);

        // No map comes back, so nothing can write the server's URL over a
        // proxy stub.
        for err in [project.expect_err("unreadable"), global.expect_err("unreadable")] {
            assert!(err.contains(server), "the error names the server: {err}");
        }

        // The failed read was not cached as "no token".
        let project = build_selected_servers("sync-stub-project", "/work/project", &names, &registry, StoreRead::Now).expect("build");
        assert_eq!(project[server]["args"], json!(["mcp-proxy", server]));
        let global = build_global_selected_servers(&names, &registry).expect("build");
        assert_eq!(global[server]["args"], json!(["mcp-proxy", server]));
    }

    // ── Contained writes ───────────────────────────────────────────────

    #[cfg(unix)]
    fn link(target: &Path, at: &Path) {
        std::os::unix::fs::symlink(target, at).expect("symlink");
    }

    #[cfg(unix)]
    #[test]
    fn write_refusal_allows_project_paths_and_links_that_stay_inside() {
        let dir = tmp();
        let root = dir.path();
        fs::write(root.join("AGENTS.md"), "x").expect("write");
        link(Path::new("AGENTS.md"), &root.join("CLAUDE.md"));
        // Cline's legacy `.clinerules` file sits where a directory will go.
        fs::write(root.join(".clinerules"), "legacy").expect("write");

        assert_eq!(project_write_refusal(root, &root.join("CLAUDE.md")), None);
        assert_eq!(project_write_refusal(root, &root.join("new/deep/file.md")), None);
        assert_eq!(project_write_refusal(root, &root.join(".clinerules/automatic.md")), None);

        // A project registered through a `..` path is the user's choice.
        let name = root.file_name().expect("name");
        let roundabout = root.join("..").join(name);
        assert_eq!(project_write_refusal(&roundabout, &roundabout.join("CLAUDE.md")), None);
    }

    #[cfg(unix)]
    #[test]
    fn write_refusal_refuses_links_out_dangling_links_git_and_fifos() {
        let dir = tmp();
        let outside = tmp();
        let root = dir.path();
        link(outside.path(), &root.join(".claude"));
        link(&outside.path().join("missing"), &root.join("dangling.md"));
        fs::create_dir_all(root.join(".git")).expect("mkdir .git");
        link(&root.join(".git"), &root.join(".cursor"));
        let status = std::process::Command::new("mkfifo")
            .arg(root.join("fifo.md"))
            .status()
            .expect("run mkfifo");
        assert!(status.success());

        for refused in [
            ".claude",
            ".claude/agents/new.md",
            "dangling.md",
            ".git/config",
            ".cursor/mcp.json",
            "fifo.md",
            "new/../../escaped/x.md",
        ] {
            assert!(
                project_write_refusal(root, &root.join(refused)).is_some(),
                "{refused} must be refused"
            );
        }
        assert!(write_project_file(root, &root.join(".claude/x.md"), "x").is_err());
        assert!(write_project_file(root, &root.join("new/../../escaped/x.md"), "x").is_err());
        assert!(!root.parent().expect("parent").join("escaped").exists());
        assert!(entry_count(outside.path()) == 0, "nothing may reach outside");
    }

    #[cfg(unix)]
    fn entry_count(dir: &Path) -> usize {
        fs::read_dir(dir).expect("read dir").count()
    }

    /// Case (b): a custom agent's file committed as a link out of the
    /// project is skipped, and the other agents still sync.
    #[cfg(unix)]
    #[test]
    fn sync_custom_agents_skips_a_file_that_links_out_of_the_project() {
        let dir = tmp();
        let outside = tmp();
        let secret = outside.path().join("secret");
        fs::write(&secret, "OUTSIDE").expect("write secret");
        let agents_dir = dir.path().join(".claude").join("agents");
        fs::create_dir_all(&agents_dir).expect("mkdir");
        link(&secret, &agents_dir.join("planner.md"));
        let custom_agents = vec![
            CustomAgent {
                name: "Planner".into(),
                content: "---\nname: planner\n---\nPlan.\n".into(),
            },
            CustomAgent {
                name: "Reviewer".into(),
                content: "---\nname: reviewer\n---\nReview.\n".into(),
            },
        ];

        let written = sync_custom_agents(
            dir.path(),
            &agents_dir,
            &custom_agents,
            &ClaudeCode,
            &HashSet::new(),
        )
        .expect("sync");

        assert_eq!(fs::read_to_string(&secret).expect("read"), "OUTSIDE");
        assert_eq!(written.len(), 1, "{written:?}");
        assert!(agents_dir.join("reviewer.md").is_file());
    }

    /// Case (b): the conflict scan reads the custom agent's file under every
    /// agent directory, not only the first that has one.  A matching file
    /// under `.claude/agents/` no longer hides a link under `.codex/agents/`.
    #[cfg(unix)]
    #[test]
    fn custom_agent_scan_checks_every_agent_directory() {
        let dir = tmp();
        let outside = tmp();
        let content = "---\nname: planner\ndescription: Plans\n---\nPlan.\n";
        let project = Project {
            name: "scan".into(),
            directory: dir.path().display().to_string(),
            agents: vec!["claude".into(), "codex".into()],
            custom_agents: Some(vec![CustomAgent {
                name: "Planner".into(),
                content: content.into(),
            }]),
            ..Default::default()
        };
        let claude_dir = dir.path().join(".claude").join("agents");
        fs::create_dir_all(&claude_dir).expect("mkdir");
        fs::write(
            claude_dir.join("planner.md"),
            crate::agent::Agent::convert_agent_content(&ClaudeCode, content, "planner"),
        )
        .expect("write matching file");
        let codex_dir = dir.path().join(".codex").join("agents");
        fs::create_dir_all(&codex_dir).expect("mkdir");
        let secret = outside.path().join("secret");
        fs::write(&secret, "OUTSIDE").expect("write secret");
        link(&secret, &codex_dir.join("planner.toml"));

        let scan = collect_custom_agent_conflicts(&project, dir.path());

        assert!(
            conflicting_names(&scan, CustomAssetKind::Agent).contains("Planner"),
            "the linked file under .codex/agents must hold the agent back"
        );
    }

    /// The scan reads Copilot's `{name}.agent.md`, so a hand edit there is
    /// reported as a conflict and sync leaves it alone.
    #[test]
    fn custom_agent_scan_reads_copilot_agent_md_file() {
        let dir = tmp();
        let content = "---\nname: planner\ndescription: Plans\n---\nPlan.\n";
        let project = Project {
            name: "scan".into(),
            directory: dir.path().display().to_string(),
            agents: vec!["copilot".into()],
            custom_agents: Some(vec![CustomAgent {
                name: "Planner".into(),
                content: content.into(),
            }]),
            ..Default::default()
        };
        let agents_dir = dir.path().join(".github").join("agents");
        fs::create_dir_all(&agents_dir).expect("mkdir");
        fs::write(agents_dir.join("planner.agent.md"), "hand edited\n").expect("write");

        let scan = collect_custom_agent_conflicts(&project, dir.path());

        assert_eq!(scan.conflicts.len(), 1, "{:?}", scan.conflicts);
        assert_eq!(scan.conflicts[0].path, ".github/agents/planner.agent.md");
        assert_eq!(scan.conflicts[0].disk_content, "hand edited\n");
    }

    /// A frontmatter name that is not a plain file name is never joined to
    /// an agent directory, so the scan cannot read `.claude/planner.md`
    /// through `name: ../planner`.
    #[test]
    fn custom_agent_scan_skips_names_that_are_not_plain_file_names() {
        let dir = tmp();
        let project = Project {
            name: "scan".into(),
            directory: dir.path().display().to_string(),
            agents: vec!["claude".into()],
            custom_agents: Some(vec![CustomAgent {
                name: "Planner".into(),
                content: "---\nname: ../planner\n---\nPlan.\n".into(),
            }]),
            ..Default::default()
        };
        fs::create_dir_all(dir.path().join(".claude").join("agents")).expect("mkdir");
        fs::write(dir.path().join(".claude").join("planner.md"), "outside the agents dir\n")
            .expect("write");

        let scan = collect_custom_agent_conflicts(&project, dir.path());

        assert!(scan.conflicts.is_empty(), "{:?}", scan.conflicts);
        assert!(scan.unreadable.is_empty(), "{:?}", scan.unreadable);
    }

    /// Comparing Codex files by field must not hide an edit: a change to a
    /// key Automatic does not know is still a conflict.
    #[test]
    fn custom_agent_scan_reports_an_edit_to_an_unknown_codex_key() {
        let dir = tmp();
        let content = "---\nname: planner\ndescription: Plans\n---\nPlan.\n";
        let project = Project {
            name: "scan".into(),
            directory: dir.path().display().to_string(),
            agents: vec!["codex".into()],
            custom_agents: Some(vec![CustomAgent {
                name: "Planner".into(),
                content: content.into(),
            }]),
            ..Default::default()
        };
        let agents_dir = dir.path().join(".codex").join("agents");
        fs::create_dir_all(&agents_dir).expect("mkdir");
        let rendered = crate::agent::Agent::convert_agent_content(
            &crate::agent::CodexCli,
            content,
            "planner",
        );
        fs::write(
            agents_dir.join("planner.toml"),
            format!("custom_flag = true\n{rendered}"),
        )
        .expect("write");

        let scan = collect_custom_agent_conflicts(&project, dir.path());

        assert_eq!(scan.conflicts.len(), 1, "{:?}", scan.conflicts);
    }

    /// A comment and `automatic_managed = false` are the user's edits, so
    /// each one is a conflict sync must leave alone.
    #[test]
    fn custom_agent_scan_reports_a_comment_and_a_managed_flag_edit() {
        let content = "---\nname: planner\ndescription: Plans\n---\nPlan.\n";
        let rendered = crate::agent::Agent::convert_agent_content(
            &crate::agent::CodexCli,
            content,
            "planner",
        );
        for disk in [
            format!("# hand note\n{rendered}"),
            rendered.replace("automatic_managed = true", "automatic_managed = false"),
        ] {
            let dir = tmp();
            let project = Project {
                name: "scan".into(),
                directory: dir.path().display().to_string(),
                agents: vec!["codex".into()],
                custom_agents: Some(vec![CustomAgent {
                    name: "Planner".into(),
                    content: content.into(),
                }]),
                ..Default::default()
            };
            let agents_dir = dir.path().join(".codex").join("agents");
            fs::create_dir_all(&agents_dir).expect("mkdir");
            fs::write(agents_dir.join("planner.toml"), &disk).expect("write");

            let scan = collect_custom_agent_conflicts(&project, dir.path());

            assert_eq!(scan.conflicts.len(), 1, "{disk}");
        }
    }

    /// Deleting a line with a non-default value changes the file, even
    /// though a missing `model` or `description` has a default of its own.
    #[test]
    fn custom_agent_scan_reports_a_deleted_model_or_description() {
        let content = "---\nname: planner\ndescription: Plans\nmodel: gpt-5.4\n---\nPlan.\n";
        let rendered = crate::agent::Agent::convert_agent_content(
            &crate::agent::CodexCli,
            content,
            "planner",
        );
        for line in ["description = \"Plans\"\n", "model = \"gpt-5.4\"\n"] {
            let dir = tmp();
            let project = Project {
                name: "scan".into(),
                directory: dir.path().display().to_string(),
                agents: vec!["codex".into()],
                custom_agents: Some(vec![CustomAgent {
                    name: "Planner".into(),
                    content: content.into(),
                }]),
                ..Default::default()
            };
            let agents_dir = dir.path().join(".codex").join("agents");
            fs::create_dir_all(&agents_dir).expect("mkdir");
            assert!(rendered.contains(line));
            fs::write(agents_dir.join("planner.toml"), rendered.replace(line, "")).expect("write");

            let scan = collect_custom_agent_conflicts(&project, dir.path());

            assert_eq!(scan.conflicts.len(), 1, "{line}");
        }
    }

    /// An older version wrote the body unescaped, so `\t` parsed as a tab.
    /// That file means something else than the stored text, so it is a
    /// conflict naming the same file sync would rewrite.
    #[test]
    fn custom_agent_scan_reports_an_older_unescaped_codex_body() {
        let dir = tmp();
        let content = "---\nname: planner\ndescription: Plans\n---\nSplit on \\t.\n";
        let project = Project {
            name: "scan".into(),
            directory: dir.path().display().to_string(),
            agents: vec!["codex".into()],
            custom_agents: Some(vec![CustomAgent {
                name: "Planner".into(),
                content: content.into(),
            }]),
            ..Default::default()
        };
        let agents_dir = dir.path().join(".codex").join("agents");
        fs::create_dir_all(&agents_dir).expect("mkdir");
        let rendered = crate::agent::Agent::convert_agent_content(
            &crate::agent::CodexCli,
            content,
            "planner",
        );
        let older = rendered.replace("\\\\t", "\\t");
        assert_ne!(older, rendered);
        fs::write(agents_dir.join("planner.toml"), older).expect("write");

        let scan = collect_custom_agent_conflicts(&project, dir.path());

        assert_eq!(scan.conflicts.len(), 1, "{:?}", scan.conflicts);
        assert_eq!(scan.conflicts[0].path, ".codex/agents/planner.toml");
    }
}
