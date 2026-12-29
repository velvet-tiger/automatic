use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::agent;
use crate::core::store_reads::StoreRead;
use crate::core::{Project, ProjectMode, ProjectSummary};

use super::rebuild::agent_file_is_refused;

use super::helpers::{
    agent_content_notes, automatic_project_env_value, build_selected_servers, build_skill_contents,
    collect_custom_asset_conflicts, collect_mcp_config_notes, conflicting_names,
    escaped_silent_dir, instruction_user_content_changed, project_mcp_selection, project_write_dir,
    read_project_text, refused_root_mcp_file, user_instruction_content, McpConfigSyncNotes, McpServerNote, MAX_PROJECT_READ_BYTES,
    CustomAssetConflict, CustomAssetKind,
};

// ── Problems types ────────────────────────────────────────────────────────────

/// The category of a project problem, for UI filtering and display.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProjectProblemKind {
    /// An MCP server in the project's managed list also exists at the user
    /// (global) scope for an agent that reads project-local MCP config.  The
    /// agent uses the user-scoped entry and ignores the project-local one.
    McpUserScopeConflict,
    /// The project is in Silent mode, but an agent's MCP config in the project
    /// root lists servers the project does not manage.  Silent mode never
    /// writes the root, so the agent keeps loading those servers until the
    /// user edits the file.
    SilentModeStaleRootMcp,
    /// An MCP server's stored config fails validation.  Servers with errors
    /// are left out of agent files; servers with warnings still sync.
    McpServerConfigInvalid,
    /// Sync left out or changed something for one agent because that agent
    /// cannot hold it, such as a legacy SSE server or a sub-agent tool.
    AgentSyncLimits,
    /// Claude Code blocks edits outside the working folder, and folders this
    /// project should be able to edit are listed nowhere it honours.
    WritableFoldersBlocked,
    /// An agent config file holds an MCP server's `env` or header value in
    /// plain text. An older version wrote it, and no sync has replaced it.
    McpValuesInPlainText,
    /// Junie reads every markdown file in `.agents/` and its subfolders,
    /// except `skills/`, as a sub-agent.  The project's commands live in
    /// `.agents/commands/`, so Junie lists each one as a sub-agent.
    JunieCommandsAsSubagents,
    /// The project names skills that no skill folder has.  Sync skips them.
    MissingSkills,
}

/// A single actionable problem in a project's configuration.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ProjectProblem {
    /// Machine-readable category of the problem.
    pub kind: ProjectProblemKind,
    /// Human-readable title for the problem.
    pub title: String,
    /// Human-readable explanation of what is wrong and why it matters.
    pub description: String,
    /// Steps the user can take to fix the problem, one per entry.  Text
    /// wrapped in backticks is a command or path and renders as code.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub solution: Vec<String>,
    /// Optional reference URL with more context.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_url: Option<String>,
    /// The agent(s) affected (e.g. `"Claude Code"`).
    pub agents: Vec<String>,
    /// Specific resources involved (e.g. MCP server names).
    pub resources: Vec<String>,
    /// The files that hold values, for
    /// [`ProjectProblemKind::McpValuesInPlainText`]. Empty for other kinds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<PlainTextFile>,
    /// The skills to repair, for [`ProjectProblemKind::MissingSkills`].
    /// Empty for other kinds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing_skills: Vec<MissingSkill>,
}

/// A skill the project names that the library no longer has.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct MissingSkill {
    pub name: String,
    /// Whether the project folder holds a copy that can be read.
    pub has_copy: bool,
    /// Why that copy cannot be restored: something in the library has the
    /// name.  `None` when nothing is in the way or there is no copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_blocked: Option<String>,
    /// Whether removing the name lets a sync delete a folder that holds the
    /// skill in this project.  Can be true with no copy to restore.
    #[serde(default)]
    pub removal_deletes: bool,
    /// The attached profiles that provide it.  The name cannot be removed
    /// from the project while one does.
    pub profiles: Vec<String>,
    /// The attached integrations that provide it, with the same effect.
    #[serde(default)]
    pub integrations: Vec<String>,
}

/// One agent config file that holds MCP server values in plain text.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct PlainTextFile {
    /// Relative to the project folder, or absolute when it is outside it.
    pub path: String,
    /// The servers whose values it holds, by name.
    pub servers: Vec<String>,
    /// Whether it is in a git worktree of the project.
    pub in_worktree: bool,
}

/// Full problems report for a project.
#[derive(Debug, Serialize, Deserialize)]
pub struct ProjectProblemsReport {
    /// `true` if there are any problems.
    pub has_problems: bool,
    /// The list of detected problems (may be empty).
    pub problems: Vec<ProjectProblem>,
    /// Things sync narrowed or left out on purpose, such as a dropped
    /// sub-agent tool.  Not problems: nothing needs fixing.
    #[serde(default)]
    pub notes: Vec<String>,
    /// Set when this project's writable folders need Claude Code's user
    /// settings and the user has not said whether Automatic may write there.
    /// Drives the `writable_folders_target` notice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writable_folders_target: Option<WritableFoldersTargetNotice>,
}

/// The decision the `writable_folders_target` notice asks for.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct WritableFoldersTargetNotice {
    /// The folders that would be saved in user settings.
    pub folders: Vec<String>,
    /// Why this project's local settings file cannot hold them.
    pub reason: crate::core::UserSettingsReason,
    /// What to add to `~/.claude/settings.json` to do it by hand.
    pub paste_json: String,
}

/// Check for known configuration problems in a project.
///
/// Currently detects:
/// - MCP servers in the project's managed list that also exist at user scope
///   for an agent with project-local MCP config.  All such conflicts are
///   reported as one problem, with fix steps for each affected agent.
/// - Agent config files, in the project or its worktrees, that still hold an
///   MCP server's values in plain text.
/// - In Silent mode, servers listed in an agent's root MCP config that the
///   project does not manage.
/// - Skills the project names that the library no longer has.
///
/// This is a read-only operation — nothing is written.
pub fn check_project_problems(project: &Project) -> Result<ProjectProblemsReport, String> {
    let mut problems: Vec<ProjectProblem> = Vec::new();
    let mut notes: Vec<String> = Vec::new();

    if !project.directory.is_empty() {
        let dir = PathBuf::from(&project.directory);
        // The Skills list marks a missing skill whatever agents there are.
        if dir.exists() {
            problems.extend(missing_skills_problem(project));
        }
        if dir.exists() && !project.agents.is_empty() {
            problems.extend(user_scope_conflict_problem(project));
            problems.extend(super::plain_text_values::plain_text_values_problem(project));
            problems.extend(junie_commands_as_subagents_problem(project));
            if project.mode == ProjectMode::Silent {
                problems.extend(silent_stale_root_mcp_problem(project, &dir));
            }
            problems.extend(mcp_config_problems(&mcp_config_sync_notes(project)?));
            match project_sync_warnings(project) {
                Ok(warnings) => {
                    problems.extend(agent_sync_limits_problem(warnings.problems));
                    notes = warnings.notes;
                }
                // `mcp_config_sync_notes` has already reported an unreadable server.
                Err(e) => eprintln!("[automatic] could not check agent sync limits: {e}"),
            }
        }
    }

    let mut writable_folders_target = None;
    if project.local_awaiting_confirmation
        && (!project.local_writable_folders.is_empty() || !project.local_confirmed_groups.is_empty())
    {
        notes.push(
            "Automatic does not change which other folders Claude Code may edit for this \
             project until you keep it in the app."
                .to_string(),
        );
    }
    match crate::core::writable_folders_findings(project) {
        Ok(Some(findings)) => {
            problems.extend(writable_folders_problem(&findings));
            notes.extend(writable_folders_notes(&findings));
            writable_folders_target = writable_folders_target_notice(&findings);
        }
        Ok(None) => {}
        Err(e) => notes.push(format!(
            "Automatic could not check which other folders Claude Code may edit: {e}"
        )),
    }

    Ok(ProjectProblemsReport {
        has_problems: !problems.is_empty(),
        problems,
        notes,
        writable_folders_target,
    })
}

/// One problem that lists every skill the project names and nothing supplies.
fn missing_skills_problem(project: &Project) -> Option<ProjectProblem> {
    let missing_skills: Vec<MissingSkill> = crate::core::missing_library_skills(project)
        .into_iter()
        .map(|name| {
            let has_copy = crate::core::project_skill_copy(project, &name).is_ok();
            MissingSkill {
                has_copy,
                restore_blocked: if has_copy {
                    crate::core::skill_restore_blocker(&name).unwrap_or_else(Some)
                } else {
                    None
                },
                removal_deletes: crate::core::removal_deletes_skill_folder(project, &name),
                profiles: crate::core::profiles_providing_skill(project, &name),
                integrations: crate::core::integrations_providing_skill(project, &name),
                name,
            }
        })
        .collect();
    if missing_skills.is_empty() {
        return None;
    }
    let one = missing_skills.len() == 1;
    let (skills, them) = if one { ("a skill", "it") } else { ("skills", "them") };
    Some(ProjectProblem {
        kind: ProjectProblemKind::MissingSkills,
        title: if one {
            "A skill is not in your library".to_string()
        } else {
            format!("{} skills are not in your library", missing_skills.len())
        },
        description: format!(
            "This project uses {skills}, but Automatic cannot find {them}. Sync skips {them}, so \
             agents may not have {them}, and new worktrees do not get {them}.",
        ),
        solution: vec![
            "Restore a skill from the project's own copy, add it to your library again, or \
             remove it from the project."
                .to_string(),
        ],
        reference_url: None,
        agents: Vec::new(),
        resources: missing_skills.iter().map(|skill| skill.name.clone()).collect(),
        files: Vec::new(),
        missing_skills,
    })
}

const CLAUDE_CODE_LABEL: &str = "Claude Code";

/// "1 folder" or "3 folders".
fn folder_count(count: usize) -> String {
    format!("{} folder{}", count, if count == 1 { "" } else { "s" })
}

/// Why the folders went to, or need, user settings, as one sentence.
fn user_settings_reason(reason: crate::core::UserSettingsReason) -> String {
    use crate::core::UserSettingsReason as R;
    let text = match reason {
        R::Preferred => "Your settings say to always use your user settings.",
        R::ReadOnly => "This project is read only on this machine.",
        R::NotRepositoryRoot => {
            "The project folder is not the root of a git repository, so Claude Code would not \
             read a local settings file there."
        }
        R::Tracked => {
            "Git tracks this project's `.claude/settings.local.json`, and Claude Code ignores \
             the folders a tracked local file lists."
        }
        R::SeenTracked => {
            "Claude Code ignores this project's local settings file, because it once saw the \
             file tracked by git. Open Claude Code in this folder once and accept the trust \
             dialog, then sync, to keep the folders to this project."
        }
        R::GitUnavailable => {
            "Automatic could not ask git whether it tracks this project's local settings file."
        }
        R::TrustUnknown => {
            return format!(
                "Automatic could not read `{}`, so it cannot tell whether Claude Code \
                 honours this project's local settings file.",
                crate::core::shown_claude_files().1
            );
        }
    };
    text.to_string()
}

/// The problem for folders Claude Code's block stops agents from editing,
/// with the settings to add by hand. Held back while the
/// `writable_folders_target` notice asks the same question.
fn writable_folders_problem(
    findings: &crate::core::WritableFoldersFindings,
) -> Option<ProjectProblem> {
    let blocked_by = findings.blocked_by.as_ref()?;
    if findings.uncovered.is_empty() || findings.ask_for_user_settings {
        return None;
    }
    let mut description = format!(
        "Claude Code blocks edits outside this project's folder, because `{}` turns the block \
         on. {} this project should be able to edit {} not listed in any settings file Claude \
         Code honours, so agents here cannot edit {}.",
        blocked_by,
        folder_count(findings.uncovered.len()),
        if findings.uncovered.len() == 1 { "is" } else { "are" },
        if findings.uncovered.len() == 1 { "it" } else { "them" },
    );
    if let crate::core::DirsTarget::User(reason) | crate::core::DirsTarget::NeedsConsent(reason) =
        findings.target
    {
        description.push(' ');
        description.push_str(&user_settings_reason(reason));
    }
    Some(ProjectProblem {
        files: Vec::new(),
        missing_skills: Vec::new(),
        kind: ProjectProblemKind::WritableFoldersBlocked,
        title: "Claude Code cannot edit related folders".to_string(),
        description,
        solution: vec![
            format!(
                "Add the folders to `{}`, merging them into any \
                 `permissions` already there: `{}`",
                crate::core::shown_claude_files().0,
                findings.paste_json
            ),
            "Running Claude Code sessions pick up the change without a restart.".to_string(),
        ],
        reference_url: Some("https://code.claude.com/docs/en/permissions.md".to_string()),
        agents: vec![CLAUDE_CODE_LABEL.to_string()],
        resources: findings.uncovered.clone(),
    })
}

/// Information about the folders Claude Code may edit, one line each.
fn writable_folders_notes(findings: &crate::core::WritableFoldersFindings) -> Vec<String> {
    use crate::core::{DirsTarget, FolderSource};
    let mut notes = Vec::new();
    if let DirsTarget::User(reason) = findings.target {
        if !findings.wanted.is_empty() {
            notes.push(format!(
                "Claude Code may edit {} outside this project. They are saved in your user \
                 settings, `{}`, so every Claude Code session on this \
                 machine may edit them. {}",
                folder_count(findings.wanted.len()),
                crate::core::shown_claude_files().0,
                user_settings_reason(reason)
            ));
        }
    }
    for missing in &findings.missing {
        notes.push(match &missing.source {
            FolderSource::GroupMember { group, project } => format!(
                "Claude Code cannot edit {}'s folder from here: `{}` is not on this machine. \
                 It is a member of the group {}.",
                project, missing.path, group
            ),
            FolderSource::Extra | FolderSource::MainCheckout => format!(
                "Claude Code cannot edit `{}` from here, because the folder does not exist.",
                missing.path
            ),
        });
    }
    if let Some(blocked_by) = &findings.blocked_by {
        if !findings.groups_switched_off.is_empty() {
            notes.push(format!(
                "Claude Code blocks edits outside this project's folder, because `{}` turns the \
                 block on. To let agents here edit the other projects in {}, turn on \
                 \"Allow agents to edit across this group\" for it.",
                blocked_by,
                join_words(&findings.groups_switched_off)
            ));
        }
    }
    for refused in &findings.refused {
        let folder = match &refused.source {
            FolderSource::GroupMember { project, .. } => {
                format!("{}'s folder `{}`", project, refused.path)
            }
            FolderSource::Extra | FolderSource::MainCheckout => format!("`{}`", refused.path),
        };
        notes.push(format!(
            "Claude Code may not edit {}, because {}. Add it in Claude Code yourself if you need it.",
            folder, refused.reason
        ));
    }
    if !findings.left_in_tracked_local.is_empty() {
        notes.push(format!(
            "Git tracks this project's `.claude/settings.local.json`, so Automatic no longer \
             changes it. Entries Automatic wrote there earlier stay until you remove them: {}.",
            code_list(&findings.left_in_tracked_local)
        ));
    }
    for unreadable in &findings.unreadable {
        notes.push(format!("Automatic could not read a Claude Code settings file. {unreadable}"));
    }
    for error in &findings.last_sync_errors {
        notes.push(format!(
            "The last sync could not update the folders Claude Code may edit: {error}"
        ));
    }
    notes
}

fn writable_folders_target_notice(
    findings: &crate::core::WritableFoldersFindings,
) -> Option<WritableFoldersTargetNotice> {
    let crate::core::DirsTarget::NeedsConsent(reason) = findings.target else {
        return None;
    };
    if !findings.ask_for_user_settings {
        return None;
    }
    let folders: Vec<String> = findings.wanted.iter().map(|w| w.path.clone()).collect();
    Some(WritableFoldersTargetNotice {
        paste_json: crate::core::writable_folders_paste_json(&folders),
        folders,
        reason,
    })
}

/// Validate the project's enabled MCP servers against the registry and report
/// which ones a sync leaves out and which ones sync with warnings.
pub fn mcp_config_sync_notes(project: &Project) -> Result<McpConfigSyncNotes, String> {
    let super::helpers::ProjectMcpSelection {
        names: enabled_mcp_servers,
        configs: mcp_config,
        other_project,
        needs_integration,
    } = project_mcp_selection(project)?;
    let mut notes = collect_mcp_config_notes(&enabled_mcp_servers, &mcp_config);
    notes.other_project = other_project;
    notes.needs_integration = needs_integration;
    Ok(notes)
}

/// What sync left out or changed for each agent on `project`, one line each.
#[derive(Debug, Default)]
pub struct ProjectSyncWarnings {
    /// Refused sub-agents, and refused copies sync could not remove.
    pub problems: Vec<String>,
    /// Dropped tools, missing fields and left-out SSE servers.
    pub notes: Vec<String>,
}

impl ProjectSyncWarnings {
    pub fn all(&self) -> Vec<String> {
        self.problems.iter().chain(&self.notes).cloned().collect()
    }
}

/// Derived from the project and the disk, so the problems list shows these
/// whenever they are true, not only straight after a sync.
pub fn project_sync_warnings(project: &Project) -> Result<ProjectSyncWarnings, String> {
    let super::helpers::ProjectMcpSelection {
        names: enabled_mcp_servers,
        configs: mcp_config,
        ..
    } = project_mcp_selection(project)?;
    let selected_servers = build_selected_servers(
        automatic_project_env_value(project),
        &project.directory,
        &enabled_mcp_servers,
        &mcp_config,
        StoreRead::Background,
    )?;
    let dir = PathBuf::from(&project.directory);

    let mut sub_agents: Vec<(String, String)> = Vec::new();
    for agent in project.custom_agents.as_deref().unwrap_or(&[]) {
        if let Ok(machine_name) = crate::core::custom_agent_machine_name(agent) {
            sub_agents.push((machine_name, agent.content.clone()));
        }
    }
    let mut warnings = ProjectSyncWarnings::default();
    let own_names: Vec<String> = sub_agents.iter().map(|(name, _)| name.clone()).collect();
    for name in &project.user_agents {
        let stored = crate::core::read_subagent(name)
            .ok()
            .and_then(|raw| serde_json::from_str::<crate::core::Subagent>(&raw).ok());
        let Some(subagent) = stored else {
            continue;
        };
        let Ok(machine_name) =
            crate::core::agent_machine_name("Sub-agent", &subagent.content, name)
        else {
            continue;
        };
        if super::helpers::custom_agent_takes_name(&own_names, &machine_name) {
            warnings.notes.push(format!(
                "The library sub-agent `{machine_name}` is not written, because this project has its own sub-agent with that name. Remove one of them to clear this note."
            ));
            continue;
        }
        sub_agents.push((machine_name, subagent.content));
    }

    for agent_id in &project.agents {
        let Some(agent_instance) = agent::from_id(agent_id) else {
            continue;
        };
        if agent_instance.reads_oauth_client_secret() {
            warnings
                .notes
                .extend(project_client_secret_notes(agent_instance, &selected_servers));
        }
        warnings.notes.extend(start_folder_note(agent_instance, &selected_servers, &mcp_config));
        let prepared = agent::prepare_mcp_servers(agent_instance, &selected_servers, &dir);
        for (name, server) in &prepared {
            if let Some(reason) = agent_instance.mcp_unsupported_reason(server) {
                warnings.notes.push(format!(
                    "{} MCP server `{name}` was left out: {reason}",
                    agent_instance.label()
                ));
            }
        }
        let Some(agents_dir) = agent_instance.agents_dir(&dir) else {
            continue;
        };
        for (machine_name, content) in &sub_agents {
            let (notes, refusal) = agent_content_notes(agent_instance, machine_name, content);
            warnings.notes.extend(notes);
            let Some(refusal) = refusal else {
                continue;
            };
            warnings.problems.push(refusal);
            let copy = agents_dir.join(agent_instance.agent_file_name(machine_name));
            if crate::agent::is_managed_agent_file(&copy) {
                let relative = copy.strip_prefix(&dir).unwrap_or(&copy);
                warnings.problems.push(format!(
                    "Sync has not removed an earlier copy of `{machine_name}` at `{}`. Sync the project, then delete the file by hand if it is still there.",
                    relative.display()
                ));
            }
        }
    }
    // Pi and ThinkRail share `.pi/agents`, so both report one stuck copy.
    let mut seen = HashSet::new();
    warnings.problems.retain(|line| seen.insert(line.clone()));
    let mut seen = HashSet::new();
    warnings.notes.retain(|line| seen.insert(line.clone()));
    Ok(warnings)
}

/// A note naming the servers that work only when `agent_instance` starts them
/// in the project folder, and whose entry does not name that folder. `None`
/// when there are no such servers.
///
/// A server that uses `${workspaceFolder}` is one when the agent's config has
/// no field for the folder. A server limited to the project always is, because
/// sync leaves the folder out of its entry. `library` holds the servers'
/// library configs.
fn start_folder_note(
    agent_instance: &dyn agent::Agent,
    selected: &Map<String, Value>,
    library: &Map<String, Value>,
) -> Option<String> {
    if !agent_instance.capabilities().mcp_servers {
        return None;
    }
    let has_field = agent_instance.mcp_start_folder_field().is_some();
    let names: Vec<String> = selected
        .iter()
        .filter(|(name, entry)| agent::is_automatic_stub(name, entry))
        .filter(|(name, entry)| match entry.get("cwd") {
            Some(_) => !has_field,
            None => library.get(name.as_str()).is_some_and(|config| crate::core::config_scope(config).is_some()),
        })
        .map(|(name, _)| name.clone())
        .collect();
    (!names.is_empty()).then(|| {
        format!(
            "{label} MCP servers {names}: these need the project folder, and their entries do not name it. They start only when {label} runs in the project folder.",
            label = agent_instance.label(),
            names = code_list(&names),
        )
    })
}

/// One note per server whose OAuth client secret the agent would read but
/// that a project file never receives (VEL-458).  Project files are often
/// committed, so the secret is written only to the agent's global config.
fn project_client_secret_notes(
    agent_instance: &dyn agent::Agent,
    servers: &Map<String, Value>,
) -> Vec<String> {
    servers
        .iter()
        .filter(|(_, server)| agent::has_oauth_client_secret(server))
        .map(|(name, _)| {
            format!(
                "{label} MCP server `{name}`: its OAuth client secret is not written to project files. To use the secret, add `{name}` to {label}'s global MCP servers.",
                label = agent_instance.label()
            )
        })
        .collect()
}

const JUNIE_SUBAGENTS_DOCS_URL: &str = "https://junie.jetbrains.com/docs/junie-cli-subagents.html";

/// Junie CLI loads every `.md` file in `<project>/.agents/` and its immediate
/// subfolders as a sub-agent, skipping only `skills/` (VEL-479).  Sync writes
/// the project's commands to `.agents/commands/` and an index to
/// `.agents/commands-index.md`, so with Junie on, each command and the index
/// show up as Junie sub-agents, and Junie may hand tasks to them.
fn junie_commands_as_subagents_problem(project: &Project) -> Option<ProjectProblem> {
    let junie = agent::from_id("junie")?;
    if !project.agents.iter().any(|id| id == junie.id()) {
        return None;
    }
    let mut commands: Vec<String> = project.user_commands.clone();
    if let Some(custom) = &project.custom_commands {
        commands.extend(custom.iter().map(|command| command.name.clone()));
    }
    commands.sort_by_key(|name| name.to_lowercase());
    commands.dedup();
    if commands.is_empty() {
        return None;
    }
    let label = junie.label();
    Some(ProjectProblem {
        files: Vec::new(),
        missing_skills: Vec::new(),
        kind: ProjectProblemKind::JunieCommandsAsSubagents,
        title: "Junie loads commands as sub-agents".to_string(),
        description: format!(
            "{label} reads every markdown file in `.agents/` as a sub-agent, except files in `.agents/skills/`. \
             This project's commands are written to `.agents/commands/`, so {label} lists each command, \
             and the commands index, as a sub-agent and may hand tasks to them."
        ),
        solution: vec![
            "Remove the commands from this project if you do not need them.".to_string(),
            format!("Or remove {label} from this project's agents."),
            format!("Or keep both, and do not pick these entries when {label} offers sub-agents."),
        ],
        reference_url: Some(JUNIE_SUBAGENTS_DOCS_URL.to_string()),
        agents: vec![label.to_string()],
        resources: commands,
    })
}

fn agent_sync_limits_problem(warnings: Vec<String>) -> Option<ProjectProblem> {
    if warnings.is_empty() {
        return None;
    }
    Some(ProjectProblem {
        files: Vec::new(),
        missing_skills: Vec::new(),
        kind: ProjectProblemKind::AgentSyncLimits,
        title: "Sub-agents not written".to_string(),
        description: "The agent cannot restrict these sub-agents as written, so Automatic did not write them. Change the definition, or remove the agent from the project.".to_string(),
        solution: warnings,
        reference_url: None,
        agents: Vec::new(),
        resources: Vec::new(),
    })
}

/// One fix step per server: its name followed by what validation found.
fn mcp_note_steps(notes: &[McpServerNote]) -> Vec<String> {
    notes
        .iter()
        .map(|note| format!("`{}`: {}", note.server, note.messages.join(" ")))
        .collect()
}

/// Turn validation notes into at most two problems: one for servers that are
/// not synced, one for servers that sync with warnings.
fn mcp_config_problems(notes: &McpConfigSyncNotes) -> Vec<ProjectProblem> {
    let mut problems = Vec::new();
    let names = |list: &[McpServerNote]| list.iter().map(|n| n.server.clone()).collect::<Vec<_>>();

    if !notes.skipped.is_empty() {
        let mut solution = mcp_note_steps(&notes.skipped);
        solution.push(
            "Open the server under Library > MCP Servers, apply the suggested fix and save."
                .to_string(),
        );
        problems.push(ProjectProblem {
            files: Vec::new(),
            missing_skills: Vec::new(),
            kind: ProjectProblemKind::McpServerConfigInvalid,
            title: "MCP servers not synced".to_string(),
            description: "These servers cannot start with their current settings, so Automatic leaves them out of every agent config file.".to_string(),
            solution,
            reference_url: None,
            agents: Vec::new(),
            resources: names(&notes.skipped),
        });
    }
    if !notes.other_project.is_empty() {
        let mut solution: Vec<String> = notes
            .other_project
            .iter()
            .map(|name| format!("`{}` is limited to another project.", name))
            .collect();
        solution.push(
            "Remove the server from this project, or open it under Library > MCP Servers and make it available to all projects."
                .to_string(),
        );
        problems.push(ProjectProblem {
            files: Vec::new(),
            missing_skills: Vec::new(),
            kind: ProjectProblemKind::McpServerConfigInvalid,
            title: "MCP servers from another project".to_string(),
            description: "This project lists servers that belong to another project, so Automatic leaves them out of every agent config file.".to_string(),
            solution,
            reference_url: None,
            agents: Vec::new(),
            resources: notes.other_project.clone(),
        });
    }
    if !notes.needs_integration.is_empty() {
        problems.push(ProjectProblem {
            files: Vec::new(),
            missing_skills: Vec::new(),
            kind: ProjectProblemKind::McpServerConfigInvalid,
            title: "MCP servers that need an integration".to_string(),
            description: "These servers hold an account of an integration, and this project does not use that account on this machine. Automatic leaves them out of every agent config file.".to_string(),
            solution: vec![
                "Open Integrations, attach the integration to this project and choose the account.".to_string(),
                "If the project does not need the account, remove the server from it.".to_string(),
            ],
            reference_url: None,
            agents: Vec::new(),
            resources: notes.needs_integration.clone(),
        });
    }
    if !notes.warnings.is_empty() {
        problems.push(ProjectProblem {
            files: Vec::new(),
            missing_skills: Vec::new(),
            kind: ProjectProblemKind::McpServerConfigInvalid,
            title: "MCP server configuration warnings".to_string(),
            description: "These servers are synced, but their settings are likely to cause trouble.".to_string(),
            solution: mcp_note_steps(&notes.warnings),
            reference_url: None,
            agents: Vec::new(),
            resources: names(&notes.warnings),
        });
    }
    problems
}

/// One agent's user-scope conflicts: the servers involved and where the
/// user-scoped copies live.
struct UserScopeConflict {
    agent_id: &'static str,
    agent_label: &'static str,
    config_path: Option<PathBuf>,
    servers: Vec<String>,
}

/// Build the single user-scope conflict problem, or `None` if there is none.
///
/// Only names in `project.mcp_servers` count.  Reading `.mcp.json` from disk
/// would surface legacy or user-authored entries the project no longer
/// references, and in Silent mode Automatic never touches the root file, so
/// such a warning could never be cleared through the UI.  A disabled server
/// is not written to the project config, so it has no project version for
/// the user-level copy to override.
fn user_scope_conflict_problem(project: &Project) -> Option<ProjectProblem> {
    // Not `enabled_mcp_servers()`: that also drops `automatic`, which this
    // check has always kept in the managed set.
    let managed: HashSet<&str> = project
        .mcp_servers
        .iter()
        .filter(|name| !project.disabled_mcp_servers.contains(*name))
        .map(String::as_str)
        .collect();
    if managed.is_empty() {
        return None;
    }

    let mut conflicts: Vec<UserScopeConflict> = Vec::new();
    for agent_id in &project.agents {
        let Some(agent_instance) = agent::from_id(agent_id) else {
            continue;
        };
        // An agent without project-local MCP config (e.g. Cline) only ever
        // reads the user-scoped file, so there is nothing to conflict with.
        if !agent_instance.capabilities().mcp_servers {
            continue;
        }
        let global_servers = agent_instance.discover_global_mcp_servers();
        if global_servers.is_empty() {
            continue;
        }

        // Entries Automatic manages at global scope render identically to the
        // project entry (both come from the same registry config), so the
        // agent's "user scope wins" precedence changes nothing.  Only foreign
        // global entries, such as a `claude mcp add --scope user` the user ran
        // themselves, are real conflicts.
        let managed_global = crate::sync::global_mcp::managed_entries_for(agent_id);
        let mut servers: Vec<String> = managed
            .iter()
            .filter(|name| global_servers.contains_key(**name))
            .filter(|name| !managed_global.iter().any(|m| m == **name))
            .map(|name| name.to_string())
            .collect();
        if servers.is_empty() {
            continue;
        }
        servers.sort();
        conflicts.push(UserScopeConflict {
            agent_id: agent_instance.id(),
            agent_label: agent_instance.label(),
            config_path: agent_instance.global_mcp_target().map(|t| t.path),
            servers,
        });
    }

    if conflicts.is_empty() {
        return None;
    }

    let mut all_servers: Vec<String> = conflicts
        .iter()
        .flat_map(|c| c.servers.iter().cloned())
        .collect();
    all_servers.sort();
    all_servers.dedup();
    let agent_labels: Vec<String> = conflicts.iter().map(|c| c.agent_label.to_string()).collect();
    let plural = all_servers.len() != 1;

    let mut solution: Vec<String> = conflicts.iter().map(user_scope_fix_step).collect();
    solution.push(format!(
        "Or remove {} from this project's MCP list if you want the user-level {}.",
        code_list(&all_servers),
        if plural { "copies" } else { "copy" },
    ));

    Some(ProjectProblem {
        files: Vec::new(),
        missing_skills: Vec::new(),
        kind: ProjectProblemKind::McpUserScopeConflict,
        title: format!(
            "MCP {} also configured at user scope",
            if plural { "servers" } else { "server" }
        ),
        description: format!(
            "{} {} set in this project and in your user-level config for {}. \
             The user-level copy wins, so the project's version is ignored.",
            code_list(&all_servers),
            if plural { "are" } else { "is" },
            join_words(&agent_labels),
        ),
        solution,
        reference_url: Some(
            "https://docs.anthropic.com/en/docs/claude-code/mcp#project-scope".to_string(),
        ),
        agents: agent_labels,
        resources: all_servers,
    })
}

/// The fix step for one agent's user-scope conflicts.
fn user_scope_fix_step(conflict: &UserScopeConflict) -> String {
    let names = code_list(&conflict.servers);
    let file = conflict
        .config_path
        .as_deref()
        .map(|p| format!("`{}`", display_home_path(p)))
        .unwrap_or_else(|| "its user-level MCP config".to_string());

    // Claude Code ships a CLI command for this, which is safer than asking
    // the user to hand-edit ~/.claude.json while a session may be writing it.
    if conflict.agent_id == "claude" {
        let commands: Vec<String> = conflict
            .servers
            .iter()
            .map(|s| format!("`claude mcp remove {} --scope user`", s))
            .collect();
        return format!(
            "{}: run {}, or delete {} from {}.",
            conflict.agent_label,
            commands.join(" and "),
            names,
            file
        );
    }
    format!("{}: delete {} from {}.", conflict.agent_label, names, file)
}

/// Build the Silent-mode stale root MCP problem, or `None` if there is none.
///
/// Silent mode writes every file under `.automatic/silent/` and never touches
/// the project root.  Agents still read the root, so a server left in a root
/// MCP config keeps loading even after it is removed from the project or
/// disabled on it.  The user has to delete it by hand.
fn silent_stale_root_mcp_problem(project: &Project, dir: &std::path::Path) -> Option<ProjectProblem> {
    // Managed means what sync writes, so a server this checkout has not
    // accepted, or another project's, counts as stale here too. If the
    // selection cannot be read, the listed names stand in: the MCP config
    // check reports that failure itself.
    let enabled = project_mcp_selection(project)
        .map(|selection| selection.names)
        .unwrap_or_else(|_| project.enabled_mcp_servers());
    let managed: HashSet<&str> = enabled.iter().map(String::as_str).collect();

    let mut steps: Vec<String> = Vec::new();
    let mut agent_labels: Vec<String> = Vec::new();
    let mut all_servers: Vec<String> = Vec::new();

    for agent_id in &project.agents {
        let Some(agent_instance) = agent::from_id(agent_id) else {
            continue;
        };
        if !agent_instance.capabilities().mcp_servers {
            continue;
        }
        // Discovery reads the root files with plain reads, so check them
        // first: this runs on a timer against a cloned repo.
        if let Some(reason) = refused_root_mcp_file(agent_instance, dir) {
            eprintln!("[automatic] problems: skipping root MCP check: {reason}");
            continue;
        }
        let mut stale: Vec<String> = agent_instance
            .discover_mcp_servers(dir)
            .keys()
            .filter(|name| name.as_str() != "automatic" && !managed.contains(name.as_str()))
            .cloned()
            .collect();
        if stale.is_empty() {
            continue;
        }
        stale.sort();

        let file = root_mcp_file(agent_instance, dir)
            .map(|p| format!("`{}`", p))
            .unwrap_or_else(|| "its MCP config in the project folder".to_string());
        steps.push(format!(
            "{}: delete {} from {}.",
            agent_instance.label(),
            code_list(&stale),
            file
        ));
        agent_labels.push(agent_instance.label().to_string());
        all_servers.extend(stale);
    }

    if steps.is_empty() {
        return None;
    }
    all_servers.sort();
    all_servers.dedup();
    let plural = all_servers.len() != 1;

    steps.push(format!(
        "Or add {} to this project's MCP list, or enable {} there, if you want to keep {}.",
        code_list(&all_servers),
        if plural { "them" } else { "it" },
        if plural { "them" } else { "it" },
    ));

    Some(ProjectProblem {
        files: Vec::new(),
        missing_skills: Vec::new(),
        kind: ProjectProblemKind::SilentModeStaleRootMcp,
        title: format!(
            "Unmanaged MCP {} in the project folder",
            if plural { "servers" } else { "server" }
        ),
        description: format!(
            "{} {} not enabled in this project's MCP list, but {} still load{} {} from the project folder. \
             Silent mode never edits files there, so Automatic cannot remove {}.",
            code_list(&all_servers),
            if plural { "are" } else { "is" },
            join_words(&agent_labels),
            if agent_labels.len() == 1 { "s" } else { "" },
            if plural { "them" } else { "it" },
            if plural { "them" } else { "it" },
        ),
        solution: steps,
        reference_url: None,
        agents: agent_labels,
        resources: all_servers,
    })
}

/// The first existing root MCP config file for `agent`, relative to `dir`.
fn root_mcp_file(agent: &dyn agent::Agent, dir: &std::path::Path) -> Option<String> {
    agent
        .mcp_merge_inputs(dir)
        .into_iter()
        .chain(agent.owned_config_paths(dir))
        .find(|p| p.is_file())
        .map(|p| {
            p.strip_prefix(dir)
                .map(|rel| rel.to_string_lossy().to_string())
                .unwrap_or_else(|_| p.to_string_lossy().to_string())
        })
}

/// `path` with the home directory shown as `~`.
fn display_home_path(path: &std::path::Path) -> String {
    match agent::home_dir().and_then(|home| path.strip_prefix(&home).ok().map(|r| r.to_path_buf())) {
        Some(rel) => format!("~/{}", rel.to_string_lossy()),
        None => path.to_string_lossy().to_string(),
    }
}

/// Server names as backtick-wrapped code, joined for a sentence.
pub(super) fn code_list(names: &[String]) -> String {
    let wrapped: Vec<String> = names.iter().map(|n| format!("`{}`", n)).collect();
    join_words(&wrapped)
}

/// `a`, `a and b`, or `a, b and c`.
fn join_words(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {}", init.join(", "), last),
    }
}

// ── Drift types ───────────────────────────────────────────────────────────────

/// A single file that is out of sync, with a human-readable reason.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriftedFile {
    /// Relative path from the project directory (e.g. `.mcp.json`).
    pub path: String,
    /// Short description of why it's drifted: "missing", "modified", "stale",
    /// "unreadable", or "refused": a file the project no longer lists but
    /// rebuild cannot read, which sync will not delete, so only the user can
    /// clear it.
    pub reason: String,
    /// The content Automatic would generate. Present for "modified" files, and
    /// for every `.gitignore` block entry (an absent block is an empty string).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    /// The content currently on disk. Present when `expected` is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual: Option<String>,
}

/// Per-agent drift report returned by [`check_project_drift`].
#[derive(Debug, Serialize, Deserialize)]
pub struct AgentDrift {
    pub agent_id: String,
    pub agent_label: String,
    pub files: Vec<DriftedFile>,
}

/// A conflict detected when an instruction file exists on disk with user content
/// that Automatic was not aware of (externally created or edited).
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct InstructionFileConflict {
    /// The instruction filename (e.g. `"AGENTS.md"`, `"CLAUDE.md"`).
    pub filename: String,
    /// Agent labels that use this file (e.g. `["Claude Code"]`).
    pub agent_labels: Vec<String>,
    /// The user-authored content currently on disk (stripped of Automatic managed sections).
    pub disk_content: String,
    /// The user-authored content Automatic has stored (empty string if never set through Automatic).
    pub automatic_content: String,
}

/// Full drift report for a project.
#[derive(Debug, Serialize, Deserialize)]
pub struct DriftReport {
    /// `true` if any agent has MCP/skill drift, or instruction/custom assets have conflicts.
    pub drifted: bool,
    /// One entry per agent that has at least one drifted file.
    pub agents: Vec<AgentDrift>,
    /// Instruction files that have content on disk which Automatic does not recognise.
    /// These require user action: keep existing or overwrite.
    #[serde(default)]
    pub instruction_conflicts: Vec<InstructionFileConflict>,
    /// Project-scoped custom skills/rules/agents/commands whose on-disk files
    /// differ from the stored project config. Require user action: adopt disk
    /// (favoured) or overwrite with Automatic's stored content.
    #[serde(default)]
    pub custom_conflicts: Vec<CustomAssetConflict>,
    /// The project-root `.gitignore`, when its Automatic-managed block differs
    /// from what the next sync would leave there.  Not tied to any one agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gitignore: Option<DriftedFile>,
}

/// Check whether the on-disk agent configs match what Automatic would generate.
/// Returns a [`DriftReport`] describing which agents and files have drifted,
/// and any instruction files that have external content Automatic was not aware of.
/// This is a read-only operation — nothing is written.
pub fn check_project_drift(project: &Project) -> Result<DriftReport, String> {
    // An archived project is not synced, so its files are not compared with
    // what a sync would write. It reports no drift.
    if project.directory.is_empty() || project.agents.is_empty() || project.local_archived {
        return Ok(DriftReport {
            drifted: false,
            agents: vec![],
            instruction_conflicts: vec![],
            custom_conflicts: vec![],
            gitignore: None,
        });
    }

    let dir = PathBuf::from(&project.directory);
    if !dir.exists() {
        return Ok(DriftReport {
            drifted: false,
            agents: vec![],
            instruction_conflicts: vec![],
            custom_conflicts: vec![],
            gitignore: None,
        });
    }

    // In Silent mode all synced files live under .automatic/silent/ rather than
    // the project root.  Drift must be checked there — not against the project
    // root where Automatic has never written anything.
    let effective_dir = project_write_dir(&dir, &project.mode);
    if let Some(reason) = escaped_silent_dir(&dir, &effective_dir) {
        let entry = unreadable_entry(".automatic/silent".to_string(), &reason);
        return Ok(DriftReport {
            drifted: true,
            agents: project
                .agents
                .iter()
                .filter_map(|id| agent::from_id(id).map(|a| (id, a)))
                .map(|(id, a)| AgentDrift {
                    agent_id: id.clone(),
                    agent_label: a.label().to_string(),
                    files: vec![entry.clone()],
                })
                .collect(),
            instruction_conflicts: vec![],
            custom_conflicts: vec![],
            gitignore: collect_gitignore_drift(project, &dir),
        });
    }

    // Build the MCP server map using the same logic as the sync engine
    // (strips internal `_` fields, substitutes OAuth proxy configs).
    let super::helpers::ProjectMcpSelection {
        names: enabled_mcp_servers,
        configs: mcp_config,
        ..
    } = project_mcp_selection(project)?;
    // The drift check runs on a timer, so it is a background read: it does
    // not ask a secret store that has just failed.
    let selected_servers = build_selected_servers(
        automatic_project_env_value(project),
        &project.directory,
        &enabled_mcp_servers,
        &mcp_config,
        StoreRead::Background,
    )?;
    let summaries = crate::core::get_project_summaries()?;
    let alternate_servers: Vec<Map<String, Value>> = equivalent_project_idents(project, &summaries)
        .iter()
        .map(|ident| {
            build_selected_servers(
                ident,
                &project.directory,
                &enabled_mcp_servers,
                &mcp_config,
                StoreRead::Background,
            )
        })
        .collect::<Result<_, _>>()?;

    // Build skill contents with dedup: library-backed skills win over stale
    // custom_skills snapshots.
    let (skill_contents, custom_skill_names) = build_skill_contents(project);
    let all_selected_skill_names: Vec<String> = project
        .skills
        .iter()
        .chain(custom_skill_names.iter())
        .cloned()
        .collect();

    // Load workspace command contents from the global registry, mirroring how
    // the sync engine builds the same list in
    // `sync::engine::sync_project_without_autodetect`.
    let workspace_command_contents: Vec<(String, String)> = project
        .user_commands
        .iter()
        .filter_map(|name| {
            crate::core::read_user_command(name)
                .ok()
                .map(|content| (name.clone(), content))
        })
        .collect();
    let empty_custom_commands: Vec<crate::core::CustomCommand> = Vec::new();
    let custom_commands = project
        .custom_commands
        .as_deref()
        .unwrap_or(&empty_custom_commands);

    let custom_scan = collect_custom_asset_conflicts(project, &effective_dir);
    // Unreadable custom assets are reported once, below, so the per-agent
    // collectors skip them like conflicts.
    let conflicting_agents = conflicting_names(&custom_scan, CustomAssetKind::Agent);
    let conflicting_commands = conflicting_names(&custom_scan, CustomAssetKind::Command);
    let custom_conflicts = custom_scan.conflicts;

    // Group attached hooks by target agent, mirroring
    // `sync::engine::sync_project_hooks_step`. A hook that fails to read from
    // the library is skipped rather than failing the whole drift check —
    // drift detection is read-only and best-effort throughout this file.
    let mut hooks_by_agent: std::collections::HashMap<String, Vec<crate::core::Hook>> =
        std::collections::HashMap::new();
    for hook_name in &project.hooks {
        if let Ok(hook) = crate::core::read_hook_parsed(hook_name) {
            hooks_by_agent
                .entry(hook.agent.clone())
                .or_default()
                .push(hook);
        }
    }
    let no_hooks: Vec<crate::core::Hook> = Vec::new();

    // Files no single collector owns but which an agent reads: refused
    // custom-asset and instruction files.  Each is listed under every agent
    // it affects, the way a drifted `.agents/skills/` hub skill already is.
    let mut instruction_unreadable: Vec<DriftedFile> = Vec::new();
    let mut instruction_conflicts =
        collect_instruction_file_conflicts(project, &effective_dir, &mut instruction_unreadable);
    let mut agent_unreadable: Vec<(String, DriftedFile)> = Vec::new();
    instruction_conflicts.extend(collect_shadowing_legacy_instruction_conflicts(
        project,
        &effective_dir,
        &mut agent_unreadable,
    ));
    for asset in custom_scan.unreadable {
        let entry = unreadable_entry(asset.path, &asset.reason);
        match asset.agent_id {
            Some(agent_id) => agent_unreadable.push((agent_id, entry)),
            None => agent_unreadable.extend(
                project
                    .agents
                    .iter()
                    .filter(|id| {
                        agent::from_id(id)
                            .is_some_and(|a| uses_shared_asset(a, &asset.kind, &effective_dir))
                    })
                    .map(|id| (id.clone(), entry.clone())),
            ),
        }
    }
    for entry in instruction_unreadable {
        agent_unreadable.extend(
            project
                .agents
                .iter()
                .filter(|id| {
                    agent::from_id(id).is_some_and(|a| {
                        a.capabilities().instructions && a.project_file_name() == entry.path
                    })
                })
                .map(|id| (id.clone(), entry.clone())),
        );
    }

    let mut agent_drifts: Vec<AgentDrift> = Vec::new();

    for agent_id in &project.agents {
        if let Some(agent_instance) = agent::from_id(agent_id) {
            let mut files: Vec<DriftedFile> = Vec::new();

            collect_mcp_drift_accepting(
                agent_instance,
                &effective_dir,
                &selected_servers,
                &alternate_servers,
                &mut files,
            );
            // Pass custom skill names as local so modified custom skills are
            // not reported as ordinary agent drift. They surface instead as
            // `custom_conflicts` with an adopt/overwrite prompt.
            collect_skills_drift(
                agent_instance,
                &effective_dir,
                &skill_contents,
                &all_selected_skill_names,
                &custom_skill_names,
                &mut files,
            );
            collect_agents_drift(
                agent_instance,
                &effective_dir,
                project.custom_agents.as_deref().unwrap_or(&[]),
                &project.user_agents,
                &conflicting_agents,
                &mut files,
            );
            collect_commands_drift(
                agent_instance,
                &effective_dir,
                &workspace_command_contents,
                custom_commands,
                &conflicting_commands,
                &mut files,
            );
            collect_hooks_drift(
                agent_instance,
                &effective_dir,
                hooks_by_agent.get(agent_id).unwrap_or(&no_hooks),
                &mut files,
            );
            files.extend(
                agent_unreadable
                    .iter()
                    .filter(|(id, _)| id == agent_id)
                    .map(|(_, entry)| entry.clone()),
            );
            // Only Claude Code reads `.worktreeinclude`, so its drift shows
            // under Claude Code. The block lives at the project root even in
            // Silent mode.
            if agent_instance.id() == "claude" {
                files.extend(collect_worktreeinclude_drift(project, &dir));
            }
            // One file can feed two collectors (Gemini's settings.json holds
            // both MCP servers and hooks), so a refused file is listed once.
            let mut seen: HashSet<(String, String)> = HashSet::new();
            files.retain(|f| seen.insert((f.path.clone(), f.reason.clone())));

            if !files.is_empty() {
                agent_drifts.push(AgentDrift {
                    agent_id: agent_id.clone(),
                    agent_label: agent_instance.label().to_string(),
                    files,
                });
            }
        }
    }

    // The block lives at the project root even in Silent mode.
    let gitignore = collect_gitignore_drift(project, &dir);

    let drifted = !agent_drifts.is_empty()
        || !instruction_conflicts.is_empty()
        || !custom_conflicts.is_empty()
        || gitignore.is_some();
    Ok(DriftReport {
        drifted,
        agents: agent_drifts,
        instruction_conflicts,
        custom_conflicts,
        gitignore,
    })
}

/// Compare the managed `.gitignore` block on disk with what the next sync
/// would leave there.
///
/// With `manage_gitignore` on, a missing or edited block is drift, and so is a
/// `.gitignore` Automatic will not edit (the sync would fail on it).  With the
/// setting off, a leftover block is drift, because the next sync removes it;
/// a file Automatic will not edit is ignored, as the sync ignores it.  Both
/// `expected` and `actual` are filled for a comparable block (an absent block
/// is an empty string) so the diff view shows exactly what a sync would change.
/// `.gitignore` itself stays out of `written_files`; only the block is checked.
fn collect_gitignore_drift(project: &Project, dir: &std::path::Path) -> Option<DriftedFile> {
    use crate::core::gitignore::{project_patterns, read_managed_block, render_block, BlockOnDisk};

    let unreadable = |why: &str| Some(unreadable_entry(".gitignore".to_string(), why));
    let actual = match read_managed_block(dir) {
        Ok(BlockOnDisk::Absent) => None,
        Ok(BlockOnDisk::Present(block)) => Some(block),
        Ok(BlockOnDisk::Unmanageable(reason)) if project.manage_gitignore => {
            return unreadable(&reason)
        }
        Ok(BlockOnDisk::Unmanageable(_)) => return None,
        Err(e) => return unreadable(&e),
    };
    let expected = project
        .manage_gitignore
        .then(|| render_block(&project_patterns(dir, project)));
    if expected == actual {
        return None;
    }
    let reason = if actual.is_none() { "missing" } else { "modified" };
    Some(DriftedFile {
        path: ".gitignore".to_string(),
        reason: reason.to_string(),
        expected: Some(expected.unwrap_or_default()),
        actual: Some(actual.unwrap_or_default()),
    })
}

/// Compare the managed `.worktreeinclude` block on disk with what the next
/// sync would leave there. The same rules as [`collect_gitignore_drift`],
/// with `core::worktreeinclude::applies` in place of the setting.
fn collect_worktreeinclude_drift(project: &Project, dir: &std::path::Path) -> Option<DriftedFile> {
    use crate::core::gitignore::BlockOnDisk;
    use crate::core::worktreeinclude::{
        applies, project_patterns, read_managed_block, render_block, FILE_NAME,
    };

    let keeps_block = applies(project);
    let unreadable = |why: &str| Some(unreadable_entry(FILE_NAME.to_string(), why));
    let actual = match read_managed_block(dir) {
        Ok(BlockOnDisk::Absent) => None,
        Ok(BlockOnDisk::Present(block)) => Some(block),
        Ok(BlockOnDisk::Unmanageable(reason)) if keeps_block => return unreadable(&reason),
        Ok(BlockOnDisk::Unmanageable(_)) => return None,
        Err(e) => return unreadable(&e),
    };
    let expected = keeps_block.then(|| render_block(&project_patterns(dir, project)));
    if expected == actual {
        return None;
    }
    let reason = if actual.is_none() { "missing" } else { "modified" };
    Some(DriftedFile {
        path: FILE_NAME.to_string(),
        reason: reason.to_string(),
        expected: Some(expected.unwrap_or_default()),
        actual: Some(actual.unwrap_or_default()),
    })
}

/// Whether `agent` reads a custom asset of `kind` kept in a location every
/// agent shares (`.agents/skills/`, `.agents/commands/`,
/// `.automatic/instructions/`).
fn uses_shared_asset(agent: &dyn agent::Agent, kind: &CustomAssetKind, dir: &Path) -> bool {
    let caps = agent.capabilities();
    match kind {
        CustomAssetKind::Skill => caps.skills,
        CustomAssetKind::Command => agent.commands_dir(dir).is_some(),
        CustomAssetKind::Rule => caps.instructions,
        CustomAssetKind::Agent => caps.agents,
    }
}

/// An "unreadable" drift entry for `path`, logging why so the reason is not
/// lost (the UI shows only the path and the reason word).
fn unreadable_entry(path: String, why: &str) -> DriftedFile {
    eprintln!("[automatic] drift: {why}");
    DriftedFile {
        path,
        reason: "unreadable".to_string(),
        expected: None,
        actual: None,
    }
}

/// Public wrapper for use by the `commands` layer (backs the
/// `get_instruction_file_conflicts` Tauri command, a standalone check
/// independent of the full drift report).
/// Automatically resolves the effective directory based on project mode.
pub fn collect_instruction_conflicts_pub(
    project: &Project,
    dir: &PathBuf,
) -> Vec<InstructionFileConflict> {
    let effective_dir = project_write_dir(dir, &project.mode);
    if let Some(reason) = escaped_silent_dir(dir, &effective_dir) {
        eprintln!("[automatic] drift: {reason}");
        return Vec::new();
    }
    // Unreadable files are logged and reported by the full drift check; this
    // standalone check returns conflicts only.
    let mut conflicts = collect_instruction_file_conflicts(project, &effective_dir, &mut Vec::new());
    conflicts.extend(collect_shadowing_legacy_instruction_conflicts(
        project,
        &effective_dir,
        &mut Vec::new(),
    ));
    conflicts
}

/// Detect instruction files that were modified outside Automatic.
///
/// Uses the stored snapshot of the user-authored content as the primary source
/// of truth. This avoids false conflicts when only Automatic-managed sections
/// (rules, groups, index blocks) changed on disk.
///
/// Also detects "orphaned" files: instruction files that exist on disk but
/// have no stored hash at all (e.g. the user created one manually before
/// Automatic ever synced the project).
///
/// In unified mode, additionally checks whether the instruction files are
/// inconsistent with each other (different user content), even if no
/// individual hash is stored yet.
///
/// A file [`read_project_text`] refuses is pushed to `unreadable`, keyed by
/// its filename in `path`, rather than compared.
fn collect_instruction_file_conflicts(
    project: &Project,
    dir: &PathBuf,
    unreadable: &mut Vec<DriftedFile>,
) -> Vec<InstructionFileConflict> {
    let mut conflicts: Vec<InstructionFileConflict> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    // Collect all instruction filenames and their on-disk user content.
    let mut file_user_contents: Vec<(String, String)> = Vec::new();

    for agent_id in &project.agents {
        let agent_instance = match agent::from_id(agent_id) {
            Some(a) => a,
            None => continue,
        };

        if !agent_instance.capabilities().instructions {
            continue;
        }

        let filename = agent_instance.project_file_name().to_string();
        if seen.contains(&filename) {
            continue;
        }
        seen.insert(filename.clone());

        let file_path = dir.join(&filename);
        if !file_path.exists() {
            continue;
        }

        let raw_disk = match read_project_text(dir, &file_path) {
            Ok(Some(c)) => c,
            Ok(None) => continue,
            Err(reason) => {
                unreadable.push(unreadable_entry(filename, &reason));
                continue;
            }
        };

        let disk_user_content = user_instruction_content(&raw_disk);

        // Skip files with no user content.
        if disk_user_content.trim().is_empty() {
            continue;
        }

        // While CLAUDE.md imports AGENTS.md, sync refuses to write through a
        // link, and per-agent sync keeps a CLAUDE.md with text of its own.
        // Both stay conflicts until the user resolves them.
        if crate::core::is_claude_import_target(project, &filename) {
            let linked = crate::core::claude_import_link_refusal(dir, &filename).is_some();
            let per_agent = project.instruction_mode != "unified";
            if linked
                || (per_agent
                    && !super::engine::import_target_replaceable(
                        dir,
                        &filename,
                        &read_project_text,
                    ))
            {
                file_user_contents.push((filename, disk_user_content));
                continue;
            }
            if per_agent {
                continue;
            }
        }

        let snapshot_content =
            crate::core::read_instruction_snapshot(project.directory.as_str(), &filename);
        // A CLAUDE.md that only imports AGENTS.md is in sync: sync reads
        // AGENTS.md instead of it.
        if crate::core::is_agents_md_import_placeholder(
            project,
            &filename,
            &disk_user_content,
            snapshot_content.as_deref(),
        ) {
            continue;
        }
        // With no stored hash and no snapshot, Automatic never recorded
        // writing this file, so any user content in it is external.
        let is_externally_modified = instruction_user_content_changed(
            &raw_disk,
            project
                .instruction_file_hashes
                .get(&filename)
                .map(String::as_str),
            snapshot_content.as_deref(),
        )
        .unwrap_or(true);

        if is_externally_modified {
            file_user_contents.push((filename, disk_user_content));
        }
    }

    // In unified mode, also check for inconsistency across files, even if
    // individual hashes match.  If files have different user content,
    // something was modified outside of Automatic's unified replication.
    if project.instruction_mode == "unified" && file_user_contents.is_empty() {
        let mut all_contents: Vec<(String, String)> = Vec::new();
        let mut seen2: HashSet<String> = HashSet::new();

        for agent_id in &project.agents {
            let agent_instance = match agent::from_id(agent_id) {
                Some(a) => a,
                None => continue,
            };
            if !agent_instance.capabilities().instructions {
                continue;
            }
            let filename = agent_instance.project_file_name().to_string();
            if seen2.contains(&filename) {
                continue;
            }
            seen2.insert(filename.clone());

            let file_path = dir.join(&filename);
            if !file_path.exists() {
                continue;
            }
            // A refused file was already reported by the first pass.
            if let Ok(Some(raw)) = read_project_text(dir, &file_path) {
                let user_content = user_instruction_content(&raw);
                let snapshot =
                    crate::core::read_instruction_snapshot(project.directory.as_str(), &filename);
                // Sync never copies from an import placeholder, so it
                // cannot be out of step with the other files.
                if !crate::core::is_agents_md_import_placeholder(
                    project,
                    &filename,
                    &user_content,
                    snapshot.as_deref(),
                ) {
                    all_contents.push((filename, user_content));
                }
            }
        }

        // If there are 2+ files with different user content, they're inconsistent.
        if all_contents.len() > 1 {
            let first_content = &all_contents[0].1;
            let inconsistent: Vec<_> = all_contents
                .iter()
                .filter(|(_, c)| c.trim() != first_content.trim())
                .collect();

            if !inconsistent.is_empty() {
                // Flag all files as conflicted so the user can choose.
                file_user_contents = all_contents;
            }
        }
    }

    // Build conflict entries for each externally-modified file.
    for (filename, disk_user_content) in &file_user_contents {
        let agent_labels: Vec<String> = project
            .agents
            .iter()
            .filter_map(|aid| {
                agent::from_id(aid).and_then(|a| {
                    if a.project_file_name() == *filename {
                        Some(a.label().to_string())
                    } else {
                        None
                    }
                })
            })
            .collect();

        // The "Automatic content" is what Automatic last wrote to this file
        // (user-content portion only), read from the snapshot it saves on
        // every write.  If no snapshot exists Automatic has never written the
        // file, so we leave it empty — the UI will show a plain preview.
        let automatic_content =
            crate::core::read_instruction_snapshot(project.directory.as_str(), filename)
                .unwrap_or_default();

        conflicts.push(InstructionFileConflict {
            filename: filename.clone(),
            agent_labels,
            disk_content: disk_user_content.clone(),
            automatic_content,
        });
    }

    conflicts
}

/// Detect an unresolved legacy instruction file that still shadows the
/// current one in the vendor's own precedence order.
///
/// `sync::engine::migrate_legacy_instruction_file` runs at sync time and
/// auto-resolves most cases, but when both files carry different
/// non-empty user content it can't choose for the user — it leaves the
/// legacy file in place with only an stderr line. For a vendor where
/// `legacy_shadows_current` is true (Zed's `.rules`, Warp's `WARP.md`),
/// that stderr line is not enough: the vendor's own tool keeps reading the
/// legacy file, so whatever Automatic writes to `AGENTS.md` is invisible to
/// it until the user acts. This surfaces that as an instruction conflict
/// through the same channel [`collect_instruction_file_conflicts`] feeds,
/// so it reaches the UI on the very next drift check — including on every
/// check after that, for as long as the legacy file remains, which is
/// exactly the "still shadowing" signal this function looks for.
///
/// A legacy file [`read_project_text`] refuses is pushed to `unreadable`
/// under its agent's id.
fn collect_shadowing_legacy_instruction_conflicts(
    project: &Project,
    dir: &PathBuf,
    unreadable: &mut Vec<(String, DriftedFile)>,
) -> Vec<InstructionFileConflict> {
    let mut conflicts = Vec::new();

    for spec in super::engine::LEGACY_INSTRUCTION_MIGRATIONS {
        if !spec.legacy_shadows_current {
            continue;
        }
        if !project.agents.iter().any(|a| a == spec.agent_id) {
            continue;
        }

        // Not a file the vendor's tool can read (absent, dangling, a FIFO),
        // so it shadows nothing.
        let legacy_path = dir.join(spec.legacy);
        if !legacy_path.is_file() {
            continue;
        }
        let legacy_content = match read_project_text(dir, &legacy_path) {
            Ok(Some(raw)) => user_instruction_content(&raw),
            Ok(None) => continue,
            Err(reason) => {
                unreadable.push((
                    spec.agent_id.to_string(),
                    unreadable_entry(spec.legacy.to_string(), &reason),
                ));
                continue;
            }
        };
        if legacy_content.trim().is_empty() {
            continue;
        }
        // A refused current file is reported by the instruction-file check,
        // which covers this agent's `spec.current`.
        let current_content = match read_project_text(dir, &dir.join(spec.current)) {
            Ok(raw) => raw.map(|raw| user_instruction_content(&raw)).unwrap_or_default(),
            Err(_) => continue,
        };
        if legacy_content.trim() == current_content.trim() {
            // Nothing actually diverges — the legacy file just hasn't been
            // deleted yet (e.g. its removal failed and was logged), not a
            // content conflict the user needs to resolve.
            continue;
        }

        let agent_labels: Vec<String> = agent::from_id(spec.agent_id)
            .map(|a| vec![a.label().to_string()])
            .unwrap_or_default();

        conflicts.push(InstructionFileConflict {
            filename: spec.legacy.to_string(),
            agent_labels,
            // Reframed from every other conflict this struct represents:
            // `disk_content` is what the vendor's tool is actually reading
            // right now, and `automatic_content` is what Automatic is
            // managing in `spec.current` instead — the comparison a user
            // needs to understand why recent changes aren't taking effect,
            // not a "did I edit this myself" diff against a stored snapshot.
            disk_content: legacy_content,
            automatic_content: current_content,
        });
    }

    conflicts
}


/// `AUTOMATIC_PROJECT` values other than the project `id` that `mcp-serve`
/// resolves to this same project: its `local_key`, and its name when no
/// other project shares it. Agent configs written before projects had ids
/// name the project this way, and they still work.
fn equivalent_project_idents(project: &Project, summaries: &[ProjectSummary]) -> Vec<String> {
    let current = automatic_project_env_value(project);
    let name_is_shared = summaries.iter().any(|s| {
        s.name == project.name
            && s.local_key != project.local_key
            && (project.id.is_empty() || s.id != project.id)
    });
    let mut idents: Vec<String> = Vec::new();
    if !project.local_key.is_empty() {
        idents.push(project.local_key.clone());
    }
    if !name_is_shared && !project.name.is_empty() {
        idents.push(project.name.clone());
    }
    idents.retain(|ident| ident != current);
    idents.dedup();
    idents
}

/// Like [`collect_mcp_drift`], but a config that matches the expectation
/// built from any of `alternates` is not drift. The alternates differ from
/// `servers` only in the `AUTOMATIC_PROJECT` value, so a config that still
/// names its project by name or `local_key` is left alone until a sync
/// rewrites it for another reason.
fn collect_mcp_drift_accepting(
    agent_instance: &dyn agent::Agent,
    dir: &PathBuf,
    servers: &Map<String, Value>,
    alternates: &[Map<String, Value>],
    out: &mut Vec<DriftedFile>,
) {
    let mut drifted: Vec<DriftedFile> = Vec::new();
    collect_mcp_drift(agent_instance, dir, servers, &mut drifted);
    if !drifted.is_empty() {
        for alternate in alternates {
            let mut alternate_drift: Vec<DriftedFile> = Vec::new();
            collect_mcp_drift(agent_instance, dir, alternate, &mut alternate_drift);
            if alternate_drift.is_empty() {
                return;
            }
        }
    }
    out.append(&mut drifted);
}

/// Collect MCP config drift entries for one agent into `out`.
fn collect_mcp_drift(
    agent_instance: &dyn agent::Agent,
    dir: &PathBuf,
    servers: &Map<String, Value>,
    out: &mut Vec<DriftedFile>,
) {
    // Write the expected config to a temp dir, then compare file-by-file.
    // Each agent has its own format logic so we delegate rather than replicating it.
    let tmp = match tempfile::tempdir() {
        Ok(t) => t,
        Err(_) => return,
    };

    // Seed the files this agent merges into.  A merge writer handed an empty
    // tempdir drops every key the real file carries, which would surface as
    // drift the user can never clear by syncing.
    for input in agent_instance.mcp_merge_inputs(dir) {
        let Ok(relative) = input.strip_prefix(dir) else {
            continue;
        };
        if !input.is_file() {
            continue;
        }
        let content = match read_project_text(dir, &input) {
            Ok(Some(content)) => content,
            Ok(None) => continue,
            // Without the real file there is no expectation to compare.
            Err(reason) => {
                out.push(unreadable_entry(relative.display().to_string(), &reason));
                return;
            }
        };
        let seeded = tmp.path().join(relative);
        if let Some(parent) = seeded.parent() {
            if fs::create_dir_all(parent).is_err() {
                return;
            }
        }
        if fs::write(&seeded, content).is_err() {
            return;
        }
    }

    let prepared = agent::prepare_mcp_servers(agent_instance, servers, dir);
    if agent_instance
        .write_mcp_config(tmp.path(), &prepared)
        .is_err()
    {
        return;
    }

    let tmp_entries: Vec<_> = match fs::read_dir(tmp.path()) {
        Ok(e) => e.flatten().collect(),
        Err(_) => return,
    };

    for entry in &tmp_entries {
        let tmp_path = entry.path();
        if !tmp_path.is_file() {
            continue;
        }
        let filename = match tmp_path.file_name().and_then(|n| n.to_str()) {
            Some(f) => f.to_string(),
            None => continue,
        };
        let disk_path = dir.join(&filename);

        if !disk_path.exists() {
            out.push(DriftedFile {
                path: filename,
                reason: "missing".into(),
                expected: None,
                actual: None,
            });
            continue;
        }

        let expected = match fs::read_to_string(&tmp_path) {
            Ok(c) => c,
            Err(_) => continue,
        };
        let actual = match read_project_text(dir, &disk_path) {
            Ok(Some(c)) => c,
            Ok(None) => {
                out.push(DriftedFile {
                    path: filename,
                    reason: "missing".into(),
                    expected: None,
                    actual: None,
                });
                continue;
            }
            Err(reason) => {
                out.push(unreadable_entry(filename, &reason));
                continue;
            }
        };
        if expected != actual {
            out.push(DriftedFile {
                path: filename,
                reason: "modified".into(),
                expected: Some(expected),
                actual: Some(actual),
            });
        }
    }
}

/// Collect skill drift entries for one agent into `out`.
fn collect_skills_drift(
    agent_instance: &dyn agent::Agent,
    dir: &PathBuf,
    skill_contents: &[(String, String)],
    selected_names: &[String],
    local_skill_names: &[String],
    out: &mut Vec<DriftedFile>,
) {
    let tmp = match tempfile::tempdir() {
        Ok(t) => t,
        Err(_) => return,
    };

    if agent_instance
        .sync_skills(
            tmp.path(),
            skill_contents,
            selected_names,
            local_skill_names,
        )
        .is_err()
    {
        return;
    }

    for skill_dir in agent_instance.skill_dirs(dir) {
        let relative = match skill_dir.strip_prefix(dir) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let tmp_skill_dir = tmp.path().join(relative);

        // Check each skill that *should* be present
        if tmp_skill_dir.exists() {
            if let Ok(entries) = fs::read_dir(&tmp_skill_dir) {
                for entry in entries.flatten() {
                    let tmp_skill_path = entry.path();
                    if !tmp_skill_path.is_dir() {
                        continue;
                    }
                    let skill_name = match tmp_skill_path.file_name().and_then(|n| n.to_str()) {
                        Some(n) => n.to_string(),
                        None => continue,
                    };
                    // Local skills are user-managed — Automatic does not own them
                    // and must never flag them as drifted.
                    if local_skill_names.contains(&skill_name) {
                        continue;
                    }
                    let tmp_file = tmp_skill_path.join("SKILL.md");
                    let disk_file = skill_dir.join(&skill_name).join("SKILL.md");
                    let rel_path = format!("{}/{}/SKILL.md", relative.display(), skill_name);

                    // The bundled `automatic` skill is reported like any other
                    // skill. A drift check only reports and never repairs, and
                    // startup re-syncs every project right after an upgrade
                    // reinstalls it, so there is no upgrade window to hide.

                    if !disk_file.exists() {
                        out.push(DriftedFile {
                            path: rel_path,
                            reason: "missing".into(),
                            expected: None,
                            actual: None,
                        });
                        continue;
                    }

                    let expected = match fs::read_to_string(&tmp_file) {
                        Ok(c) => c,
                        Err(_) => continue,
                    };
                    let actual = match read_project_text(dir, &disk_file) {
                        Ok(Some(c)) => c,
                        Ok(None) => {
                            out.push(DriftedFile {
                                path: rel_path,
                                reason: "missing".into(),
                                expected: None,
                                actual: None,
                            });
                            continue;
                        }
                        Err(reason) => {
                            out.push(unreadable_entry(rel_path, &reason));
                            continue;
                        }
                    };
                    if expected != actual {
                        out.push(DriftedFile {
                            path: rel_path,
                            reason: "modified".into(),
                            expected: Some(expected),
                            actual: Some(actual),
                        });
                    }
                }
            }
        }

        // Check for stale skill dirs that should have been removed
        if skill_dir.exists() {
            let selected: HashSet<&str> = selected_names.iter().map(|s| s.as_str()).collect();
            let preserved: HashSet<&str> = local_skill_names.iter().map(|s| s.as_str()).collect();

            if let Ok(disk_entries) = fs::read_dir(&skill_dir) {
                for disk_entry in disk_entries.flatten() {
                    let disk_path = disk_entry.path();
                    if !disk_path.is_dir() {
                        continue;
                    }
                    if let Some(name) = disk_path.file_name().and_then(|n| n.to_str()) {
                        if crate::core::is_valid_name(name)
                            && !selected.contains(name)
                            && !preserved.contains(name)
                        {
                            // Read the on-disk SKILL.md so the UI can preview
                            // what the user is adopting or removing.
                            let skill_md = disk_path.join("SKILL.md");
                            let actual = preview_text(dir, &skill_md);

                            out.push(DriftedFile {
                                path: format!("{}/{}", relative.display(), name),
                                reason: "stale".into(),
                                expected: None,
                                actual,
                            });
                        }
                    }
                }
            }
        }
    }
}

/// Collect command drift entries for one agent into `out`.
///
/// Writes the expected on-disk command files (both the project-local hub at
/// `.agents/commands/` and the per-agent dir) into a tempdir using the same
/// helpers the sync engine uses, then compares each tempdir file with its
/// real counterpart in the project directory. Missing, modified, unreadable
/// and stale managed files are all reported.
fn collect_commands_drift(
    agent_instance: &dyn agent::Agent,
    dir: &PathBuf,
    workspace_command_contents: &[(String, String)],
    custom_commands: &[crate::core::CustomCommand],
    skip_custom_names: &HashSet<String>,
    out: &mut Vec<DriftedFile>,
) {
    let agent_commands_dir = match agent_instance.commands_dir(dir) {
        Some(d) => d,
        None => return,
    };

    let relative = match agent_commands_dir.strip_prefix(dir) {
        Ok(r) => r.to_path_buf(),
        Err(_) => return,
    };

    let tmp = match tempfile::tempdir() {
        Ok(t) => t,
        Err(_) => return,
    };

    // Mirror the engine's two-step write: first the canonical hub at
    // `<tmp>/.agents/commands/`, then the per-agent directory (which either
    // symlinks back to the hub for `.md` agents, or copies the converted
    // content for non-`.md` agents).
    let tmp_hub = tmp.path().join(".agents").join("commands");
    if agent::copy_commands_to_project(
        tmp.path(),
        &tmp_hub,
        workspace_command_contents,
        custom_commands,
        &std::collections::HashSet::new(),
    )
    .is_err()
    {
        return;
    }

    let tmp_agent_dir = tmp.path().join(&relative);
    let sync_result = if agent_instance.commands_file_ext() == "md" {
        agent::symlink_commands_from_project(
            tmp.path(),
            &tmp_agent_dir,
            &tmp_hub,
            workspace_command_contents,
            custom_commands,
            agent_instance,
        )
    } else {
        agent::sync_commands_to_dir(
            tmp.path(),
            &tmp_agent_dir,
            workspace_command_contents,
            custom_commands,
            agent_instance,
            &std::collections::HashSet::new(),
        )
    };
    if sync_result.is_err() {
        return;
    }

    // Compare expected (tempdir) with actual (project dir).
    let mut expected_names: HashSet<String> = HashSet::new();
    if let Ok(tmp_entries) = fs::read_dir(&tmp_agent_dir) {
        for entry in tmp_entries.flatten() {
            let tmp_path = entry.path();
            let file_name = match tmp_path.file_name().and_then(|n| n.to_str()) {
                Some(n) => n.to_string(),
                None => continue,
            };
            expected_names.insert(file_name.clone());

            // `fs::read_to_string` follows symlinks, so symlinked entries
            // resolve to the hub file we just wrote.
            let expected = match fs::read_to_string(&tmp_path) {
                Ok(c) => c,
                Err(_) => continue,
            };
            let disk_path = agent_commands_dir.join(&file_name);
            let rel_path = format!("{}/{}", relative.display(), file_name);

            if !disk_path.exists() {
                out.push(DriftedFile {
                    path: rel_path,
                    reason: "missing".into(),
                    expected: Some(expected),
                    actual: None,
                });
                continue;
            }

            match read_project_text(dir, &disk_path) {
                Ok(None) => {
                    out.push(DriftedFile {
                        path: rel_path,
                        reason: "missing".into(),
                        expected: Some(expected),
                        actual: None,
                    });
                }
                Ok(Some(actual)) => {
                    if actual != expected {
                        // Conflicting custom commands surface via custom_conflicts.
                        let stem = file_name
                            .strip_suffix(".prompt.md")
                            .or_else(|| file_name.strip_suffix(".md"))
                            .or_else(|| file_name.strip_suffix(".toml"))
                            .unwrap_or(file_name.as_str());
                        if skip_custom_names.contains(stem) {
                            continue;
                        }
                        out.push(DriftedFile {
                            path: rel_path,
                            reason: "modified".into(),
                            expected: Some(expected),
                            actual: Some(actual),
                        });
                    }
                }
                Err(reason) => {
                    out.push(DriftedFile {
                        expected: Some(expected),
                        ..unreadable_entry(rel_path, &reason)
                    });
                }
            }
        }
    }

    // Stale: managed files on disk that aren't in the expected set.
    if agent_commands_dir.exists() {
        if let Ok(disk_entries) = fs::read_dir(&agent_commands_dir) {
            for disk_entry in disk_entries.flatten() {
                let disk_path = disk_entry.path();
                let file_name = match disk_path.file_name().and_then(|n| n.to_str()) {
                    Some(n) => n.to_string(),
                    None => continue,
                };
                if expected_names.contains(&file_name) || disk_path.is_dir() {
                    continue;
                }
                let Some(actual) = stale_candidate_text(dir, &disk_path) else {
                    continue;
                };
                if !agent::is_managed_command_content(&disk_path, &actual) {
                    continue;
                }
                let reason = if agent::command_file_is_refused(dir, &disk_path) {
                    "refused"
                } else {
                    "stale"
                };
                out.push(DriftedFile {
                    path: format!("{}/{}", relative.display(), file_name),
                    reason: reason.into(),
                    expected: None,
                    actual: Some(actual),
                });
            }
        }
    }
}

/// Collect agent drift entries for one agent into `out`.
/// Handles both custom_agents (inline, project-scoped) and user_agents
/// (workspace-scoped from ~/.automatic/agents/).
fn collect_agents_drift(
    agent_instance: &dyn agent::Agent,
    dir: &PathBuf,
    custom_agents: &[crate::core::CustomAgent],
    user_agent_names: &[String],
    skip_custom_names: &HashSet<String>,
    out: &mut Vec<DriftedFile>,
) {
    let agents_dir = match agent_instance.agents_dir(dir) {
        Some(d) => d,
        None => return,
    };

    // Full filenames, not bare machine names — see the matching fix in
    // `sync::helpers::sync_user_agents` and `Agent::agent_file_name`'s doc
    // comment. `Path::extension` only ever returns the last dot-segment, so
    // a compound extension (Copilot's `{name}.agent.md`) makes machine-name
    // recovery via `file_stem()` lossy; comparing whole filenames sidesteps
    // the problem instead of trying to invert a lossy transform.
    let mut expected_file_names: std::collections::HashSet<String> =
        std::collections::HashSet::new();

    // Add custom agent filenames. An invalid name is skipped here: load
    // refuses it and sync fails on it, so it has no file to compare.
    for agent in custom_agents {
        let Ok(machine_name) = crate::core::custom_agent_machine_name(agent) else {
            continue;
        };
        if agent_instance.agent_content_refusal(&agent.content).is_some() {
            continue;
        }
        expected_file_names.insert(agent_instance.agent_file_name(&machine_name));
    }

    // Sync does not write a library agent that shares a custom one's name.
    let custom_machine_names: Vec<String> = custom_agents
        .iter()
        .filter_map(|agent| crate::core::custom_agent_machine_name(agent).ok())
        .collect();

    // Add user agent filenames (from workspace registry)
    for name in user_agent_names {
        if let Ok(content) = crate::core::read_subagent(name) {
            if let Ok(agent) = serde_json::from_str::<crate::core::Subagent>(&content) {
                let Ok(machine_name) =
                    crate::core::agent_machine_name("Sub-agent", &agent.content, name)
                else {
                    continue;
                };
                if super::helpers::custom_agent_takes_name(&custom_machine_names, &machine_name) {
                    continue;
                }
                if agent_instance.agent_content_refusal(&agent.content).is_some() {
                    continue;
                }
                expected_file_names.insert(agent_instance.agent_file_name(&machine_name));
            }
        }
    }

    // Check for missing/modified custom agent files (skip conflicting — those
    // surface as custom_conflicts instead).
    for agent in custom_agents {
        if skip_custom_names.contains(&agent.name) {
            continue;
        }
        let Ok(machine_name) = crate::core::custom_agent_machine_name(agent) else {
            continue;
        };
        if agent_instance.agent_content_refusal(&agent.content).is_some() {
            continue;
        }
        let converted_content = agent_instance.convert_agent_content(&agent.content, &machine_name);
        let agent_path = agents_dir.join(agent_instance.agent_file_name(&machine_name));

        if !agent_path.exists() {
            let relative = agent_path.strip_prefix(dir).unwrap_or(&agent_path);
            out.push(DriftedFile {
                path: relative.display().to_string(),
                reason: "missing".into(),
                expected: Some(converted_content),
                actual: None,
            });
        } else {
            push_agent_file_drift(dir, &agent_path, converted_content, out);
        }
    }

    // Check for missing/modified user agent files
    for name in user_agent_names {
        if let Ok(content) = crate::core::read_subagent(name) {
            if let Ok(agent) = serde_json::from_str::<crate::core::Subagent>(&content) {
                let Ok(machine_name) =
                    crate::core::agent_machine_name("Sub-agent", &agent.content, name)
                else {
                    continue;
                };
                if super::helpers::custom_agent_takes_name(&custom_machine_names, &machine_name) {
                    continue;
                }
                if agent_instance.agent_content_refusal(&agent.content).is_some() {
                    continue;
                }
                let converted_content =
                    agent_instance.convert_agent_content(&agent.content, &machine_name);
                let agent_path = agents_dir.join(agent_instance.agent_file_name(&machine_name));

                if !agent_path.exists() {
                    let relative = agent_path.strip_prefix(dir).unwrap_or(&agent_path);
                    out.push(DriftedFile {
                        path: relative.display().to_string(),
                        reason: "missing".into(),
                        expected: Some(converted_content),
                        actual: None,
                    });
                } else {
                    push_agent_file_drift(dir, &agent_path, converted_content, out);
                }
            }
        }
    }

    // Check for stale *managed* agent files: not in the expected set, and
    // carrying the automatic-managed marker. A file without the marker is
    // left alone unconditionally — it may be something the user placed in
    // this directory by hand, and without the marker there is no way to
    // tell it apart from a stale Automatic file.
    if agents_dir.exists() {
        if let Ok(entries) = fs::read_dir(&agents_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                if expected_file_names.contains(file_name) {
                    continue;
                }
                let Some(actual) = stale_candidate_text(dir, &path) else {
                    continue;
                };
                if !agent::is_managed_agent_content(&path, &actual) {
                    continue;
                }
                let relative = path.strip_prefix(dir).unwrap_or(&path);
                let reason = if agent_file_is_refused(dir, agent_instance, &path) {
                    "refused"
                } else {
                    "stale"
                };
                out.push(DriftedFile {
                    path: relative.display().to_string(),
                    reason: reason.into(),
                    expected: None,
                    actual: Some(actual),
                });
            }
        }
    }
}

/// Compare one expected agent file on disk with `expected`, pushing a
/// "modified" or "unreadable" entry.  The caller has checked it exists.
fn push_agent_file_drift(dir: &Path, agent_path: &Path, expected: String, out: &mut Vec<DriftedFile>) {
    let relative = agent_path.strip_prefix(dir).unwrap_or(agent_path).display().to_string();
    match read_project_text(dir, agent_path) {
        Ok(Some(disk_content)) if disk_content != expected => out.push(DriftedFile {
            path: relative,
            reason: "modified".into(),
            expected: Some(expected),
            actual: Some(disk_content),
        }),
        // Deleted since the caller's existence check.
        Ok(_) => {}
        Err(reason) => out.push(unreadable_entry(relative, &reason)),
    }
}

/// The text of a file that may be a stale managed file, or `None` when it
/// cannot be one.  Automatic only ever writes regular files (or links inside
/// the project), so a file [`read_project_text`] refuses is not Automatic's
/// and is left out of the stale scan rather than reported as an entry the
/// user could never clear by syncing.
///
/// A small regular file refused only for its location is a user's own link
/// (`foo.md -> ~/dotfiles/foo.md` is common), so it is skipped quietly
/// instead of logging on every drift tick.  Other refusals are logged.
fn stale_candidate_text(dir: &Path, path: &Path) -> Option<String> {
    match read_project_text(dir, path) {
        Ok(text) => text,
        Err(reason) => {
            let users_own_link = fs::metadata(path)
                .is_ok_and(|m| m.is_file() && m.len() <= MAX_PROJECT_READ_BYTES);
            if !users_own_link {
                eprintln!("[automatic] drift: skipping stale check: {reason}");
            }
            None
        }
    }
}

/// The text of a stale entry's file, for the UI preview.  The entry is
/// reported either way, so a refused file only loses its preview; the
/// reason is logged.
fn preview_text(dir: &Path, path: &Path) -> Option<String> {
    read_project_text(dir, path).unwrap_or_else(|reason| {
        eprintln!("[automatic] drift: no preview: {reason}");
        None
    })
}

/// Collect hook drift entries for one agent into `out`. Two flavours, driven
/// by [`agent::Agent::hook_config_target`]:
///
/// - **Owned files** (Codex, Copilot, Droid): [`collect_owned_hooks_drift`]
///   does a whole-file byte compare, the same trick [`collect_mcp_drift`]
///   uses — but against the exact known path rather than a top-level
///   directory scan, since every hook config file lives nested and that scan
///   would see nothing.
/// - **Merge files** (Claude Code, Gemini CLI): [`collect_merged_hooks_drift`]
///   compares only the tagged-managed subset, so an unrelated edit elsewhere
///   in the shared settings file (model, permissions, …) never reads as hook
///   drift.
///
/// `None` from `hook_config_target` — no hooks capability, or Cursor's
/// sidecar-manifest mechanism, which neither flavour fits — means no
/// entries are collected here.
fn collect_hooks_drift(
    agent_instance: &dyn agent::Agent,
    dir: &PathBuf,
    hooks_for_agent: &[crate::core::Hook],
    out: &mut Vec<DriftedFile>,
) {
    match agent_instance.hook_config_target(dir) {
        Some(agent::HookConfigTarget::Owned { path }) => {
            collect_owned_hooks_drift(agent_instance, dir, &path, hooks_for_agent, out);
        }
        Some(agent::HookConfigTarget::Merged { path, key }) => {
            collect_merged_hooks_drift(agent_instance, dir, &path, key, hooks_for_agent, out);
        }
        None => {}
    }
}

fn relative_path_string(dir: &PathBuf, path: &PathBuf) -> String {
    path.strip_prefix(dir).unwrap_or(path).display().to_string()
}

/// Whole-file compare for an owned hooks file. Unlike every other collector
/// in this module, the expected state when there are no hooks is that the
/// file does not exist at all — `write_owned_hooks_file` deletes it rather
/// than leaving an empty shell — so an on-disk file with zero configured
/// hooks is itself drift ("stale"), not silently ignored.
fn collect_owned_hooks_drift(
    agent_instance: &dyn agent::Agent,
    dir: &PathBuf,
    expected_path: &PathBuf,
    hooks_for_agent: &[crate::core::Hook],
    out: &mut Vec<DriftedFile>,
) {
    let filename = relative_path_string(dir, expected_path);

    if hooks_for_agent.is_empty() {
        if expected_path.exists() {
            let actual = preview_text(dir, expected_path);
            out.push(DriftedFile {
                path: filename,
                reason: "stale".into(),
                expected: None,
                actual,
            });
        }
        return;
    }

    let tmp = match tempfile::tempdir() {
        Ok(t) => t,
        Err(_) => return,
    };
    if agent_instance
        .sync_hooks(tmp.path(), hooks_for_agent)
        .is_err()
    {
        return;
    }

    if !expected_path.exists() {
        out.push(DriftedFile {
            path: filename,
            reason: "missing".into(),
            expected: None,
            actual: None,
        });
        return;
    }

    let Ok(relative) = expected_path.strip_prefix(dir) else {
        return;
    };
    let tmp_path = tmp.path().join(relative);
    let Ok(expected) = fs::read_to_string(&tmp_path) else {
        return;
    };
    let actual = match read_project_text(dir, expected_path) {
        Ok(Some(c)) => c,
        Ok(None) => {
            out.push(DriftedFile {
                path: filename,
                reason: "missing".into(),
                expected: None,
                actual: None,
            });
            return;
        }
        Err(reason) => {
            out.push(unreadable_entry(filename, &reason));
            return;
        }
    };
    if expected != actual {
        out.push(DriftedFile {
            path: filename,
            reason: "modified".into(),
            expected: Some(expected),
            actual: Some(actual),
        });
    }
}

/// Subset compare for a merge-flavour hooks file. The expected subset is
/// computed by running the real `sync_hooks` against an *unseeded* tempdir:
/// since only the tagged-managed handlers are ever compared, there is
/// nothing else worth carrying over from the real file for this
/// computation, and the merge writer's own strip-then-merge behaviour
/// already isolates Automatic's handlers correctly on its own.
fn collect_merged_hooks_drift(
    agent_instance: &dyn agent::Agent,
    dir: &PathBuf,
    settings_path: &PathBuf,
    settings_key: &str,
    hooks_for_agent: &[crate::core::Hook],
    out: &mut Vec<DriftedFile>,
) {
    let filename = relative_path_string(dir, settings_path);

    let tmp = match tempfile::tempdir() {
        Ok(t) => t,
        Err(_) => return,
    };
    if agent_instance
        .sync_hooks(tmp.path(), hooks_for_agent)
        .is_err()
    {
        return;
    }
    let Ok(relative) = settings_path.strip_prefix(dir) else {
        return;
    };
    let tmp_path = tmp.path().join(relative);

    let actual_raw = match read_project_text(dir, settings_path) {
        Ok(raw) => raw,
        Err(reason) => {
            out.push(unreadable_entry(filename, &reason));
            return;
        }
    };
    let expected_subset = fs::read_to_string(&tmp_path)
        .map(|raw| managed_hook_subset(&raw, settings_key))
        .unwrap_or_default();
    let actual_subset = actual_raw
        .map(|raw| managed_hook_subset(&raw, settings_key))
        .unwrap_or_default();

    if expected_subset != actual_subset {
        out.push(DriftedFile {
            path: filename,
            reason: "modified".into(),
            expected: Some(pretty_hook_subset(&expected_subset)),
            actual: Some(pretty_hook_subset(&actual_subset)),
        });
    }
}

/// Extract the tagged-managed handlers under `key` from the settings JSON in
/// `raw`, as a normalised map. Unparseable settings yield an empty map —
/// drift detection is read-only and best-effort, matching every other
/// collector in this file, and an unparseable settings file is the merge
/// writer's problem to surface as a sync error, not this one's.
fn managed_hook_subset(raw: &str, key: &str) -> Map<String, Value> {
    let Ok(Value::Object(root)) = serde_json::from_str::<Value>(raw) else {
        return Map::new();
    };
    let Some(Value::Object(hooks_obj)) = root.get(key).cloned() else {
        return Map::new();
    };
    agent::extract_managed_hook_handlers(&hooks_obj)
}

fn pretty_hook_subset(subset: &Map<String, Value>) -> String {
    serde_json::to_string_pretty(subset).unwrap_or_default()
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{Agent, ClaudeCode, CodexCli, Cursor, GeminiCli};
    use serde_json::Map;
    use std::fs;
    use std::path::Path;
    use tempfile::tempdir;

    /// After `sync_skills` writes skills into a temp project dir, `collect_skills_drift`
    /// must report no drift for the same agent and the same skill list.
    ///
    /// Regression test for the "SKILL.md missing after sync" bug where drift
    /// detection reported files as missing immediately after a successful sync.
    #[test]
    fn no_drift_after_sync_skills() {
        let project_dir = tempdir().unwrap();
        let skill_contents: Vec<(String, String)> = vec![(
            "automatic".to_string(),
            "# Automatic skill content\n".to_string(),
        )];
        let selected_names = vec!["automatic".to_string()];
        let local_names: Vec<String> = vec![];

        // Sync skills to the project dir (same path as engine.rs Step 2 for Claude Code)
        ClaudeCode
            .sync_skills(
                project_dir.path(),
                &skill_contents,
                &selected_names,
                &local_names,
            )
            .expect("sync_skills should succeed");

        // Drift check: must report zero drifted files
        let mut files: Vec<DriftedFile> = Vec::new();
        collect_skills_drift(
            &ClaudeCode,
            &project_dir.path().to_path_buf(),
            &skill_contents,
            &selected_names,
            &local_names,
            &mut files,
        );

        assert!(
            files.is_empty(),
            "Expected no drift after sync, got: {:?}",
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    /// A drift check reports a missing or edited bundled `automatic` skill
    /// and writes nothing into the project.
    #[test]
    fn automatic_skill_drift_is_reported_not_repaired() {
        let project_dir = tempdir().unwrap();
        let name = crate::core::AUTOMATIC_SKILL_NAME.to_string();
        let skill_contents = vec![(
            name.clone(),
            "# Automatic skill content\n".to_string(),
        )];
        let selected = vec![name.clone()];
        let root = project_dir.path().to_path_buf();

        let mut missing: Vec<DriftedFile> = Vec::new();
        collect_skills_drift(
            &ClaudeCode,
            &root,
            &skill_contents,
            &selected,
            &[],
            &mut missing,
        );
        assert!(
            missing.iter().any(|f| f.reason == "missing" && f.path.contains(&name)),
            "a missing automatic skill is reported, got: {:?}",
            missing
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
        for skill_dir in ClaudeCode.skill_dirs(&root) {
            assert!(
                !skill_dir.join(&name).exists(),
                "the drift check must not write {}",
                skill_dir.display()
            );
        }

        ClaudeCode
            .sync_skills(project_dir.path(), &skill_contents, &selected, &[])
            .expect("sync_skills should succeed");
        let edited = "# Edited by hand\n";
        let mut edited_paths = Vec::new();
        for skill_dir in ClaudeCode.skill_dirs(&root) {
            let file = skill_dir.join(&name).join("SKILL.md");
            if file.is_file() {
                fs::write(&file, edited).unwrap();
                edited_paths.push(file);
            }
        }
        assert!(!edited_paths.is_empty(), "sync wrote the skill");

        let mut modified: Vec<DriftedFile> = Vec::new();
        collect_skills_drift(
            &ClaudeCode,
            &root,
            &skill_contents,
            &selected,
            &[],
            &mut modified,
        );
        assert!(
            modified.iter().any(|f| f.reason == "modified" && f.path.contains(&name)),
            "an edited automatic skill is reported, got: {:?}",
            modified
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
        for file in edited_paths {
            assert_eq!(fs::read_to_string(&file).unwrap(), edited, "the edit is left alone");
        }
    }

    /// Lay out a project the way the sync engine leaves one: the canonical
    /// `.agents/skills/` hub holds real directories, and each agent skill
    /// directory holds either a symlink back to the hub (`sync_mode`
    /// `"symlink"`) or its own copy (`sync_mode` `"copy"`).
    ///
    /// The shape is built here rather than by calling
    /// `symlink_skills_from_project` because that helper reads the real
    /// `~/.automatic*/settings.json` to choose a mode, which would make the
    /// outcome depend on the machine the test runs on.
    fn lay_out_synced_skill(
        root: &Path,
        agent_skills_dir: &Path,
        name: &str,
        content: &str,
        symlink: bool,
    ) {
        let hub = root.join(".agents").join("skills").join(name);
        fs::create_dir_all(&hub).unwrap();
        fs::write(hub.join("SKILL.md"), content).unwrap();

        if agent_skills_dir == root.join(".agents").join("skills") {
            return;
        }

        fs::create_dir_all(agent_skills_dir).unwrap();
        let link = agent_skills_dir.join(name);
        if symlink {
            #[cfg(unix)]
            std::os::unix::fs::symlink(&hub, &link).unwrap();
            #[cfg(windows)]
            std::os::windows::fs::symlink_dir(&hub, &link).unwrap();
        } else {
            fs::create_dir_all(&link).unwrap();
            fs::write(link.join("SKILL.md"), content).unwrap();
        }
    }

    fn assert_junie_drift_is_quiet(symlink: bool) {
        use crate::agent::Junie;

        let project_dir = tempdir().unwrap();
        let root = project_dir.path();
        let name = "drift-fixture-skill";
        let content = "# Fixture skill\n";

        for skills_dir in Junie.skill_dirs(root) {
            lay_out_synced_skill(root, &skills_dir, name, content, symlink);
        }

        let skill_contents = vec![(name.to_string(), content.to_string())];
        let selected = vec![name.to_string()];

        let mut files: Vec<DriftedFile> = Vec::new();
        collect_skills_drift(
            &Junie,
            &root.to_path_buf(),
            &skill_contents,
            &selected,
            &[],
            &mut files,
        );

        assert!(
            files.is_empty(),
            "Junie drift must be quiet in {} mode, got: {:?}",
            if symlink { "symlink" } else { "copy" },
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    /// `.junie/skills` entered drift detection when `sync_skills` started
    /// deriving its targets from `skill_dirs()`.  Both sync modes must stay
    /// quiet, because a false positive here lights up every Junie project on
    /// the first run after release.
    #[test]
    fn junie_skill_dirs_are_quiet_after_a_symlink_mode_sync() {
        assert_junie_drift_is_quiet(true);
    }

    #[test]
    fn junie_skill_dirs_are_quiet_after_a_copy_mode_sync() {
        assert_junie_drift_is_quiet(false);
    }

    /// A skill missing from `.junie/skills` must now be reported.  Before
    /// `sync_skills` looped every `skill_dirs()` entry, the tempdir never
    /// contained `.junie/skills` and this drift was invisible.
    #[test]
    fn a_skill_missing_from_the_junie_directory_is_reported() {
        use crate::agent::Junie;

        let project_dir = tempdir().unwrap();
        let root = project_dir.path();
        let name = "drift-fixture-skill";
        let content = "# Fixture skill\n";

        let hub = root.join(".agents").join("skills").join(name);
        fs::create_dir_all(&hub).unwrap();
        fs::write(hub.join("SKILL.md"), content).unwrap();
        fs::create_dir_all(root.join(".junie").join("skills")).unwrap();

        let mut files: Vec<DriftedFile> = Vec::new();
        collect_skills_drift(
            &Junie,
            &root.to_path_buf(),
            &[(name.to_string(), content.to_string())],
            &[name.to_string()],
            &[],
            &mut files,
        );

        assert!(
            files
                .iter()
                .any(|f| f.reason == "missing" && f.path.starts_with(".junie/skills/")),
            "expected a missing entry under .junie/skills, got: {:?}",
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    /// `opencode.json` is the user's own project config — `model`,
    /// `permission`, `instructions` and `agent` sit alongside `mcp`.  Since
    /// `write_mcp_config` merges rather than rebuilds, drift must seed the
    /// tempdir from the real file first.  Without that seeding the expected
    /// config would be missing every user key, and every OpenCode project would
    /// show drift that no amount of syncing could clear.
    #[test]
    fn opencode_drift_is_quiet_when_the_user_has_their_own_keys() {
        use crate::agent::OpenCode;

        let project_dir = tempdir().unwrap();
        let config = project_dir.path().join("opencode.json");
        fs::write(
            &config,
            "{\n  \"model\": \"anthropic/claude-opus-4\",\n  \"permission\": {}\n}\n",
        )
        .unwrap();

        let mut servers = Map::new();
        servers.insert(
            "linear".to_string(),
            serde_json::json!({ "type": "http", "url": "https://mcp.linear.app/mcp" }),
        );

        // Sync, exactly as `sync_agent_configs_step` does.
        let prepared = agent::prepare_mcp_servers(&OpenCode, &servers, project_dir.path());
        OpenCode
            .write_mcp_config(project_dir.path(), &prepared)
            .expect("write_mcp_config should succeed");

        let on_disk = fs::read_to_string(&config).unwrap();
        assert!(
            on_disk.contains("anthropic/claude-opus-4"),
            "the user's model choice must survive a sync:\n{on_disk}"
        );

        let mut files: Vec<DriftedFile> = Vec::new();
        collect_mcp_drift(
            &OpenCode,
            &project_dir.path().to_path_buf(),
            &servers,
            &mut files,
        );

        assert!(
            files.is_empty(),
            "Expected no MCP drift after sync, got: {:?}",
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    /// Seeding must not hide real drift: a hand-edit inside the `mcp` key that
    /// Automatic owns still has to be reported.
    #[test]
    fn opencode_drift_still_reports_a_hand_edited_mcp_block() {
        use crate::agent::OpenCode;

        let project_dir = tempdir().unwrap();
        let config = project_dir.path().join("opencode.json");
        fs::write(
            &config,
            "{\n  \"model\": \"anthropic/claude-opus-4\",\n  \
             \"mcp\": { \"linear\": { \"type\": \"remote\", \"url\": \"https://wrong.example\" } }\n}\n",
        )
        .unwrap();

        let mut servers = Map::new();
        servers.insert(
            "linear".to_string(),
            serde_json::json!({ "type": "http", "url": "https://mcp.linear.app/mcp" }),
        );

        let mut files: Vec<DriftedFile> = Vec::new();
        collect_mcp_drift(
            &OpenCode,
            &project_dir.path().to_path_buf(),
            &servers,
            &mut files,
        );

        assert!(
            files
                .iter()
                .any(|f| f.path == "opencode.json" && f.reason == "modified"),
            "a hand-edited mcp block must still drift, got: {:?}",
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    /// A local server's `cwd` must be written and read back the same way, so
    /// a synced OpenCode or Kilo project shows no drift.  Before VEL-483 the
    /// writer dropped `cwd`.
    ///
    /// Kilo is seeded with a root `kilo.json`, because `collect_mcp_drift`
    /// does not look inside `.kilo/`.
    #[test]
    fn opencode_dialect_drift_is_quiet_for_a_local_server_with_cwd() {
        use crate::agent::{KiloCode, OpenCode};

        let mut servers = Map::new();
        servers.insert(
            "local-tool".to_string(),
            serde_json::json!({
                "type": "stdio",
                "command": "node",
                "args": ["server.js"],
                "cwd": "./tools/mcp"
            }),
        );

        let opencode: &dyn agent::Agent = &OpenCode;
        let kilo: &dyn agent::Agent = &KiloCode;
        for agent_instance in [opencode, kilo] {
            let project_dir = tempdir().unwrap();
            if agent_instance.id() == KiloCode.id() {
                fs::write(project_dir.path().join("kilo.json"), "{}\n").unwrap();
            }
            let prepared = agent::prepare_mcp_servers(agent_instance, &servers, project_dir.path());
            let written = agent_instance
                .write_mcp_config(project_dir.path(), &prepared)
                .expect("write_mcp_config should succeed");
            let on_disk = fs::read_to_string(&written).unwrap();
            assert!(
                on_disk.contains("\"cwd\": \"./tools/mcp\""),
                "{}: cwd must be written:\n{on_disk}",
                agent_instance.id()
            );

            let mut files: Vec<DriftedFile> = Vec::new();
            collect_mcp_drift(
                agent_instance,
                &project_dir.path().to_path_buf(),
                &servers,
                &mut files,
            );
            assert!(
                files.is_empty(),
                "{}: expected no MCP drift after sync, got: {:?}",
                agent_instance.id(),
                files
                    .iter()
                    .map(|f| format!("{} ({})", f.path, f.reason))
                    .collect::<Vec<_>>()
            );
        }
    }

    /// A hand-edited `cwd` is a real change and must still drift.
    #[test]
    fn opencode_dialect_drift_reports_a_changed_cwd() {
        use crate::agent::OpenCode;

        let mut servers = Map::new();
        servers.insert(
            "local-tool".to_string(),
            serde_json::json!({ "type": "stdio", "command": "node", "cwd": "./tools/mcp" }),
        );

        let project_dir = tempdir().unwrap();
        let prepared = agent::prepare_mcp_servers(&OpenCode, &servers, project_dir.path());
        let written = OpenCode
            .write_mcp_config(project_dir.path(), &prepared)
            .expect("write_mcp_config should succeed");
        let on_disk = fs::read_to_string(&written).unwrap();
        fs::write(&written, on_disk.replace("./tools/mcp", "./elsewhere")).unwrap();

        let mut files: Vec<DriftedFile> = Vec::new();
        collect_mcp_drift(
            &OpenCode,
            &project_dir.path().to_path_buf(),
            &servers,
            &mut files,
        );
        assert!(
            files.iter().any(|f| f.reason == "modified"),
            "a changed cwd must drift, got: {:?}",
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    fn pi_family_project(agent_id: &str, dir: &Path, content: &str) -> Project {
        Project {
            name: "pi-family".to_string(),
            directory: dir.display().to_string(),
            agents: vec![agent_id.to_string()],
            custom_agents: Some(vec![crate::core::CustomAgent {
                name: "planner".to_string(),
                content: content.to_string(),
            }]),
            ..Default::default()
        }
    }

    const NARROWED: &str =
        "---\nname: planner\ndescription: d\ntools: Read, Bash(git:*)\nmodel: sonnet\n---\nPlan.\n";
    const REFUSED: &str =
        "---\nname: planner\ndescription: d\ndisallowedTools: Bash\n---\nPlan.\n";

    fn agent_drift_paths(project: &Project) -> Vec<String> {
        let mut files = Vec::new();
        let agent_instance = agent::from_id(&project.agents[0]).unwrap();
        collect_agents_drift(
            agent_instance,
            &PathBuf::from(&project.directory),
            project.custom_agents.as_deref().unwrap_or(&[]),
            &[],
            &HashSet::new(),
            &mut files,
        );
        files.into_iter().map(|f| format!("{} {}", f.path, f.reason)).collect()
    }

    #[test]
    fn converted_sub_agents_show_no_drift_after_sync_and_drift_after_an_edit() {
        let _home = crate::core::temp_test_home();
        for agent_id in ["pi", "thinkrail"] {
            let dir = tempdir().unwrap();
            let mut project = pi_family_project(agent_id, dir.path(), NARROWED);
            crate::sync::sync_to_directory(&mut project).expect("sync");
            assert_eq!(agent_drift_paths(&project), Vec::<String>::new(), "{agent_id}");

            let file = dir.path().join(".pi/agents/planner.md");
            let written = fs::read_to_string(&file).unwrap();
            assert!(written.contains("tools: read\n"), "{written}");
            fs::write(&file, written.replace("tools: read", "tools: read, bash")).unwrap();
            assert_eq!(
                agent_drift_paths(&project),
                vec![".pi/agents/planner.md modified"],
                "{agent_id}"
            );
        }
    }

    #[test]
    fn a_refused_sub_agent_is_not_missing_but_a_managed_copy_is_stale() {
        let _home = crate::core::temp_test_home();
        for agent_id in ["pi", "thinkrail"] {
            let dir = tempdir().unwrap();
            let mut project = pi_family_project(agent_id, dir.path(), REFUSED);
            crate::sync::sync_to_directory(&mut project).expect("sync");
            let file = dir.path().join(".pi/agents/planner.md");
            assert!(!file.exists());
            assert_eq!(agent_drift_paths(&project), Vec::<String>::new(), "{agent_id}");

            fs::write(&file, "---\nname: planner\nautomatic-managed: true\n---\nOld.\n").unwrap();
            assert_eq!(agent_drift_paths(&project).len(), 1, "{agent_id}");
        }
    }

    #[test]
    fn project_problems_report_sse_dropped_tools_and_refusals() {
        let _home = crate::core::temp_test_home();
        let raw = serde_json::json!({ "type": "sse", "url": "https://example.com/sse" });
        crate::core::save_mcp_server_config("legacy", &raw.to_string()).unwrap();
        let dir = tempdir().unwrap();
        let mut project = pi_family_project(
            "thinkrail",
            dir.path(),
            "---\nname: planner\ndescription: d\ntools: Read, WebFetch\n---\nPlan.\n",
        );
        project.mcp_servers = vec!["legacy".to_string()];

        let report = check_project_problems(&project).expect("problems");
        assert!(report.notes.iter().any(|w| w.contains("`legacy`")), "{:?}", report.notes);
        assert!(report.notes.iter().any(|w| w.contains("WebFetch")), "{:?}", report.notes);
        assert!(!report.has_problems, "notes are not problems: {:?}", report.problems);

        project.custom_agents.as_mut().unwrap()[0].content = REFUSED.to_string();
        let report = check_project_problems(&project).expect("problems");
        let problem = report
            .problems
            .iter()
            .find(|p| matches!(p.kind, ProjectProblemKind::AgentSyncLimits))
            .expect("agent sync limits problem");
        assert!(problem.solution.iter().any(|s| s.contains("was not written")), "{problem:?}");
    }

    #[test]
    fn project_problems_note_an_sse_server_left_out_of_antigravity() {
        let _home = crate::core::temp_test_home();
        let raw = serde_json::json!({ "type": "sse", "url": "https://example.com/sse" });
        crate::core::save_mcp_server_config("legacy", &raw.to_string()).unwrap();
        let dir = tempdir().unwrap();
        let project = Project {
            name: "antigravity-sse".to_string(),
            directory: dir.path().display().to_string(),
            agents: vec!["antigravity".to_string()],
            mcp_servers: vec!["legacy".to_string()],
            ..Default::default()
        };

        let report = check_project_problems(&project).expect("problems");
        assert!(
            report
                .notes
                .iter()
                .any(|n| n.contains("Antigravity") && n.contains("`legacy`") && n.contains("SSE")),
            "{:?}",
            report.notes
        );
        assert!(!report.has_problems, "notes are not problems: {:?}", report.problems);
    }

    #[cfg(unix)]
    #[test]
    fn a_refused_copy_sync_cannot_remove_is_reported_and_sync_goes_on() {
        use std::os::unix::fs::PermissionsExt;
        let _home = crate::core::temp_test_home();
        let dir = tempdir().unwrap();
        let mut project = pi_family_project("pi", dir.path(), REFUSED);
        let agents_dir = dir.path().join(".pi/agents");
        fs::create_dir_all(&agents_dir).unwrap();
        let copy = agents_dir.join("planner.md");
        fs::write(&copy, "---\nname: planner\nautomatic-managed: true\n---\nOld.\n").unwrap();
        fs::set_permissions(&agents_dir, fs::Permissions::from_mode(0o555)).unwrap();

        let synced = crate::sync::sync_to_directory(&mut project);
        let report = check_project_problems(&project);
        fs::set_permissions(&agents_dir, fs::Permissions::from_mode(0o755)).unwrap();

        synced.expect("a copy that cannot go must not stop the sync");
        assert!(copy.exists());
        let report = report.expect("problems");
        let problem = report
            .problems
            .iter()
            .find(|p| matches!(p.kind, ProjectProblemKind::AgentSyncLimits))
            .expect("problem");
        assert!(problem.solution.iter().any(|s| s.contains("has not removed")), "{problem:?}");
        assert_eq!(agent_drift_paths(&project).len(), 1);
    }

    #[test]
    fn a_copy_both_pi_and_thinkrail_see_is_reported_once() {
        let _home = crate::core::temp_test_home();
        let dir = tempdir().unwrap();
        let mut project = pi_family_project("pi", dir.path(), REFUSED);
        project.agents.push("thinkrail".to_string());
        let agents_dir = dir.path().join(".pi/agents");
        fs::create_dir_all(&agents_dir).unwrap();
        fs::write(
            agents_dir.join("planner.md"),
            "---\nname: planner\nautomatic-managed: true\n---\nOld.\n",
        )
        .unwrap();

        let warnings = project_sync_warnings(&project).expect("warnings");
        let copies = warnings.problems.iter().filter(|line| line.contains("earlier copy")).count();
        assert_eq!(copies, 1, "{:?}", warnings.problems);
        // Each agent's own refusal names that agent, so both stay.
        assert_eq!(warnings.problems.len(), 3, "{:?}", warnings.problems);
    }

    /// After `write_mcp_config` writes the MCP config, `collect_mcp_drift` must
    /// report no drift for the same servers map.
    #[test]
    fn no_drift_after_write_mcp_config() {
        let project_dir = tempdir().unwrap();
        let mut servers = Map::new();
        servers.insert(
            "automatic".to_string(),
            serde_json::json!({
                "command": "/usr/local/bin/automatic",
                "args": ["mcp-serve"],
                "env": { "AUTOMATIC_PROJECT": "test-project" }
            }),
        );

        ClaudeCode
            .write_mcp_config(project_dir.path(), &servers)
            .expect("write_mcp_config should succeed");

        let mut files: Vec<DriftedFile> = Vec::new();
        collect_mcp_drift(
            &ClaudeCode,
            &project_dir.path().to_path_buf(),
            &servers,
            &mut files,
        );

        assert!(
            files.is_empty(),
            "Expected no MCP drift after write, got: {:?}",
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    /// A pinned OAuth scope renders as Claude Code's `oauth.scopes`.  A file
    /// written by the new writer shows no drift; a file from an older version
    /// that used `oauth.scope` drifts, so the next sync rewrites it.
    #[test]
    fn claude_oauth_scopes_drift_only_for_legacy_scope_key() {
        let mut servers = Map::new();
        servers.insert(
            "remote".to_string(),
            serde_json::json!({
                "type": "http",
                "url": "https://api.example.com/mcp",
                "oauth": { "clientId": "client_123", "scope": "read write" }
            }),
        );

        let current = tempdir().unwrap();
        ClaudeCode
            .write_mcp_config(current.path(), &servers)
            .expect("write_mcp_config should succeed");
        let mut files: Vec<DriftedFile> = Vec::new();
        collect_mcp_drift(
            &ClaudeCode,
            &current.path().to_path_buf(),
            &servers,
            &mut files,
        );
        assert!(files.is_empty(), "unexpected drift: {:?}", files.len());

        let legacy = tempdir().unwrap();
        let legacy_content = serde_json::to_string_pretty(&serde_json::json!({
            "mcpServers": {
                "remote": {
                    "type": "http",
                    "url": "https://api.example.com/mcp",
                    "oauth": { "clientId": "client_123", "scope": "read write" }
                }
            }
        }))
        .unwrap();
        fs::write(legacy.path().join(".mcp.json"), legacy_content).unwrap();
        let mut files: Vec<DriftedFile> = Vec::new();
        collect_mcp_drift(
            &ClaudeCode,
            &legacy.path().to_path_buf(),
            &servers,
            &mut files,
        );
        assert_eq!(files.len(), 1, "legacy `scope` file must drift");
        assert_eq!(files[0].path, ".mcp.json");
        assert_eq!(files[0].reason, "modified");
    }

    /// A project file written before VEL-458 still holds the OAuth client
    /// secret.  It drifts, so the next sync rewrites it without the secret,
    /// and the rewritten file shows no drift.
    ///
    /// Only agents whose MCP file sits at the project root are covered:
    /// `collect_mcp_drift` does not look inside folders such as `.cursor/`.
    /// Sync rewrites those files regardless, and an upgrade re-syncs every
    /// project.
    #[test]
    fn project_file_holding_the_client_secret_drifts_until_rewritten() {
        use crate::agent::OpenCode;

        let mut servers = Map::new();
        servers.insert(
            "remote".to_string(),
            serde_json::json!({
                "type": "http",
                "url": "https://api.example.com/mcp",
                "oauth": { "clientId": "client_123", "clientSecret": "s3cret" }
            }),
        );

        let agents: [&dyn agent::Agent; 2] = [&ClaudeCode, &OpenCode];
        for agent_instance in agents {
            let old = tempdir().unwrap();
            // The writer on its own is what older versions wrote: no strip.
            agent_instance
                .write_mcp_config(old.path(), &servers)
                .expect("write_mcp_config should succeed");
            let mut files: Vec<DriftedFile> = Vec::new();
            collect_mcp_drift(agent_instance, &old.path().to_path_buf(), &servers, &mut files);
            assert_eq!(files.len(), 1, "{}: old file must drift", agent_instance.id());

            let current = tempdir().unwrap();
            let prepared =
                agent::prepare_mcp_servers(agent_instance, &servers, current.path());
            let path = agent_instance
                .write_mcp_config(current.path(), &prepared)
                .expect("write_mcp_config should succeed");
            assert!(!fs::read_to_string(path).unwrap().contains("s3cret"));
            let mut files: Vec<DriftedFile> = Vec::new();
            collect_mcp_drift(
                agent_instance,
                &current.path().to_path_buf(),
                &servers,
                &mut files,
            );
            assert!(files.is_empty(), "{}: unexpected drift", agent_instance.id());
        }
    }

    #[test]
    fn client_secret_note_names_the_server_and_the_global_fix() {
        use crate::agent::Cursor;

        let mut servers = Map::new();
        servers.insert(
            "remote".to_string(),
            serde_json::json!({
                "type": "http",
                "url": "https://api.example.com/mcp",
                "oauth": { "clientId": "c", "clientSecret": "s3cret" }
            }),
        );
        servers.insert(
            "plain".to_string(),
            serde_json::json!({ "type": "http", "url": "https://api.example.com/mcp" }),
        );
        let notes = project_client_secret_notes(&Cursor, &servers);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("`remote`"), "{}", notes[0]);
        assert!(notes[0].contains("global MCP servers"), "{}", notes[0]);
        assert!(!notes[0].contains("s3cret"), "{}", notes[0]);
    }

    /// OpenCode's oauth keys render in snake_case.  A file written by the new
    /// writer shows no drift; a file from an older version that used the
    /// canonical camelCase keys drifts, so the next sync rewrites it.
    #[test]
    fn opencode_oauth_keys_drift_only_for_legacy_camel_case() {
        use crate::agent::OpenCode;

        let mut servers = Map::new();
        servers.insert(
            "remote".to_string(),
            serde_json::json!({
                "type": "http",
                "url": "https://api.example.com/mcp",
                "oauth": { "clientId": "client_123", "scope": "read", "callbackPort": 19876 }
            }),
        );

        let current = tempdir().unwrap();
        OpenCode
            .write_mcp_config(current.path(), &servers)
            .expect("write_mcp_config should succeed");
        let mut files: Vec<DriftedFile> = Vec::new();
        collect_mcp_drift(
            &OpenCode,
            &current.path().to_path_buf(),
            &servers,
            &mut files,
        );
        assert!(files.is_empty(), "unexpected drift: {:?}", files.len());

        let legacy = tempdir().unwrap();
        let legacy_content = serde_json::to_string_pretty(&serde_json::json!({
            "$schema": "https://opencode.ai/config.json",
            "mcp": {
                "remote": {
                    "type": "remote",
                    "url": "https://api.example.com/mcp",
                    "oauth": { "clientId": "client_123", "scope": "read", "callbackPort": 19876 }
                }
            }
        }))
        .unwrap();
        fs::write(legacy.path().join("opencode.json"), legacy_content).unwrap();
        let mut files: Vec<DriftedFile> = Vec::new();
        collect_mcp_drift(
            &OpenCode,
            &legacy.path().to_path_buf(),
            &servers,
            &mut files,
        );
        assert_eq!(files.len(), 1, "legacy camelCase file must drift");
        assert_eq!(files[0].path, "opencode.json");
        assert_eq!(files[0].reason, "modified");
    }

    /// A changed binary path must produce a "modified" drift entry for `.mcp.json`.
    ///
    /// Regression test for the "MCP drift after binary path changes" bug where
    /// switching from a dev build to the release app caused `.mcp.json` to drift.
    #[test]
    fn mcp_drift_detected_when_binary_path_changes() {
        let project_dir = tempdir().unwrap();

        // Write .mcp.json with the OLD binary path
        let mut old_servers = Map::new();
        old_servers.insert(
            "automatic".to_string(),
            serde_json::json!({
                "command": "/old/path/to/automatic",
                "args": ["mcp-serve"],
                "env": { "AUTOMATIC_PROJECT": "test-project" }
            }),
        );
        ClaudeCode
            .write_mcp_config(project_dir.path(), &old_servers)
            .expect("write with old path");

        // Check drift against the NEW binary path (simulating a post-restart check)
        let mut new_servers = Map::new();
        new_servers.insert(
            "automatic".to_string(),
            serde_json::json!({
                "command": "/new/path/to/automatic",
                "args": ["mcp-serve"],
                "env": { "AUTOMATIC_PROJECT": "test-project" }
            }),
        );

        let mut files: Vec<DriftedFile> = Vec::new();
        collect_mcp_drift(
            &ClaudeCode,
            &project_dir.path().to_path_buf(),
            &new_servers,
            &mut files,
        );

        assert_eq!(files.len(), 1, "Expected exactly one drifted file");
        assert_eq!(files[0].reason, "modified");
        assert_eq!(files[0].path, ".mcp.json");
    }

    /// Drift check is a read-only operation — it must not write any files to disk.
    #[test]
    fn drift_check_is_read_only() {
        use crate::core::Project;

        let project_dir = tempdir().unwrap();
        let project = Project {
            name: "test".to_string(),
            directory: project_dir.path().display().to_string(),
            agents: vec!["claude".to_string()],
            skills: vec![],
            mcp_servers: vec![],
            ..Default::default()
        };

        let before: Vec<_> = fs::read_dir(project_dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();

        let _ = check_project_drift(&project);

        let after: Vec<_> = fs::read_dir(project_dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();

        assert_eq!(
            before.len(),
            after.len(),
            "Drift check must not write any files to disk"
        );
    }

    #[test]
    fn instruction_conflict_uses_snapshot_user_content_not_full_file_hash() {
        let project_dir = tempdir().unwrap();
        let project = Project {
            name: "test".to_string(),
            directory: project_dir.path().display().to_string(),
            agents: vec!["opencode".to_string()],
            ..Default::default()
        };

        let current_content = "# Instructions\n\nKeep this.\n\n<!-- automatic:rules:start -->\nRule v2\n<!-- automatic:rules:end -->\n";
        fs::write(project_dir.path().join("AGENTS.md"), current_content)
            .expect("write instruction file");
        crate::core::save_instruction_snapshot(
            project_dir.path().to_str().unwrap(),
            "AGENTS.md",
            "# Instructions\n\nKeep this.\n",
        )
        .expect("save snapshot");

        let mut project = project;
        project.instruction_file_hashes.insert(
            "AGENTS.md".to_string(),
            crate::core::compute_content_hash(
                "# Instructions\n\nKeep this.\n\n<!-- automatic:rules:start -->\nRule v1\n<!-- automatic:rules:end -->\n",
            ),
        );

        let conflicts =
            collect_instruction_conflicts_pub(&project, &project_dir.path().to_path_buf());
        assert!(
            conflicts.is_empty(),
            "matching snapshot content should not be treated as an instruction conflict"
        );
    }

    /// Custom skills (project-scoped) should produce no drift after sync,
    /// just like global skills.
    #[test]
    fn no_drift_after_sync_with_custom_skills() {
        let project_dir = tempdir().unwrap();

        // Mix of a global skill and a custom (project-scoped) skill
        let skill_contents: Vec<(String, String)> = vec![
            ("global-skill".to_string(), "# Global\n".to_string()),
            ("custom-skill".to_string(), "# Custom\n".to_string()),
        ];
        let selected_names = vec!["global-skill".to_string(), "custom-skill".to_string()];
        let local_names: Vec<String> = vec![];

        ClaudeCode
            .sync_skills(
                project_dir.path(),
                &skill_contents,
                &selected_names,
                &local_names,
            )
            .expect("sync_skills should succeed");

        let mut files: Vec<DriftedFile> = Vec::new();
        collect_skills_drift(
            &ClaudeCode,
            &project_dir.path().to_path_buf(),
            &skill_contents,
            &selected_names,
            &local_names,
            &mut files,
        );

        assert!(
            files.is_empty(),
            "Expected no drift after sync with custom skills, got: {:?}",
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    /// Regression test for the "project keeps drifting after sync" bug:
    /// a skill that appears in both `project.skills` (library-backed) and
    /// `project.custom_skills` (stale snapshot) must not produce drift after
    /// the engine syncs the project.  Sync writes library content; if drift
    /// uses the custom_skills snapshot as its baseline they disagree forever.
    #[test]
    fn no_drift_when_skill_in_both_library_and_stale_custom_skills() {
        use crate::core::{save_skill, with_test_home, CustomSkill, Project};
        use crate::sync::engine::sync_project_without_autodetect;

        let home = tempdir().unwrap();
        let project_dir = tempdir().unwrap();

        with_test_home(home.path().to_path_buf(), || {
            // Library version is the "new" content the user has on disk.
            save_skill("boundary-audit", "# Library version (new)\n").expect("save_skill");

            // Project has the same name in both lists; custom_skills snapshot is
            // stale and would otherwise win in the second push, breaking drift.
            let mut project = Project {
                name: "regress".to_string(),
                directory: project_dir.path().display().to_string(),
                agents: vec!["claude".to_string()],
                skills: vec!["boundary-audit".to_string()],
                custom_skills: Some(vec![CustomSkill {
                    name: "boundary-audit".to_string(),
                    content: "# Stale custom snapshot (old)\n".to_string(),
                }]),
                ..Default::default()
            };

            sync_project_without_autodetect(&mut project).expect("sync");

            let report = check_project_drift(&project).expect("drift");
            assert!(
                !report.drifted,
                "Expected no drift, got: {:?}",
                report
                    .agents
                    .iter()
                    .flat_map(|a| a.files.iter())
                    .map(|f| format!("{} ({})", f.path, f.reason))
                    .collect::<Vec<_>>()
            );
        });
    }

    /// The managed `.gitignore` block is drift when it is missing or edited
    /// while the setting is on, and when it is left behind after the setting
    /// is turned off.  A sync clears each case.
    #[test]
    fn gitignore_block_drift_tracks_the_manage_gitignore_setting() {
        use crate::core::{with_test_home, Project};
        use crate::sync::engine::sync_project_without_autodetect;

        let home = tempdir().unwrap();
        let project_dir = tempdir().unwrap();
        let gi = project_dir.path().join(".gitignore");

        with_test_home(home.path().to_path_buf(), || {
            fs::write(&gi, "/target/\n").unwrap();
            let mut project = Project {
                name: "gitignore-drift".to_string(),
                directory: project_dir.path().display().to_string(),
                agents: vec!["claude".to_string()],
                manage_gitignore: true,
                ..Default::default()
            };

            // Setting on, block missing (e.g. `git checkout .gitignore`).
            let report = check_project_drift(&project).expect("drift");
            assert!(report.drifted);
            let file = report.gitignore.expect("gitignore drift");
            assert_eq!(file.reason, "missing");
            assert_eq!(file.actual.as_deref(), Some(""));
            assert!(file.expected.unwrap().contains("/.claude/"));

            sync_project_without_autodetect(&mut project).expect("sync");
            let report = check_project_drift(&project).expect("drift");
            assert!(report.gitignore.is_none(), "{:?}", report.gitignore);
            assert!(!report.drifted);

            // Setting on, block edited by hand.
            let synced = fs::read_to_string(&gi).unwrap();
            fs::write(&gi, synced.replace("/.claude/\n", "")).unwrap();
            let file = check_project_drift(&project)
                .expect("drift")
                .gitignore
                .expect("gitignore drift");
            assert_eq!(file.reason, "modified");
            assert!(!file.actual.unwrap().contains("/.claude/"));

            // Setting off, block still present until the next sync.
            sync_project_without_autodetect(&mut project).expect("sync");
            project.manage_gitignore = false;
            let file = check_project_drift(&project)
                .expect("drift")
                .gitignore
                .expect("gitignore drift");
            assert_eq!(file.reason, "modified");
            assert_eq!(file.expected.as_deref(), Some(""));

            sync_project_without_autodetect(&mut project).expect("sync");
            assert!(check_project_drift(&project).expect("drift").gitignore.is_none());
            assert_eq!(fs::read_to_string(&gi).unwrap(), "/target/\n");
        });
    }

    /// A `.gitignore` symlinked out of the project cannot be edited.  With the
    /// setting on, drift says so ("unreadable"), matching the failing sync;
    /// with it off, drift ignores the file, as the sync does.
    #[cfg(unix)]
    #[test]
    fn gitignore_symlinked_out_of_project_is_unreadable_only_when_managed() {
        use crate::core::{with_test_home, Project};
        use crate::sync::engine::sync_project_without_autodetect;

        let home = tempdir().unwrap();
        let project_dir = tempdir().unwrap();
        let outside = tempdir().unwrap();
        let target = outside.path().join("gitignore");
        fs::write(&target, "/target/\n").unwrap();
        std::os::unix::fs::symlink(&target, project_dir.path().join(".gitignore")).unwrap();

        with_test_home(home.path().to_path_buf(), || {
            let mut project = Project {
                name: "gitignore-symlink".to_string(),
                directory: project_dir.path().display().to_string(),
                agents: vec!["claude".to_string()],
                manage_gitignore: true,
                ..Default::default()
            };

            let file = check_project_drift(&project)
                .expect("drift")
                .gitignore
                .expect("gitignore drift");
            assert_eq!(file.reason, "unreadable");
            let err = sync_project_without_autodetect(&mut project).unwrap_err();
            assert!(err.contains("symlink"), "{err}");

            project.manage_gitignore = false;
            assert!(check_project_drift(&project).expect("drift").gitignore.is_none());
            sync_project_without_autodetect(&mut project).expect("sync with setting off");
            assert_eq!(fs::read_to_string(&target).unwrap(), "/target/\n");
        });
    }

    /// In Silent mode the block still lives in the project-root `.gitignore`
    /// (not under `.automatic/silent/`) and lists only `/.automatic/`.
    #[test]
    fn gitignore_block_drift_reads_project_root_in_silent_mode() {
        use crate::core::{with_test_home, Project, ProjectMode};
        use crate::sync::engine::sync_project_without_autodetect;

        let home = tempdir().unwrap();
        let project_dir = tempdir().unwrap();

        with_test_home(home.path().to_path_buf(), || {
            let mut project = Project {
                name: "gitignore-silent".to_string(),
                directory: project_dir.path().display().to_string(),
                agents: vec!["claude".to_string()],
                manage_gitignore: true,
                mode: ProjectMode::Silent,
                ..Default::default()
            };

            let file = check_project_drift(&project)
                .expect("drift")
                .gitignore
                .expect("gitignore drift");
            assert_eq!(file.reason, "missing");
            assert_eq!(
                file.expected.as_deref(),
                Some(
                    crate::core::gitignore::render_block(&[
                        "/.automatic/".to_string(),
                        "/.claude/settings.local.json".to_string(),
                        "/.worktreeinclude".to_string()
                    ])
                    .as_str()
                )
            );

            sync_project_without_autodetect(&mut project).expect("sync");
            assert!(project_dir.path().join(".gitignore").is_file());
            assert!(check_project_drift(&project).expect("drift").gitignore.is_none());
        });
    }

    /// When a project-scoped custom skill's on-disk SKILL.md differs from the
    /// stored snapshot, drift must report a `custom_conflicts` entry (not
    /// ordinary agent skill drift), and sync must leave the on-disk file alone.
    #[test]
    fn custom_skill_conflict_reported_and_sync_preserves_disk() {
        use crate::core::{with_test_home, CustomSkill, Project};
        use crate::sync::engine::sync_project_without_autodetect;
        use crate::sync::helpers::collect_custom_skill_conflicts;

        let home = tempdir().unwrap();
        let project_dir = tempdir().unwrap();

        with_test_home(home.path().to_path_buf(), || {
            let hub = project_dir
                .path()
                .join(".agents")
                .join("skills")
                .join("local-rule");
            fs::create_dir_all(&hub).unwrap();
            let disk_content = "# On disk custom skill\nEdited outside Automatic.\n";
            let stored_content = "# Stored custom skill\nOriginal from Automatic.\n";
            fs::write(hub.join("SKILL.md"), disk_content).unwrap();

            let mut project = Project {
                name: "skill-conflict".to_string(),
                directory: project_dir.path().display().to_string(),
                agents: vec!["claude".to_string()],
                custom_skills: Some(vec![CustomSkill {
                    name: "local-rule".to_string(),
                    content: stored_content.to_string(),
                }]),
                ..Default::default()
            };

            let conflicts = collect_custom_skill_conflicts(&project, project_dir.path()).conflicts;
            assert_eq!(conflicts.len(), 1);
            assert_eq!(conflicts[0].name, "local-rule");
            assert_eq!(conflicts[0].disk_content, disk_content);
            assert_eq!(conflicts[0].automatic_content, stored_content);

            let report = check_project_drift(&project).expect("drift");
            assert!(report.drifted);
            assert_eq!(report.custom_conflicts.len(), 1);
            assert!(
                report
                    .agents
                    .iter()
                    .all(|a| { !a.files.iter().any(|f| f.path.contains("local-rule")) }),
                "custom skill conflicts must not also appear as agent drift"
            );

            sync_project_without_autodetect(&mut project).expect("sync");

            let after = fs::read_to_string(hub.join("SKILL.md")).expect("read after sync");
            assert_eq!(
                after, disk_content,
                "sync must favour on-disk custom skill content"
            );
            assert_ne!(after, stored_content);
        });
    }

    /// The rules folder block is managed text: after a sync, drift sees no
    /// instruction conflict in any mode, and a user edit is still caught.
    #[test]
    fn rules_folder_block_is_not_reported_as_an_instruction_edit() {
        use crate::core::{with_test_home, CustomRule, Project};
        use crate::sync::engine::sync_project_without_autodetect;

        for instruction_mode in ["per-agent", "unified"] {
            let home = tempdir().unwrap();
            let project_dir = tempdir().unwrap();
            with_test_home(home.path().to_path_buf(), || {
                crate::core::save_rule("team-style", "Team style", "Use short names.")
                    .expect("rule");
                fs::write(project_dir.path().join("AGENTS.md"), "# Notes\n").unwrap();
                fs::write(project_dir.path().join("CLAUDE.md"), "# Notes\n").unwrap();
                let mut file_rules = std::collections::HashMap::new();
                file_rules.insert("_project".to_string(), vec!["team-style".to_string()]);
                let mut project = Project {
                    name: format!("rules-folder-drift-{instruction_mode}"),
                    directory: project_dir.path().display().to_string(),
                    agents: vec!["claude".to_string(), "codex".to_string()],
                    instruction_mode: instruction_mode.to_string(),
                    file_rules: file_rules.into_iter().collect(),
                    rules_folder: Some(true),
                    custom_rules: vec![CustomRule {
                        name: "House".to_string(),
                        content: "Be kind.".to_string(),
                    }],
                    ..Default::default()
                };
                let data = serde_json::to_string_pretty(&project).unwrap();
                crate::core::save_project(&project.name, &data).expect("save project");
                sync_project_without_autodetect(&mut project).expect("sync");
                let agents_md = fs::read_to_string(project_dir.path().join("AGENTS.md")).unwrap();
                assert!(agents_md.contains("automatic:rules-folder:start"), "{agents_md}");

                let report = check_project_drift(&project).expect("drift");
                assert!(
                    report.instruction_conflicts.is_empty(),
                    "{instruction_mode}: {:?}",
                    report.instruction_conflicts
                );

                fs::write(
                    project_dir.path().join("AGENTS.md"),
                    agents_md.replace("# Notes", "# Edited notes"),
                )
                .unwrap();
                let report = check_project_drift(&project).expect("drift after edit");
                assert!(
                    report.instruction_conflicts.iter().any(|c| c.filename == "AGENTS.md"),
                    "{instruction_mode}: a user edit is still a conflict"
                );
            });
        }
    }

    /// Custom commands and rules follow the same favour-disk conflict contract.
    #[test]
    fn custom_command_and_rule_conflicts_reported_and_sync_preserves_disk() {
        use crate::core::{with_test_home, CustomCommand, CustomRule, Project};
        use crate::sync::engine::sync_project_without_autodetect;
        use crate::sync::helpers::{
            collect_custom_command_conflicts, collect_custom_rule_conflicts, CustomAssetKind,
        };

        let home = tempdir().unwrap();
        let project_dir = tempdir().unwrap();

        with_test_home(home.path().to_path_buf(), || {
            let cmd_dir = project_dir.path().join(".agents").join("commands");
            fs::create_dir_all(&cmd_dir).unwrap();
            let disk_cmd = "---\nautomatic-managed: true\n---\n# Disk command\n";
            let stored_cmd = "# Stored command\n";
            fs::write(cmd_dir.join("my-cmd.md"), disk_cmd).unwrap();

            let instructions = project_dir.path().join(".automatic").join("instructions");
            fs::create_dir_all(&instructions).unwrap();
            let disk_rule = "<!-- managed by Automatic — do not edit by hand -->\n\n# Disk rule\n";
            let stored_rule = "# Stored rule";
            fs::write(instructions.join("custom-my-rule.md"), disk_rule).unwrap();

            let mut project = Project {
                name: "asset-conflict".to_string(),
                directory: project_dir.path().display().to_string(),
                agents: vec!["claude".to_string()],
                custom_commands: Some(vec![CustomCommand {
                    name: "my-cmd".to_string(),
                    content: stored_cmd.to_string(),
                }]),
                custom_rules: vec![CustomRule {
                    name: "My Rule".to_string(),
                    content: stored_rule.to_string(),
                }],
                instructions_index_mode: true,
                ..Default::default()
            };

            let cmd_conflicts = collect_custom_command_conflicts(&project, project_dir.path()).conflicts;
            assert_eq!(cmd_conflicts.len(), 1);
            assert_eq!(cmd_conflicts[0].kind, CustomAssetKind::Command);

            let rule_conflicts = collect_custom_rule_conflicts(&project, project_dir.path()).conflicts;
            assert_eq!(rule_conflicts.len(), 1);
            assert_eq!(rule_conflicts[0].kind, CustomAssetKind::Rule);
            assert_eq!(rule_conflicts[0].disk_content, "# Disk rule");

            let report = check_project_drift(&project).expect("drift");
            assert!(report.custom_conflicts.len() >= 2);

            sync_project_without_autodetect(&mut project).expect("sync");

            let after_cmd = fs::read_to_string(cmd_dir.join("my-cmd.md")).unwrap();
            assert_eq!(after_cmd, disk_cmd, "sync must favour on-disk command");

            let after_rule = fs::read_to_string(instructions.join("custom-my-rule.md")).unwrap();
            assert!(
                after_rule.contains("# Disk rule"),
                "sync must favour on-disk rule"
            );
            assert!(!after_rule.contains("# Stored rule"));
        });
    }

    /// A custom skill that is not synced to disk should appear as "missing"
    /// in drift detection.
    #[test]
    fn drift_detected_for_missing_custom_skill() {
        let project_dir = tempdir().unwrap();

        // Create the skill dirs but don't write the custom skill
        let skill_dir = project_dir.path().join(".claude").join("skills");
        fs::create_dir_all(&skill_dir).unwrap();

        let skill_contents: Vec<(String, String)> =
            vec![("my-custom".to_string(), "# My Custom Skill\n".to_string())];
        let selected_names = vec!["my-custom".to_string()];
        let local_names: Vec<String> = vec![];

        let mut files: Vec<DriftedFile> = Vec::new();
        collect_skills_drift(
            &ClaudeCode,
            &project_dir.path().to_path_buf(),
            &skill_contents,
            &selected_names,
            &local_names,
            &mut files,
        );

        assert!(!files.is_empty(), "Expected drift for missing custom skill");
        assert!(
            files.iter().any(|f| f.reason == "missing"),
            "Expected a 'missing' drift entry"
        );
    }

    /// `collect_commands_drift` must report no drift when the on-disk
    /// commands match the workspace-command contents exactly.
    #[test]
    fn no_drift_after_sync_commands() {
        let project_dir = tempdir().unwrap();
        let dir = project_dir.path().to_path_buf();

        let workspace_commands: Vec<(String, String)> = vec![(
            "review".to_string(),
            "---\ndescription: Review the changes\n---\n\nLook hard.\n".to_string(),
        )];
        let custom_commands: Vec<crate::core::CustomCommand> = Vec::new();

        // Simulate the engine's two-step write so the on-disk state matches
        // what drift expects.
        let project_commands_dir = dir.join(".agents").join("commands");
        crate::agent::copy_commands_to_project(
            &dir,
            &project_commands_dir,
            &workspace_commands,
            &custom_commands,
            &HashSet::new(),
        )
        .expect("write hub");
        let claude_commands_dir = ClaudeCode.commands_dir(&dir).expect("claude commands dir");
        crate::agent::symlink_commands_from_project(
            &dir,
            &claude_commands_dir,
            &project_commands_dir,
            &workspace_commands,
            &custom_commands,
            &ClaudeCode,
        )
        .expect("write claude commands");

        let mut files: Vec<DriftedFile> = Vec::new();
        collect_commands_drift(
            &ClaudeCode,
            &dir,
            &workspace_commands,
            &custom_commands,
            &HashSet::new(),
            &mut files,
        );

        assert!(
            files.is_empty(),
            "Expected no drift after sync, got: {:?}",
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    /// A library command edit that has not been propagated to a project
    /// must surface as a `modified` drift entry on the agent's commands dir.
    #[test]
    fn collect_commands_drift_detects_modified_file() {
        let project_dir = tempdir().unwrap();
        let dir = project_dir.path().to_path_buf();

        // First, write an "old" version of the command to disk.
        let old_workspace: Vec<(String, String)> = vec![(
            "review".to_string(),
            "---\ndescription: Old description\n---\n\nOld body.\n".to_string(),
        )];
        let custom: Vec<crate::core::CustomCommand> = Vec::new();
        let project_commands_dir = dir.join(".agents").join("commands");
        crate::agent::copy_commands_to_project(
            &dir,
            &project_commands_dir,
            &old_workspace,
            &custom,
            &HashSet::new(),
        )
        .expect("write hub old");
        let claude_commands_dir = ClaudeCode.commands_dir(&dir).expect("claude commands dir");
        crate::agent::symlink_commands_from_project(
            &dir,
            &claude_commands_dir,
            &project_commands_dir,
            &old_workspace,
            &custom,
            &ClaudeCode,
        )
        .expect("write claude old");

        // Now drift-check against the "new" library content (as if the
        // library was edited but the project wasn't re-synced).
        let new_workspace: Vec<(String, String)> = vec![(
            "review".to_string(),
            "---\ndescription: New description\n---\n\nNew body.\n".to_string(),
        )];

        let mut files: Vec<DriftedFile> = Vec::new();
        collect_commands_drift(
            &ClaudeCode,
            &dir,
            &new_workspace,
            &custom,
            &HashSet::new(),
            &mut files,
        );

        assert!(
            files.iter().any(|f| f.reason == "modified"),
            "Expected a 'modified' drift entry when library and disk diverge, got: {:?}",
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    // ── Hook drift ──────────────────────────────────────────────────────────

    fn cmd_hook(agent_id: &str, name: &str, event: &str, command: &str) -> crate::core::Hook {
        crate::core::Hook {
            name: name.to_string(),
            agent: agent_id.to_string(),
            event: event.to_string(),
            matcher: None,
            handler: crate::core::HookHandler::Command {
                command: command.to_string(),
            },
            timeout_sec: None,
            plugin_id: None,
            _author: None,
        }
    }

    #[test]
    fn no_drift_after_owned_hooks_sync() {
        let dir = tempdir().unwrap();
        let hooks = vec![cmd_hook("codex", "ping", "SessionStart", "echo hi")];
        CodexCli.sync_hooks(dir.path(), &hooks).unwrap();

        let mut files: Vec<DriftedFile> = Vec::new();
        collect_hooks_drift(&CodexCli, &dir.path().to_path_buf(), &hooks, &mut files);

        assert!(
            files.is_empty(),
            "Expected no drift after sync, got: {:?}",
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn owned_hooks_drift_detected_when_command_changes() {
        let dir = tempdir().unwrap();
        let synced = vec![cmd_hook("codex", "ping", "SessionStart", "echo old")];
        CodexCli.sync_hooks(dir.path(), &synced).unwrap();

        let current = vec![cmd_hook("codex", "ping", "SessionStart", "echo new")];
        let mut files: Vec<DriftedFile> = Vec::new();
        collect_hooks_drift(&CodexCli, &dir.path().to_path_buf(), &current, &mut files);

        assert!(
            files
                .iter()
                .any(|f| f.path == ".codex/hooks.json" && f.reason == "modified"),
            "Expected modified drift on .codex/hooks.json, got: {:?}",
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn owned_hooks_file_with_no_configured_hooks_is_stale() {
        let dir = tempdir().unwrap();
        // Simulate a leftover file from before the hook was detached: written
        // once, never cleaned up because sync_hooks was never called with an
        // empty set for this project (e.g. an interrupted sync).
        let synced = vec![cmd_hook("codex", "temp", "Stop", "echo bye")];
        CodexCli.sync_hooks(dir.path(), &synced).unwrap();

        let mut files: Vec<DriftedFile> = Vec::new();
        collect_hooks_drift(&CodexCli, &dir.path().to_path_buf(), &[], &mut files);

        assert!(
            files
                .iter()
                .any(|f| f.path == ".codex/hooks.json" && f.reason == "stale"),
            "Expected stale drift on .codex/hooks.json, got: {:?}",
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_drift_after_merged_hooks_sync() {
        let dir = tempdir().unwrap();
        let hooks = vec![cmd_hook("claude", "ping", "SessionStart", "echo hi")];
        ClaudeCode.sync_hooks(dir.path(), &hooks).unwrap();

        let mut files: Vec<DriftedFile> = Vec::new();
        collect_hooks_drift(&ClaudeCode, &dir.path().to_path_buf(), &hooks, &mut files);

        assert!(
            files.is_empty(),
            "Expected no drift after sync, got: {:?}",
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    /// The whole point of comparing only the managed subset: an edit to
    /// `.claude/settings.json` that has nothing to do with hooks (here,
    /// `model`) must never surface as hook drift.
    #[test]
    fn merged_hooks_drift_ignores_unrelated_settings_edits() {
        let dir = tempdir().unwrap();
        let hooks = vec![cmd_hook("claude", "ping", "SessionStart", "echo hi")];
        ClaudeCode.sync_hooks(dir.path(), &hooks).unwrap();

        let settings_path = dir.path().join(".claude/settings.json");
        let raw = fs::read_to_string(&settings_path).unwrap();
        let mut settings: Value = serde_json::from_str(&raw).unwrap();
        settings["model"] = Value::String("claude-opus-4-7".to_string());
        fs::write(
            &settings_path,
            serde_json::to_string_pretty(&settings).unwrap(),
        )
        .unwrap();

        let mut files: Vec<DriftedFile> = Vec::new();
        collect_hooks_drift(&ClaudeCode, &dir.path().to_path_buf(), &hooks, &mut files);

        assert!(
            files.is_empty(),
            "An unrelated settings.json edit must not report as hook drift, got: {:?}",
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn merged_hooks_drift_detected_when_managed_handler_changes() {
        let dir = tempdir().unwrap();
        let synced = vec![cmd_hook("gemini", "ping", "SessionStart", "echo old")];
        GeminiCli.sync_hooks(dir.path(), &synced).unwrap();

        let current = vec![cmd_hook("gemini", "ping", "SessionStart", "echo new")];
        let mut files: Vec<DriftedFile> = Vec::new();
        collect_hooks_drift(&GeminiCli, &dir.path().to_path_buf(), &current, &mut files);

        assert!(
            files
                .iter()
                .any(|f| f.path == ".gemini/settings.json" && f.reason == "modified"),
            "Expected modified drift on .gemini/settings.json, got: {:?}",
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    /// Cursor declares `hooks: true` but uses its own sidecar-manifest
    /// mechanism rather than either `HookConfigTarget` flavour, so
    /// `hook_config_target` stays `None` and this collector must produce
    /// nothing for it — not an error, not a false "missing" entry.
    #[test]
    fn cursor_produces_no_hook_drift() {
        let dir = tempdir().unwrap();
        let hooks = vec![cmd_hook("cursor", "ping", "sessionStart", "echo hi")];

        let mut files: Vec<DriftedFile> = Vec::new();
        collect_hooks_drift(&Cursor, &dir.path().to_path_buf(), &hooks, &mut files);

        assert!(
            files.is_empty(),
            "Cursor hooks are out of scope for this collector, got: {:?}",
            files
                .iter()
                .map(|f| format!("{} ({})", f.path, f.reason))
                .collect::<Vec<_>>()
        );
    }

    /// The MCP user-scope conflict check reports on names the project actually
    /// manages, not on whatever `.mcp.json` happens to contain.
    ///
    /// This is the observable fix for the Silent-mode bug where removing a
    /// server from the list did not clear the warning: in Silent mode Automatic
    /// never writes `.mcp.json`, so a legacy entry on disk would flag forever.
    /// Anchoring the check to `project.mcp_servers` makes removal from the list
    /// clear the warning in every mode.
    #[test]
    fn check_project_problems_ignores_disk_entries_not_in_managed_list() {
        use crate::core::{with_test_home, Project};

        let home = tempdir().expect("home tempdir");
        let project_dir = tempdir().expect("project tempdir");

        // Legacy `.mcp.json` on disk still references `github` — but the
        // project's managed list no longer does (the user removed it).
        let legacy_mcp = serde_json::json!({
            "mcpServers": {
                "automatic": {
                    "command": "/tmp/automatic",
                    "args": ["mcp-serve"]
                },
                "github": {
                    "command": "docker",
                    "args": ["run", "ghcr.io/github/github-mcp-server:0.31.0"]
                }
            }
        });
        fs::write(
            project_dir.path().join(".mcp.json"),
            serde_json::to_string_pretty(&legacy_mcp).unwrap(),
        )
        .unwrap();

        // User-scope `~/.claude.json` also has a `github` entry.
        let user_claude = serde_json::json!({
            "mcpServers": {
                "github": {
                    "command": "docker",
                    "args": ["run", "ghcr.io/github/github-mcp-server:0.31.0"]
                }
            }
        });
        fs::write(
            home.path().join(".claude.json"),
            serde_json::to_string_pretty(&user_claude).unwrap(),
        )
        .unwrap();

        let project = Project {
            name: "test-a".to_string(),
            directory: project_dir.path().to_string_lossy().to_string(),
            agents: vec!["claude".to_string()],
            mcp_servers: vec!["automatic".to_string()],
            ..Default::default()
        };

        let report = with_test_home(home.path().to_path_buf(), || {
            check_project_problems(&project).expect("problems check should succeed")
        });

        assert!(
            !report.has_problems,
            "removing `github` from the managed list must clear the warning, \
             but the check still reported: {:?}",
            report
                .problems
                .iter()
                .map(|p| p.title.clone())
                .collect::<Vec<_>>()
        );
    }

    /// Sanity check for the positive case: when the project's managed list
    /// still names a server, and that server also exists at user scope, the
    /// check reports it.  Guards against a filter that quietly hides every
    /// conflict.
    #[test]
    fn check_project_problems_flags_managed_server_that_conflicts_with_user_scope() {
        use crate::core::{with_test_home, Project};

        let home = tempdir().expect("home tempdir");
        let project_dir = tempdir().expect("project tempdir");

        let user_claude = serde_json::json!({
            "mcpServers": {
                "github": { "command": "docker", "args": ["run", "x"] }
            }
        });
        fs::write(
            home.path().join(".claude.json"),
            serde_json::to_string_pretty(&user_claude).unwrap(),
        )
        .unwrap();

        let project = Project {
            name: "test-a".to_string(),
            directory: project_dir.path().to_string_lossy().to_string(),
            agents: vec!["claude".to_string()],
            mcp_servers: vec!["automatic".to_string(), "github".to_string()],
            ..Default::default()
        };

        let report = with_test_home(home.path().to_path_buf(), || {
            check_project_problems(&project).expect("problems check should succeed")
        });

        assert!(report.has_problems, "expected a user-scope conflict for github");
        assert_eq!(report.problems.len(), 1);
        assert_eq!(report.problems[0].resources, vec!["github".to_string()]);
    }

    fn junie_problem(report: &ProjectProblemsReport) -> Option<&ProjectProblem> {
        report
            .problems
            .iter()
            .find(|p| p.kind == ProjectProblemKind::JunieCommandsAsSubagents)
    }

    /// VEL-479: Junie reads `.agents/commands/*.md` and
    /// `.agents/commands-index.md` as sub-agents, so a project with Junie and
    /// commands gets a warning that names each command.
    #[test]
    fn check_project_problems_warns_when_junie_and_commands_are_both_on() {
        use crate::core::{with_test_home, CustomCommand, Project};

        let home = tempdir().expect("home tempdir");
        let project_dir = tempdir().expect("project tempdir");
        let project = Project {
            name: "junie".to_string(),
            directory: project_dir.path().to_string_lossy().to_string(),
            agents: vec!["junie".to_string()],
            user_commands: vec!["review".to_string()],
            custom_commands: Some(vec![CustomCommand {
                name: "deploy".to_string(),
                content: "---\ndescription: Deploy\n---\nDeploy it.".to_string(),
            }]),
            ..Default::default()
        };

        let report = with_test_home(home.path().to_path_buf(), || {
            check_project_problems(&project).expect("problems check should succeed")
        });

        let problem = junie_problem(&report).expect("expected the Junie commands warning");
        assert!(report.has_problems);
        assert_eq!(problem.resources, vec!["deploy".to_string(), "review".to_string()]);
        assert_eq!(problem.agents, vec!["Junie (Beta)".to_string()]);
        assert!(problem.reference_url.is_some());
    }

    /// Junie without commands, or commands without Junie, is fine.
    #[test]
    fn check_project_problems_skips_junie_warning_without_both() {
        use crate::core::{with_test_home, Project};

        let home = tempdir().expect("home tempdir");
        let project_dir = tempdir().expect("project tempdir");
        let directory = project_dir.path().to_string_lossy().to_string();
        let junie_only = Project {
            name: "junie-only".to_string(),
            directory: directory.clone(),
            agents: vec!["junie".to_string()],
            ..Default::default()
        };
        let commands_only = Project {
            name: "commands-only".to_string(),
            directory,
            agents: vec!["claude".to_string()],
            user_commands: vec!["review".to_string()],
            ..Default::default()
        };

        with_test_home(home.path().to_path_buf(), || {
            for project in [&junie_only, &commands_only] {
                let report = check_project_problems(project).expect("problems check should succeed");
                assert!(
                    junie_problem(&report).is_none(),
                    "{} should not get the Junie commands warning",
                    project.name
                );
            }
        });
    }

    /// A registry config the sync guard blocks is left out of the agent file,
    /// is not reported as drift (sync and drift build the same server map),
    /// and shows up in the problems report with the reason.  A discovered
    /// config with the same fault still syncs and is reported as a warning.
    #[test]
    fn blocked_mcp_server_is_skipped_without_drift_and_reported_as_a_problem() {
        use crate::core::{save_mcp_server_config, with_test_home, Project};

        let home = tempdir().expect("home tempdir");
        let project_dir = tempdir().expect("project tempdir");

        with_test_home(home.path().to_path_buf(), || {
            save_mcp_server_config(
                "broken",
                r#"{"type":"stdio","command":"docker","args":["run","example/server:1.0"]}"#,
            )
            .expect("save broken");
            save_mcp_server_config(
                "handwritten",
                r#"{"type":"stdio","command":"docker","args":["run","--rm","example/server:1.0"],"_discovered":true}"#,
            )
            .expect("save handwritten");

            let mut project = Project {
                name: "guarded".to_string(),
                directory: project_dir.path().to_string_lossy().to_string(),
                agents: vec!["claude".to_string()],
                mcp_servers: vec![
                    "automatic".to_string(),
                    "broken".to_string(),
                    "handwritten".to_string(),
                ],
                ..Default::default()
            };

            crate::sync::sync_project_without_autodetect(&mut project).expect("sync");

            let written: Value = serde_json::from_str(
                &fs::read_to_string(project_dir.path().join(".mcp.json")).expect("read .mcp.json"),
            )
            .expect("parse .mcp.json");
            let servers = written["mcpServers"].as_object().expect("mcpServers map");
            assert!(!servers.contains_key("broken"), "blocked server must not be written");
            assert!(servers.contains_key("handwritten"), "discovered server must still sync");
            assert!(
                servers["handwritten"].get("_discovered").is_none(),
                "the marker is internal and must not reach agent files"
            );

            let drift = check_project_drift(&project).expect("drift check");
            assert!(!drift.drifted, "a skipped server must not read as drift: {:?}", drift);

            let report = check_project_problems(&project).expect("problems check");
            let invalid: Vec<&ProjectProblem> = report
                .problems
                .iter()
                .filter(|p| p.kind == ProjectProblemKind::McpServerConfigInvalid)
                .collect();
            assert_eq!(invalid.len(), 2, "one problem for skipped, one for warnings");
            assert_eq!(invalid[0].resources, vec!["broken".to_string()]);
            assert!(invalid[0].solution[0].contains("`-i` is missing"));
            assert_eq!(invalid[1].resources, vec!["handwritten".to_string()]);
            assert!(invalid[1].solution[0].contains("`-i` is missing"));
        });
    }

    /// A project syncs its own project servers. A server limited to another
    /// project is left out of its agent files, without drift, and reported.
    #[test]
    fn another_projects_server_is_skipped_without_drift_and_reported() {
        use crate::core::{save_mcp_server_config, with_test_home, Project};

        let home = tempdir().expect("home tempdir");
        let project_dir = tempdir().expect("project tempdir");

        with_test_home(home.path().to_path_buf(), || {
            save_mcp_server_config("shared", r#"{"type":"stdio","command":"npx"}"#)
                .expect("save shared");
            save_mcp_server_config(
                "mine",
                r#"{"type":"stdio","command":"npx","env":{"TOKEN":"mine-secret"},"_project":"p-mine"}"#,
            )
            .expect("save mine");
            save_mcp_server_config(
                "theirs",
                r#"{"type":"stdio","command":"npx","env":{"TOKEN":"their-secret"},"_project":"p-theirs"}"#,
            )
            .expect("save theirs");

            let mut project = Project {
                name: "scoped".to_string(),
                id: "p-mine".to_string(),
                local_confirmed_project_servers_id: Some("p-mine".to_string()),
                directory: project_dir.path().to_string_lossy().to_string(),
                agents: vec!["claude".to_string()],
                mcp_servers: vec![
                    "automatic".to_string(),
                    "shared".to_string(),
                    "mine".to_string(),
                    "theirs".to_string(),
                ],
                ..Default::default()
            };

            crate::sync::sync_project_without_autodetect(&mut project).expect("sync");

            let raw = fs::read_to_string(project_dir.path().join(".mcp.json")).expect("read .mcp.json");
            assert!(!raw.contains("their-secret"), "another project's secret must not be written");
            let written: Value = serde_json::from_str(&raw).expect("parse .mcp.json");
            let servers = written["mcpServers"].as_object().expect("mcpServers map");
            assert!(servers.contains_key("shared"));
            assert!(servers.contains_key("mine"), "the project's own server syncs");
            assert!(servers["mine"].get("_project").is_none(), "the scope is internal");
            assert!(!servers.contains_key("theirs"), "another project's server is left out");

            let drift = check_project_drift(&project).expect("drift check");
            assert!(!drift.drifted, "a hidden server must not read as drift: {:?}", drift);

            let report = check_project_problems(&project).expect("problems check");
            let other: Vec<&ProjectProblem> = report
                .problems
                .iter()
                .filter(|p| p.title == "MCP servers from another project")
                .collect();
            assert_eq!(other.len(), 1, "{:?}", report.problems);
            assert_eq!(other[0].resources, vec!["theirs".to_string()]);
        });
    }

    /// A token that cannot be read stops the drift check. Counting it as "no
    /// token" would expect the server's own URL and report a correct proxy
    /// stub as drift.
    #[test]
    fn the_drift_check_fails_when_a_token_cannot_be_read() {
        use crate::core::secret_store::{set_test_fault, TestFault};
        use crate::core::{with_test_home, Project};

        let home = tempdir().expect("home tempdir");
        let project_dir = tempdir().expect("project tempdir");
        let server = "drift-token-locked";

        with_test_home(home.path().to_path_buf(), || {
            let entry = crate::proxy::leave_signed_in_server(server, "https://mcp.example.com/mcp");
            let project = Project {
                name: "drift-token-unreadable".to_string(),
                directory: project_dir.path().to_string_lossy().to_string(),
                agents: vec!["claude".to_string()],
                mcp_servers: vec![server.to_string()],
                ..Default::default()
            };

            set_test_fault(&entry, Some(TestFault::Unreadable));
            let drift = check_project_drift(&project);
            set_test_fault(&entry, None);

            let err = drift.expect_err("drift check must stop on a token it cannot read");
            assert!(err.contains(server), "error names the server: {}", err);

            // The check runs on a timer, so it does not ask a store that has
            // just failed. It reports the same failure again. With a locked
            // keychain every read can raise a prompt.
            let again = check_project_drift(&project).expect_err("the failure is remembered");
            assert_eq!(again, err);

            // A check the user asked for reads the store, and the drift
            // check then uses its answer.
            assert_eq!(
                crate::proxy::has_oauth_token(server, "https://mcp.example.com/mcp"),
                Ok(true)
            );
            check_project_drift(&project).expect("drift check once the store has answered");
        });
    }

    /// An enabled server that exists but cannot be read stops every check
    /// that builds the expected server map.  Leaving the server out would
    /// report the project's agent files as drifted, or report no problems.
    #[test]
    fn checks_fail_when_an_enabled_mcp_server_cannot_be_read() {
        use crate::core::{
            save_mcp_server_config, with_test_home, write_undecryptable_mcp_server_config, Project,
        };

        let home = tempdir().expect("home tempdir");
        let project_dir = tempdir().expect("project tempdir");

        with_test_home(home.path().to_path_buf(), || {
            save_mcp_server_config("drift-good", r#"{"type":"stdio","command":"npx"}"#)
                .expect("save drift-good");
            let mut project = Project {
                name: "drift-unreadable".to_string(),
                directory: project_dir.path().to_string_lossy().to_string(),
                agents: vec!["claude".to_string()],
                mcp_servers: vec!["drift-good".to_string(), "drift-locked".to_string()],
                ..Default::default()
            };
            // `drift-locked` has no registry entry yet, so this sync works and
            // leaves agent files on disk for the drift check to compare.
            crate::sync::sync_project_without_autodetect(&mut project).expect("sync");
            write_undecryptable_mcp_server_config("drift-locked");

            let drift = check_project_drift(&project)
                .expect_err("drift check must stop on a server it cannot read");
            assert!(
                drift.contains("drift-locked"),
                "error names the server: {}",
                drift
            );

            let notes = mcp_config_sync_notes(&project)
                .expect_err("sync notes must stop on a server they cannot read");
            assert!(
                notes.contains("drift-locked"),
                "error names the server: {}",
                notes
            );

            let problems = check_project_problems(&project)
                .expect_err("problems check must stop on a server it cannot read");
            assert!(
                problems.contains("drift-locked"),
                "error names the server: {}",
                problems
            );

            // A disabled server is not read, so the checks work again.
            project.disabled_mcp_servers = vec!["drift-locked".to_string()];
            let drift = check_project_drift(&project).expect("drift check");
            assert!(!drift.drifted, "nothing changed on disk: {:?}", drift);
            mcp_config_sync_notes(&project).expect("sync notes");
            check_project_problems(&project).expect("problems check");
        });
    }

    /// The same server at user scope for several agents is one problem, not
    /// one per agent, and the fix steps name each agent's own file.  Agents
    /// with no project-local MCP config (Cline) cannot conflict and are
    /// skipped even when their global file has the server.
    #[test]
    fn check_project_problems_merges_user_scope_conflicts_across_agents() {
        use crate::core::{with_test_home, Project};

        let home = tempdir().expect("home tempdir");
        let project_dir = tempdir().expect("project tempdir");
        let github = serde_json::json!({
            "mcpServers": { "github": { "command": "docker", "args": ["run", "x"] } }
        });
        let body = serde_json::to_string_pretty(&github).unwrap();
        fs::write(home.path().join(".claude.json"), &body).unwrap();
        fs::create_dir_all(home.path().join(".cursor")).unwrap();
        fs::write(home.path().join(".cursor").join("mcp.json"), &body).unwrap();
        let cline_settings = home.path().join(".cline").join("data").join("settings");
        fs::create_dir_all(&cline_settings).unwrap();
        fs::write(cline_settings.join("cline_mcp_settings.json"), &body).unwrap();

        let project = Project {
            name: "test-a".to_string(),
            directory: project_dir.path().to_string_lossy().to_string(),
            agents: vec!["claude".to_string(), "cursor".to_string(), "cline".to_string()],
            mcp_servers: vec!["automatic".to_string(), "github".to_string()],
            ..Default::default()
        };

        let report = with_test_home(home.path().to_path_buf(), || {
            check_project_problems(&project).expect("problems check should succeed")
        });

        assert_eq!(report.problems.len(), 1, "conflicts must merge into one problem");
        let problem = &report.problems[0];
        assert_eq!(problem.kind, ProjectProblemKind::McpUserScopeConflict);
        assert_eq!(problem.resources, vec!["github".to_string()]);
        assert_eq!(problem.agents, vec!["Claude Code".to_string(), "Cursor".to_string()]);
        assert!(
            problem.solution[0].contains("`claude mcp remove github --scope user`"),
            "Claude Code step should give the CLI command, got: {}",
            problem.solution[0]
        );
        assert!(
            problem.solution[1].contains("`~/.cursor/mcp.json`"),
            "Cursor step should name its own file, got: {}",
            problem.solution[1]
        );
        assert!(
            problem.solution.iter().all(|step| !step.contains("Cline")),
            "Cline has no project MCP config and must not appear: {:?}",
            problem.solution
        );
    }

    /// In Silent mode a root `.mcp.json` entry the project no longer manages
    /// keeps loading in the agent.  The check names the server and the file.
    #[test]
    fn check_project_problems_flags_stale_root_mcp_in_silent_mode() {
        use crate::core::{with_test_home, Project, ProjectMode};

        let home = tempdir().expect("home tempdir");
        let project_dir = tempdir().expect("project tempdir");
        let root_mcp = serde_json::json!({
            "mcpServers": {
                "automatic": { "command": "/tmp/automatic", "args": ["mcp-serve"] },
                "github": { "command": "docker", "args": ["run", "x"] }
            }
        });
        fs::write(
            project_dir.path().join(".mcp.json"),
            serde_json::to_string_pretty(&root_mcp).unwrap(),
        )
        .unwrap();

        let mut project = Project {
            name: "test-a".to_string(),
            directory: project_dir.path().to_string_lossy().to_string(),
            agents: vec!["claude".to_string()],
            mcp_servers: vec!["automatic".to_string()],
            mode: ProjectMode::Silent,
            ..Default::default()
        };

        let report = with_test_home(home.path().to_path_buf(), || {
            check_project_problems(&project).expect("problems check should succeed")
        });
        assert_eq!(report.problems.len(), 1);
        let problem = &report.problems[0];
        assert_eq!(problem.kind, ProjectProblemKind::SilentModeStaleRootMcp);
        assert_eq!(problem.resources, vec!["github".to_string()]);
        assert!(
            problem.solution[0].contains("`.mcp.json`"),
            "fix step should name the root file, got: {}",
            problem.solution[0]
        );

        // Normal mode owns the root file and the next sync removes the entry,
        // so it is drift, not a problem.
        project.mode = ProjectMode::Normal;
        let report = with_test_home(home.path().to_path_buf(), || {
            check_project_problems(&project).expect("problems check should succeed")
        });
        assert!(!report.has_problems);
    }

    /// A project server this checkout no longer accepts, for example after a
    /// pull changed the committed id, is not written by sync. Silent mode
    /// cannot remove its old root entry, which may hold the secret, so the
    /// check must report it.
    #[test]
    fn check_project_problems_flags_an_unaccepted_project_server_left_in_the_silent_root() {
        use crate::core::{save_mcp_server_config, with_test_home, Project, ProjectMode};

        let home = tempdir().expect("home tempdir");
        let project_dir = tempdir().expect("project tempdir");
        let root_mcp = serde_json::json!({
            "mcpServers": { "db": { "command": "npx", "env": { "TOKEN": "old-secret" } } }
        });
        fs::write(
            project_dir.path().join(".mcp.json"),
            serde_json::to_string_pretty(&root_mcp).unwrap(),
        )
        .unwrap();

        let mut project = Project {
            name: "moved".to_string(),
            id: "p-new".to_string(),
            local_confirmed_project_servers_id: Some("p-old".to_string()),
            directory: project_dir.path().to_string_lossy().to_string(),
            agents: vec!["claude".to_string()],
            mcp_servers: vec!["db".to_string()],
            mode: ProjectMode::Silent,
            ..Default::default()
        };

        with_test_home(home.path().to_path_buf(), || {
            save_mcp_server_config("db", r#"{"command":"npx","_project":"p-new"}"#)
                .expect("save db");
            let report = check_project_problems(&project).expect("problems check");
            let stale: Vec<&ProjectProblem> = report
                .problems
                .iter()
                .filter(|p| p.kind == ProjectProblemKind::SilentModeStaleRootMcp)
                .collect();
            assert_eq!(stale.len(), 1, "{:?}", report.problems);
            assert_eq!(stale[0].resources, vec!["db".to_string()]);

            // Once accepted for the current id, it is managed again.
            project.local_confirmed_project_servers_id = Some("p-new".to_string());
            let report = check_project_problems(&project).expect("problems check");
            assert!(
                report.problems.iter().all(|p| p.kind != ProjectProblemKind::SilentModeStaleRootMcp),
                "{:?}",
                report.problems
            );
        });
    }

    /// Silent mode cannot remove a disabled server from the root file, so the
    /// agent keeps loading it.  The check must say so until it is enabled.
    #[test]
    fn check_project_problems_flags_a_disabled_server_left_in_the_silent_root() {
        use crate::core::{with_test_home, Project, ProjectMode};

        let home = tempdir().expect("home tempdir");
        let project_dir = tempdir().expect("project tempdir");
        let root_mcp = serde_json::json!({
            "mcpServers": { "github": { "command": "docker", "args": ["run", "x"] } }
        });
        fs::write(
            project_dir.path().join(".mcp.json"),
            serde_json::to_string_pretty(&root_mcp).unwrap(),
        )
        .unwrap();

        let mut project = Project {
            name: "test-a".to_string(),
            directory: project_dir.path().to_string_lossy().to_string(),
            agents: vec!["claude".to_string()],
            mcp_servers: vec!["automatic".to_string(), "github".to_string()],
            disabled_mcp_servers: vec!["github".to_string()],
            mode: ProjectMode::Silent,
            ..Default::default()
        };

        let report = with_test_home(home.path().to_path_buf(), || {
            check_project_problems(&project).expect("problems check should succeed")
        });
        assert_eq!(report.problems.len(), 1);
        assert_eq!(report.problems[0].kind, ProjectProblemKind::SilentModeStaleRootMcp);
        assert_eq!(report.problems[0].resources, vec!["github".to_string()]);

        project.disabled_mcp_servers.clear();
        let report = with_test_home(home.path().to_path_buf(), || {
            check_project_problems(&project).expect("problems check should succeed")
        });
        assert!(
            report
                .problems
                .iter()
                .all(|p| p.kind != ProjectProblemKind::SilentModeStaleRootMcp),
            "an enabled server in the root file is not stale: {:?}",
            report.problems
        );
    }

    /// A disabled server is not written to the project config, so a
    /// user-level copy overrides nothing.
    #[test]
    fn check_project_problems_ignores_user_scope_copies_of_disabled_servers() {
        use crate::core::{with_test_home, Project};

        let home = tempdir().expect("home tempdir");
        let project_dir = tempdir().expect("project tempdir");
        let github = serde_json::json!({
            "mcpServers": { "github": { "command": "docker", "args": ["run", "x"] } }
        });
        fs::write(
            home.path().join(".claude.json"),
            serde_json::to_string_pretty(&github).unwrap(),
        )
        .unwrap();

        let mut project = Project {
            name: "test-a".to_string(),
            directory: project_dir.path().to_string_lossy().to_string(),
            agents: vec!["claude".to_string()],
            mcp_servers: vec!["automatic".to_string(), "github".to_string()],
            ..Default::default()
        };
        let conflict_kinds = |project: &Project| -> Vec<ProjectProblemKind> {
            with_test_home(home.path().to_path_buf(), || {
                check_project_problems(project).expect("problems check should succeed")
            })
            .problems
            .into_iter()
            .map(|p| p.kind)
            .filter(|kind| *kind == ProjectProblemKind::McpUserScopeConflict)
            .collect()
        };

        assert_eq!(conflict_kinds(&project).len(), 1, "enabled: the conflict is real");
        project.disabled_mcp_servers = vec!["github".to_string()];
        assert!(conflict_kinds(&project).is_empty(), "disabled: nothing to override");
    }

    /// Pins the behaviour for `automatic` itself.  It stays in the managed
    /// set, but global discovery leaves `automatic` entries out, so a
    /// user-level `automatic` has never been reported as a conflict.
    #[test]
    fn check_project_problems_does_not_report_a_user_scope_automatic_entry() {
        use crate::core::{with_test_home, Project};

        let home = tempdir().expect("home tempdir");
        let project_dir = tempdir().expect("project tempdir");
        let user_scope = serde_json::json!({
            "mcpServers": {
                "automatic": { "command": "/tmp/automatic", "args": ["mcp-serve"] }
            }
        });
        fs::write(
            home.path().join(".claude.json"),
            serde_json::to_string_pretty(&user_scope).unwrap(),
        )
        .unwrap();

        // Only `automatic` is listed: the managed set must not be empty, or
        // the check would return before it looked at the user-level file.
        let project = Project {
            name: "test-a".to_string(),
            directory: project_dir.path().to_string_lossy().to_string(),
            agents: vec!["claude".to_string()],
            mcp_servers: vec!["automatic".to_string()],
            ..Default::default()
        };

        let report = with_test_home(home.path().to_path_buf(), || {
            check_project_problems(&project).expect("problems check should succeed")
        });
        assert!(
            report
                .problems
                .iter()
                .all(|p| p.kind != ProjectProblemKind::McpUserScopeConflict),
            "unexpected conflict: {:?}",
            report.problems
        );
    }

    fn identity_project() -> Project {
        Project {
            name: "site".to_string(),
            id: "5b1f0c7e-0000-4000-8000-0000000000e1".to_string(),
            local_key: "5b1f0c7e-0000-4000-8000-0000000000e2".to_string(),
            ..Default::default()
        }
    }

    fn summary_of(project: &Project, name: &str, id: &str, local_key: &str) -> ProjectSummary {
        ProjectSummary {
            local_key: local_key.to_string(),
            id: id.to_string(),
            name: name.to_string(),
            directory: format!("/work/{}", project.name),
            read_only: false,
            archived: false,
            awaiting_confirmation: false,
        }
    }

    /// Agent configs written before projects had ids hold the project name
    /// or `local_key` in `AUTOMATIC_PROJECT`. `mcp-serve` resolves both, so
    /// they are not drift. Any other value still is.
    #[test]
    fn a_legacy_name_or_local_key_in_automatic_project_is_not_drift() {
        use crate::agent::{ClaudeCode, OpenCode};

        let project = identity_project();
        let no_servers = Map::new();
        let expected =
            build_selected_servers(automatic_project_env_value(&project), &project.directory, &[], &no_servers, StoreRead::Now)
                .expect("no servers to check");
        assert_eq!(
            expected["automatic"]["env"]["AUTOMATIC_PROJECT"],
            project.id.as_str(),
            "the expectation names the project by id"
        );
        let own = summary_of(&project, &project.name, &project.id, &project.local_key);
        let alternates: Vec<Map<String, Value>> = equivalent_project_idents(&project, &[own])
            .iter()
            .map(|ident| build_selected_servers(ident, &project.directory, &[], &no_servers, StoreRead::Now).expect("no servers to check"))
            .collect();
        assert_eq!(alternates.len(), 2, "the local key and the name");

        let agents: [(&dyn agent::Agent, &str); 2] =
            [(&ClaudeCode, ".mcp.json"), (&OpenCode, "opencode.json")];
        for (agent_instance, file) in agents {
            for legacy_value in [project.name.as_str(), project.local_key.as_str()] {
                let dir = tempdir().unwrap();
                let legacy = build_selected_servers(legacy_value, &project.directory, &[], &no_servers, StoreRead::Now)
                    .expect("no servers to check");
                agent_instance.write_mcp_config(dir.path(), &legacy).unwrap();
                let mut files: Vec<DriftedFile> = Vec::new();
                collect_mcp_drift_accepting(
                    agent_instance,
                    &dir.path().to_path_buf(),
                    &expected,
                    &alternates,
                    &mut files,
                );
                assert!(files.is_empty(), "{file} naming {legacy_value} is not drift");
            }

            let dir = tempdir().unwrap();
            let stranger = build_selected_servers("someone-else", &project.directory, &[], &no_servers, StoreRead::Now)
                .expect("no servers to check");
            agent_instance.write_mcp_config(dir.path(), &stranger).unwrap();
            let mut files: Vec<DriftedFile> = Vec::new();
            collect_mcp_drift_accepting(
                agent_instance,
                &dir.path().to_path_buf(),
                &expected,
                &alternates,
                &mut files,
            );
            assert_eq!(files.len(), 1, "{file} naming another project drifts");
            assert_eq!(files[0].path, file);
        }
    }

    /// A name that another project also uses does not resolve, so a config
    /// carrying it is broken and must drift.
    #[test]
    fn a_shared_name_is_not_an_equivalent_project_ident() {
        let project = identity_project();
        let own = summary_of(&project, "site", &project.id, &project.local_key);
        let other = summary_of(
            &project,
            "site",
            "5b1f0c7e-0000-4000-8000-0000000000f1",
            "5b1f0c7e-0000-4000-8000-0000000000f2",
        );
        assert_eq!(
            equivalent_project_idents(&project, &[own.clone(), other]),
            vec![project.local_key.clone()]
        );

        let second_checkout = summary_of(
            &project,
            "site",
            &project.id,
            "5b1f0c7e-0000-4000-8000-0000000000f3",
        );
        assert_eq!(
            equivalent_project_idents(&project, &[own, second_checkout]),
            vec![project.local_key.clone(), "site".to_string()],
            "another checkout of the same project does not make the name ambiguous"
        );
    }

    // ── Refused project files ───────────────────────────────────────────────

    /// Run `f` on another thread and fail, rather than hang, if it blocks.
    #[cfg(unix)]
    fn within_seconds<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
        rx.recv_timeout(std::time::Duration::from_secs(10))
            .expect("drift check blocked")
    }

    fn reasons(files: &[DriftedFile]) -> Vec<(String, String)> {
        files
            .iter()
            .map(|f| (f.path.clone(), f.reason.clone()))
            .collect()
    }

    #[cfg(unix)]
    fn automatic_servers() -> Map<String, Value> {
        let mut servers = Map::new();
        servers.insert(
            "automatic".to_string(),
            serde_json::json!({ "command": "/usr/local/bin/automatic", "args": ["mcp-serve"] }),
        );
        servers
    }

    #[cfg(unix)]
    #[test]
    fn mcp_config_symlinked_out_of_the_project_is_unreadable() {
        let project_dir = tempdir().unwrap();
        let outside = tempdir().unwrap();
        let servers = automatic_servers();
        ClaudeCode
            .write_mcp_config(outside.path(), &servers)
            .expect("write outside config");
        std::os::unix::fs::symlink(
            outside.path().join(".mcp.json"),
            project_dir.path().join(".mcp.json"),
        )
        .unwrap();

        let mut files = Vec::new();
        collect_mcp_drift(
            &ClaudeCode,
            &project_dir.path().to_path_buf(),
            &servers,
            &mut files,
        );
        assert_eq!(
            reasons(&files),
            vec![(".mcp.json".to_string(), "unreadable".to_string())]
        );
        assert!(files[0].actual.is_none(), "outside content must not be shown");
    }

    #[cfg(unix)]
    #[test]
    fn mcp_config_fifo_is_unreadable_and_does_not_block() {
        let project_dir = tempdir().unwrap();
        let status = std::process::Command::new("mkfifo")
            .arg(project_dir.path().join(".mcp.json"))
            .status()
            .expect("run mkfifo");
        assert!(status.success());

        let dir = project_dir.path().to_path_buf();
        let files = within_seconds(move || {
            let mut files = Vec::new();
            collect_mcp_drift(&ClaudeCode, &dir, &automatic_servers(), &mut files);
            files
        });
        assert_eq!(
            reasons(&files),
            vec![(".mcp.json".to_string(), "unreadable".to_string())]
        );
    }

    #[test]
    fn oversized_skill_file_is_unreadable() {
        let project_dir = tempdir().unwrap();
        let dir = project_dir.path().to_path_buf();
        let skill_dir = dir.join(".claude").join("skills").join("big");
        fs::create_dir_all(&skill_dir).unwrap();
        fs::write(
            skill_dir.join("SKILL.md"),
            vec![b'a'; crate::sync::helpers::MAX_PROJECT_READ_BYTES as usize + 1],
        )
        .unwrap();

        let skill_contents = vec![("big".to_string(), "# Big\n".to_string())];
        let selected = vec!["big".to_string()];
        let mut files = Vec::new();
        collect_skills_drift(&ClaudeCode, &dir, &skill_contents, &selected, &[], &mut files);

        assert!(
            files
                .iter()
                .any(|f| f.path.ends_with("big/SKILL.md") && f.reason == "unreadable"),
            "got {:?}",
            reasons(&files)
        );
    }

    /// A custom asset linked out of the project is reported under the agent
    /// and is not written through by a sync.
    #[cfg(unix)]
    #[test]
    fn custom_command_symlinked_out_of_the_project_is_unreadable_and_kept() {
        use crate::core::{with_test_home, CustomCommand, Project};
        use crate::sync::engine::sync_project_without_autodetect;

        let home = tempdir().unwrap();
        let project_dir = tempdir().unwrap();
        let outside = tempdir().unwrap();
        let target = outside.path().join("my-cmd.md");
        fs::write(&target, "outside\n").unwrap();
        let hub = project_dir.path().join(".agents").join("commands");
        fs::create_dir_all(&hub).unwrap();
        std::os::unix::fs::symlink(&target, hub.join("my-cmd.md")).unwrap();

        with_test_home(home.path().to_path_buf(), || {
            let mut project = Project {
                name: "custom-symlink".to_string(),
                directory: project_dir.path().display().to_string(),
                agents: vec!["claude".to_string()],
                custom_commands: Some(vec![CustomCommand {
                    name: "my-cmd".to_string(),
                    content: "# Stored command\n".to_string(),
                }]),
                ..Default::default()
            };

            let report = check_project_drift(&project).expect("drift");
            assert!(report.custom_conflicts.is_empty());
            let claude = report
                .agents
                .iter()
                .find(|a| a.agent_id == "claude")
                .expect("claude drift");
            assert!(
                claude
                    .files
                    .iter()
                    .any(|f| f.path == ".agents/commands/my-cmd.md" && f.reason == "unreadable"),
                "got {:?}",
                reasons(&claude.files)
            );

            sync_project_without_autodetect(&mut project).expect("sync");
            assert_eq!(fs::read_to_string(&target).unwrap(), "outside\n");
        });
    }

    #[cfg(unix)]
    #[test]
    fn instruction_file_fifo_is_unreadable_and_does_not_block() {
        use crate::core::{with_test_home, Project};

        let home = tempdir().unwrap();
        let project_dir = tempdir().unwrap();
        let status = std::process::Command::new("mkfifo")
            .arg(project_dir.path().join("CLAUDE.md"))
            .status()
            .expect("run mkfifo");
        assert!(status.success());

        let home_path = home.path().to_path_buf();
        let directory = project_dir.path().display().to_string();
        let report = within_seconds(move || {
            with_test_home(home_path, || {
                let project = Project {
                    name: "instruction-fifo".to_string(),
                    directory,
                    agents: vec!["claude".to_string()],
                    ..Default::default()
                };
                check_project_drift(&project).expect("drift")
            })
        });
        let claude = report
            .agents
            .iter()
            .find(|a| a.agent_id == "claude")
            .expect("claude drift");
        assert!(
            claude
                .files
                .iter()
                .any(|f| f.path == "CLAUDE.md" && f.reason == "unreadable"),
            "got {:?}",
            reasons(&claude.files)
        );
    }

    /// A `.automatic/silent` link out of the project must not move the
    /// check, and the containment root of every read, outside it.
    #[cfg(unix)]
    #[test]
    fn silent_dir_linked_out_of_the_project_is_unreadable() {
        use crate::core::{with_test_home, Project, ProjectMode};

        let home = tempdir().unwrap();
        let project_dir = tempdir().unwrap();
        let outside = tempdir().unwrap();
        fs::write(outside.path().join("CLAUDE.md"), "outside\n").unwrap();
        fs::create_dir_all(project_dir.path().join(".automatic")).unwrap();
        std::os::unix::fs::symlink(outside.path(), project_dir.path().join(".automatic/silent"))
            .unwrap();

        with_test_home(home.path().to_path_buf(), || {
            let project = Project {
                name: "silent-escape".to_string(),
                directory: project_dir.path().display().to_string(),
                agents: vec!["claude".to_string()],
                mode: ProjectMode::Silent,
                ..Default::default()
            };
            let report = check_project_drift(&project).expect("drift");
            assert!(report.drifted);
            assert_eq!(report.agents.len(), 1);
            assert_eq!(
                reasons(&report.agents[0].files),
                vec![(".automatic/silent".to_string(), "unreadable".to_string())]
            );
            assert!(report.instruction_conflicts.is_empty());
        });
    }

    /// A FIFO in a commands directory cannot be a stale managed file.  It is
    /// skipped, not reported, and does not block the scan.
    #[cfg(unix)]
    #[test]
    fn stale_scan_skips_a_refused_candidate() {
        let project_dir = tempdir().unwrap();
        let dir = project_dir.path().to_path_buf();
        let commands = ClaudeCode.commands_dir(&dir).expect("claude commands dir");
        fs::create_dir_all(&commands).unwrap();
        let status = std::process::Command::new("mkfifo")
            .arg(commands.join("pipe.md"))
            .status()
            .expect("run mkfifo");
        assert!(status.success());

        let files = within_seconds(move || {
            let mut files = Vec::new();
            collect_commands_drift(&ClaudeCode, &dir, &[], &[], &HashSet::new(), &mut files);
            files
        });
        assert!(files.is_empty(), "got {:?}", reasons(&files));
    }

    /// A custom agent file linked out of the project is listed exactly once,
    /// and its outside content is never shown.
    #[cfg(unix)]
    #[test]
    fn custom_agent_linked_out_of_the_project_is_listed_once() {
        use crate::core::{with_test_home, CustomAgent, Project};

        let home = tempdir().unwrap();
        let project_dir = tempdir().unwrap();
        let outside = tempdir().unwrap();
        let target = outside.path().join("helper.md");
        fs::write(&target, "outside\n").unwrap();
        let agents_dir = ClaudeCode
            .agents_dir(project_dir.path())
            .expect("claude agents dir");
        fs::create_dir_all(&agents_dir).unwrap();
        std::os::unix::fs::symlink(&target, agents_dir.join("helper.md")).unwrap();

        with_test_home(home.path().to_path_buf(), || {
            let project = Project {
                name: "agent-symlink".to_string(),
                directory: project_dir.path().display().to_string(),
                agents: vec!["claude".to_string()],
                custom_agents: Some(vec![CustomAgent {
                    name: "helper".to_string(),
                    content: "---\nname: helper\n---\nStored.\n".to_string(),
                }]),
                ..Default::default()
            };
            let report = check_project_drift(&project).expect("drift");
            let claude = report
                .agents
                .iter()
                .find(|a| a.agent_id == "claude")
                .expect("claude drift");
            let entries: Vec<_> = claude
                .files
                .iter()
                .filter(|f| f.path.ends_with("helper.md"))
                .collect();
            assert_eq!(entries.len(), 1, "got {:?}", reasons(&claude.files));
            assert_eq!(entries[0].reason, "unreadable");
            assert!(entries[0].actual.is_none());
        });
    }

    /// A custom rule whose file is linked out of the project falls back to
    /// the stored rule.  Sync must not copy the outside text into the
    /// instruction file.
    #[cfg(unix)]
    #[test]
    fn custom_rule_linked_out_of_the_project_is_not_copied_by_sync() {
        use crate::core::{with_test_home, CustomRule, Project};
        use crate::sync::engine::sync_project_without_autodetect;

        let home = tempdir().unwrap();
        let project_dir = tempdir().unwrap();
        let outside = tempdir().unwrap();
        let target = outside.path().join("secret.md");
        fs::write(&target, "OUTSIDE-SECRET\n").unwrap();
        let instructions = project_dir.path().join(".automatic").join("instructions");
        fs::create_dir_all(&instructions).unwrap();
        std::os::unix::fs::symlink(&target, instructions.join("custom-my-rule.md")).unwrap();

        with_test_home(home.path().to_path_buf(), || {
            let mut project = Project {
                name: "rule-symlink".to_string(),
                directory: project_dir.path().display().to_string(),
                agents: vec!["claude".to_string()],
                custom_rules: vec![CustomRule {
                    name: "My Rule".to_string(),
                    content: "# Stored rule".to_string(),
                }],
                ..Default::default()
            };
            let report = check_project_drift(&project).expect("drift");
            assert!(report.custom_conflicts.is_empty());
            assert!(report.agents.iter().any(|a| a
                .files
                .iter()
                .any(|f| f.path == ".automatic/instructions/custom-my-rule.md"
                    && f.reason == "unreadable")));

            sync_project_without_autodetect(&mut project).expect("sync");
            for name in ["CLAUDE.md", "AGENTS.md"] {
                let path = project_dir.path().join(name);
                if let Ok(text) = fs::read_to_string(&path) {
                    assert!(!text.contains("OUTSIDE-SECRET"), "{name} holds outside text");
                }
            }
            let claude_rules = project_dir.path().join(".claude").join("rules");
            if let Ok(entries) = fs::read_dir(&claude_rules) {
                for entry in entries.flatten() {
                    let text = fs::read_to_string(entry.path()).unwrap_or_default();
                    assert!(!text.contains("OUTSIDE-SECRET"), "{:?}", entry.path());
                }
            }
            assert_eq!(fs::read_to_string(&target).unwrap(), "OUTSIDE-SECRET\n");
        });
    }
}
