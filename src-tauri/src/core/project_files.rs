use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

use crate::agent;

use super::*;

// ── Project Files ────────────────────────────────────────────────────────────

/// `true` when `filename` can name a file inside a project folder: a
/// relative path such as `CLAUDE.md` or `.junie/AGENTS.md`.
///
/// Template `project_files` names arrive by cloud sync and remote import, so
/// another machine controls them.  `Path::join` replaces the project folder
/// with an absolute name, and `..` climbs out of it.  So a name must be
/// plain parts joined by `/`:
///
/// - No part is empty, `.` or `..`.  An empty first part is a leading `/`.
/// - No `\` or `:` anywhere.  On Windows `\` is a separator, `C:x` is a
///   drive-relative path that `join` treats as absolute, and `a:b` names an
///   NTFS stream.  No agent instruction file uses either character.
/// - No control characters, NUL among them.
/// - No part ends in `.` or a space.  Windows drops those, so `CLAUDE.md.`
///   would quietly write `CLAUDE.md`.
/// - On Windows, no part is a device name such as `CON` or `com1.md`,
///   which opens the device instead of a file.
pub fn is_valid_project_file_path(filename: &str) -> bool {
    !filename.is_empty()
        && !filename.contains(['\\', ':'])
        && !filename.chars().any(char::is_control)
        && filename.split('/').all(|part| {
            !part.is_empty()
                && !part.ends_with(['.', ' '])
                && !(cfg!(windows) && is_windows_device_name(part))
        })
}

/// `Ok` when `filename` passes [`is_valid_project_file_path`].  The error
/// says what a project file name may not contain.
pub fn ensure_valid_project_file_path(filename: &str) -> Result<(), String> {
    if is_valid_project_file_path(filename) {
        Ok(())
    } else {
        Err(format!(
            "Project file name {filename:?} cannot be used. It must be a relative path such as \
             \"docs/README.md\", with no empty parts and no part that ends in '.' or a space, \
             and cannot contain '\\', ':' or control characters"
        ))
    }
}

fn legacy_clinerules_file_path(project_dir: &std::path::Path, filename: &str) -> Option<PathBuf> {
    if !filename.starts_with(".clinerules/") {
        return None;
    }

    let legacy_path = project_dir.join(".clinerules");
    legacy_path.is_file().then_some(legacy_path)
}

/// Read a project file from the project's directory, stripping any
/// Automatic-managed sections (skills markers) and rules sections.  Returns
/// the user-authored content only.
pub fn read_project_file(directory: &str, filename: &str) -> Result<String, String> {
    read_project_file_prepared(directory, filename, &|_, raw| raw)
}

/// [`read_project_file`], with `prepare` applied to the raw text of the file
/// it reads before the managed sections are stripped.  `prepare` gets the
/// path that was read, which is the legacy Cline path when that one was used.
/// The instruction preview uses it to see the file as it will be once sync
/// has run its earlier cleanup steps.
pub fn read_project_file_prepared(
    directory: &str,
    filename: &str,
    prepare: &dyn Fn(&std::path::Path, String) -> String,
) -> Result<String, String> {
    if directory.is_empty() {
        return Err("Project has no directory configured".into());
    }
    ensure_valid_project_file_path(filename)?;

    let project_dir = PathBuf::from(directory);
    let requested_path = project_dir.join(filename);
    let path = if requested_path.exists() {
        requested_path
    } else if let Some(legacy_path) = legacy_clinerules_file_path(&project_dir, filename) {
        legacy_path
    } else {
        return Ok(String::new());
    };

    if !path.exists() {
        return Ok(String::new());
    }
    if path.is_dir() {
        return Ok(String::new());
    }

    // Contained: a committed link out of the project must not show another
    // file's content in the editor, and a FIFO must not hang the read.
    let Some(content) = crate::sync::read_project_text(&project_dir, &path)? else {
        return Ok(String::new());
    };
    let content = prepare(&path, content);
    Ok(strip_rules_folder_section(&strip_index_section(
        &strip_groups_section(&strip_rules_section(&strip_managed_section(&content))),
    )))
}

/// Write a project file to the project's directory.  Writes exactly what the
/// user provides — the sync process will re-merge any managed sections (skills)
/// on the next sync run.
pub fn save_project_file(directory: &str, filename: &str, content: &str) -> Result<(), String> {
    if directory.is_empty() {
        return Err("Project has no directory configured".into());
    }

    let dir = PathBuf::from(directory);
    if !dir.exists() {
        return Err(format!("Directory '{}' does not exist", directory));
    }
    // Checked before anything is removed or written.  Template names reach
    // here from cloud sync and remote import.  A name that passes joins to a
    // path below `dir`.
    ensure_valid_project_file_path(filename)?;

    let path = dir.join(filename);
    if let Some(legacy_path) = legacy_clinerules_file_path(&dir, filename) {
        fs::remove_file(&legacy_path).map_err(|e| {
            format!(
                "Failed to remove legacy Cline instruction file '{}': {}",
                legacy_path.display(),
                e
            )
        })?;
    }
    if path.is_dir() {
        return Err(format!("Instruction path '{}' is a directory", filename));
    }
    crate::sync::write_project_file(&dir, &path, content)
}

/// The folder that holds `project`'s instruction files, as a string for the
/// `directory` argument of the read and write helpers here.  This is
/// `.automatic/silent/` in Silent mode, where sync writes them, and the
/// project folder otherwise.  Errors when the project has no folder, when
/// the Silent folder resolves outside the project, or when the path is not
/// UTF-8.  `create` makes a missing Silent folder.  A project with no
/// folder gets an empty string, which the helpers here refuse themselves.
pub fn instruction_files_dir(project: &Project, create: bool) -> Result<String, String> {
    if project.directory.is_empty() {
        return Ok(String::new());
    }
    let dir = crate::sync::checked_project_write_dir(project, create)?;
    dir.to_str()
        .map(str::to_string)
        .ok_or_else(|| format!("Folder '{}' is not valid UTF-8", dir.display()))
}

// ── Rule-aware project file writes ──────────────────────────────────────────

/// Save user content to the appropriate project instruction file(s), applying
/// rules according to the project's configuration.
///
/// This is the **single code path** for all rule-aware file saves.  It handles:
/// - Unified vs per-file instruction mode
/// - Routing Claude Code rules to `.claude/rules/` when that option is enabled
/// - Inline rule injection for all other agents
///
/// `filename` is either an actual filename (e.g. `"CLAUDE.md"`) or `"_unified"`
/// for unified-mode saves.
pub fn save_project_file_for_project(
    project: &Project,
    filename: &str,
    user_content: &str,
) -> Result<(), String> {
    let is_unified = filename == "_unified" || project.instruction_mode == "unified";

    // Resolve rules: project-level key ("_project") takes precedence over the
    // legacy per-file / unified keys so that saves are consistent with sync.
    // Mandatory rules (e.g. automatic-service) are always included.
    let rules: Vec<String> = with_gitignore_rule(
        ensure_automatic_rules(&if let Some(r) =
            project.file_rules.get("_project").filter(|v| !v.is_empty())
        {
            r.clone()
        } else {
            let rule_key = if is_unified { "_unified" } else { filename };
            project
                .file_rules
                .get(rule_key)
                .cloned()
                .unwrap_or_default()
        }),
        project.manage_gitignore,
    );

    // Collect inline custom rule content strings from the project.
    // These are project-scoped rules that don't live in the global registry.
    let custom_contents: Vec<String> = project
        .custom_rules
        .iter()
        .filter(|r| !r.content.trim().is_empty())
        .map(|r| r.content.clone())
        .collect();

    let target_files = if is_unified {
        collect_agent_filenames(project)
    } else {
        vec![filename.to_string()]
    };
    if is_agents_md_import(user_content) && target_files.iter().any(|f| f == AGENTS_MD) {
        // AGENTS.md would import itself, and Claude would lose its text.
        return Err(format!(
            "The text is only the @{AGENTS_MD} import line, which cannot be saved into \
             {AGENTS_MD}. Write the instructions themselves instead."
        ));
    }

    // In Silent mode the agent files live under `.automatic/silent/`, as in
    // sync, and the project root is never written.  The rules folder, the
    // index files and the snapshots stay under the real project folder,
    // where sync keeps them too.
    let write_dir = &instruction_files_dir(project, true)?;

    let mut dot_claude_synced = false;
    let mut cursor_mdc_synced = false;
    let custom_rule_structs: Vec<CustomRule> = project.custom_rules.clone();

    for f in &target_files {
        if is_claude_import_target(project, f) {
            // CLAUDE.md only imports AGENTS.md, whatever was submitted for
            // it.  The rules reach Claude through AGENTS.md.
            write_claude_agents_md_import(write_dir, f)?;
            let _ = save_instruction_snapshot(&project.directory, f, AGENTS_MD_IMPORT);
            continue;
        }
        if project_uses_rules_folder(project, f) {
            // Rules folder mode: rule files under .automatic/rules/ and a
            // block that lists them.  This save knows one file's rules
            // only, so it adds files and leaves pruning to sync.
            save_project_file(write_dir, f, user_content)?;
            sync_rules_to_rules_folder(&project.directory, &rules, false)?;
            inject_rules_folder_into_project_file(write_dir, f, &rules, &custom_contents)?;
        } else if project.instructions_index_mode
            && !project_uses_dot_claude_rules(project, f)
            && !project_uses_cursor_mdc_rules(project, f)
        {
            // Index mode: write rules to .automatic/instructions/ and inject an
            // index section into the main file instead of inlining rule content.
            // Claude is excluded here — it uses .claude/rules/ via the branch below.
            save_project_file(write_dir, f, user_content)?;
            sync_rules_to_automatic_instructions(
                &project.directory,
                &rules,
                &custom_rule_structs,
                &std::collections::HashSet::new(),
            )?;
            inject_index_into_project_file(write_dir, f, &rules, &custom_rule_structs)?;
        } else if project_uses_dot_claude_rules(project, f) {
            // Save with custom rules inline — global rules go to .claude/rules/.
            // Custom rules are always injected inline because they don't have a
            // machine name to use as a filename in .claude/rules/.
            save_project_file_with_rules_and_custom(
                write_dir,
                f,
                user_content,
                &[],
                &custom_contents,
            )?;
            if !dot_claude_synced {
                sync_rules_to_dot_claude_rules(write_dir, &rules)?;
                dot_claude_synced = true;
            }
        } else if project_uses_cursor_mdc_rules(project, f) {
            // Save with custom rules inline — global rules go to .cursor/rules/
            // as MDC files.  Custom rules stay inline (no machine name).
            save_project_file_with_rules_and_custom(
                write_dir,
                f,
                user_content,
                &[],
                &custom_contents,
            )?;
            if !cursor_mdc_synced && !rules.is_empty() {
                sync_rules_to_cursor_mdc_rules(write_dir, &rules)?;
                cursor_mdc_synced = true;
            }
        } else {
            save_project_file_with_rules_and_custom(
                write_dir,
                f,
                user_content,
                &rules,
                &custom_contents,
            )?;
        }

        // Persist a snapshot of the user content so drift detection can diff
        // against what Automatic last wrote, not just detect that a change occurred.
        let _ = save_instruction_snapshot(&project.directory, f, user_content);
    }

    Ok(())
}

// ── Instruction file snapshots ───────────────────────────────────────────────

/// Directory (relative to project root) where Automatic stores its snapshots.
const SNAPSHOT_DIR: &str = ".automatic/snapshots";

/// Persist `user_content` for `filename` into `<project>/.automatic/snapshots/<filename>`.
///
/// This is called every time Automatic writes an instruction file so that
/// drift detection can diff the on-disk content against what Automatic last wrote.
pub fn save_instruction_snapshot(
    directory: &str,
    filename: &str,
    user_content: &str,
) -> Result<(), String> {
    if directory.is_empty() {
        return Ok(());
    }
    let root = PathBuf::from(directory);
    let path = root.join(SNAPSHOT_DIR).join(filename);
    if let Some(legacy) = legacy_clinerules_snapshot_path(&root, filename) {
        // The old single-file snapshot sits where the new snapshot's parent
        // folder must go, so it has to go first.  Its content is stale: this
        // write replaces it.  The last part is a plain file, but a committed
        // `.automatic` link could still place it outside the project.
        if let Some(reason) = crate::sync::project_write_refusal(&root, &legacy) {
            return Err(format!(
                "Refusing to remove legacy Cline snapshot: {reason}"
            ));
        }
        fs::remove_file(&legacy).map_err(|e| {
            format!(
                "Failed to remove legacy Cline snapshot '{}': {}",
                legacy.display(),
                e
            )
        })?;
    }
    // Creates nested parents such as `.junie/` for `.junie/AGENTS.md`, and
    // refuses a committed `.automatic` link out of the project.
    crate::sync::write_project_file(&root, &path, user_content)
}

/// The snapshot Automatic kept for Cline's old single `.clinerules` file,
/// when it is still present for a `.clinerules/...` instruction file.  The
/// instruction file migration (see [`legacy_clinerules_file_path`]) moved the
/// file but left this snapshot behind, and it blocks the new snapshot path.
/// Checked without following links, so only a plain file inside the
/// snapshot folder is ever reported for removal.
fn legacy_clinerules_snapshot_path(
    project_dir: &std::path::Path,
    filename: &str,
) -> Option<PathBuf> {
    if !filename.starts_with(".clinerules/") {
        return None;
    }
    let legacy = project_dir.join(SNAPSHOT_DIR).join(".clinerules");
    fs::symlink_metadata(&legacy)
        .ok()
        .filter(|meta| meta.file_type().is_file())
        .map(|_| legacy)
}

/// Where the snapshot for `filename` lives inside `project_dir`.  Agent
/// removal deletes it together with the instruction file it mirrors.
pub fn instruction_snapshot_path(project_dir: &std::path::Path, filename: &str) -> PathBuf {
    project_dir.join(SNAPSHOT_DIR).join(filename)
}

/// Read the snapshot for `filename` from `<project>/.automatic/snapshots/<filename>`.
/// Returns `None` if no snapshot exists (Automatic has never written this file).
pub fn read_instruction_snapshot(directory: &str, filename: &str) -> Option<String> {
    if directory.is_empty() {
        return None;
    }
    let root = PathBuf::from(directory);
    if legacy_clinerules_snapshot_path(&root, filename).is_some() {
        // A snapshot of the old Cline layout is no baseline for the new file.
        // The next sync replaces it, so this is not worth a log line.
        return None;
    }
    let path = root.join(SNAPSHOT_DIR).join(filename);
    // Contained: drift diffs this and "overwrite" writes it into the
    // instruction file, so a committed link out of the project must not be
    // read, and a FIFO must not hang the drift poll.
    match crate::sync::read_project_text(&root, &path) {
        Ok(snapshot) => snapshot,
        Err(reason) => {
            eprintln!("[automatic] ignoring instruction snapshot: {reason}");
            None
        }
    }
}

/// Whether the experimental rules folder mode is on for `project`: its own
/// setting when it has one, or else the global default.  A settings file
/// that cannot be read counts as off, with a log line, so a damaged file
/// never moves rules out of a project's instruction files.
pub fn rules_folder_enabled(project: &Project) -> bool {
    if let Some(enabled) = project.rules_folder {
        return enabled;
    }
    match super::read_settings() {
        Ok(settings) => settings.rules_folder_default,
        Err(e) => {
            eprintln!("[automatic] rules folder default unknown, treating it as off: {e}");
            false
        }
    }
}

/// Returns `true` if the library rules for the given project file go to
/// `.automatic/rules/` (rules folder mode).  An agent's own rules folder
/// wins, as in the sync engine's `rules_placement`.
pub fn project_uses_rules_folder(project: &Project, key: &str) -> bool {
    rules_folder_enabled(project)
        && !project_uses_dot_claude_rules(project, key)
        && !project_uses_cursor_mdc_rules(project, key)
}

/// Returns `true` if rules for the given project file should be written to
/// `.claude/rules/` rather than injected inline into the project file.
///
/// `key` can be an actual filename (e.g. `"CLAUDE.md"`), `"_unified"`, or
/// `"_project"`.  The latter two map to all agents — if one of them is
/// Claude Code with `claude_rules_in_dot_claude` enabled, this returns `true`.
///
/// Always `false` while `CLAUDE.md` imports `AGENTS.md` (see
/// [`claude_imports_agents_md`]): Claude then reads its rules through
/// `AGENTS.md`.
pub fn project_uses_dot_claude_rules(project: &Project, key: &str) -> bool {
    if !project.agents.iter().any(|a| a == "claude") {
        return false;
    }
    if claude_imports_agents_md(project) {
        return false;
    }
    let claude_file = agent::from_id("claude")
        .map(|a| a.project_file_name())
        .unwrap_or("CLAUDE.md");
    // "_unified" and "_project" map to all agents, so if Claude is present
    // and the option is enabled, rules go to .claude/rules/.
    if key != claude_file && key != "_unified" && key != "_project" {
        return false;
    }
    project
        .agent_options
        .get("claude")
        .cloned()
        .unwrap_or_default()
        .claude_rules_in_dot_claude
}

// ── CLAUDE.md imports AGENTS.md ─────────────────────────────────────────────

/// The instruction file Claude Code imports when the option is on.
pub const AGENTS_MD: &str = "AGENTS.md";

/// The whole text of `CLAUDE.md` while it imports `AGENTS.md`.  Claude Code
/// expands an `@path` line into the named file's content.
pub const AGENTS_MD_IMPORT: &str = "@AGENTS.md\n";

/// `true` when `user_content` (an instruction file without Automatic's
/// managed blocks) is only the `@AGENTS.md` import line.
pub fn is_agents_md_import(user_content: &str) -> bool {
    user_content.trim() == AGENTS_MD_IMPORT.trim()
}

/// `user_content` without any line that is only the `@AGENTS.md` import.
/// The import line is Automatic's, so copying it into `AGENTS.md` would
/// make that file import itself.
pub fn without_agents_md_import_line(user_content: &str) -> String {
    let kept: Vec<&str> = user_content
        .lines()
        .filter(|line| line.trim() != AGENTS_MD_IMPORT.trim())
        .collect();
    let joined = kept.join("\n");
    let trimmed = joined.trim_start_matches('\n');
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("{}\n", trimmed.trim_end())
    }
}

/// `agents_md` with the text a user added to a `CLAUDE.md` that imports
/// `AGENTS.md` appended to its end.  The import line is dropped from
/// `claude_md` first.  Used to keep that text when the user adopts it.
pub fn append_kept_claude_text(agents_md: &str, claude_md: &str) -> String {
    let kept = without_agents_md_import_line(claude_md);
    match (agents_md.trim().is_empty(), kept.is_empty()) {
        (_, true) => agents_md.to_string(),
        (true, false) => kept,
        (false, false) => format!("{}\n\n{}", agents_md.trim_end(), kept),
    }
}

/// Claude Code's instruction file name (`CLAUDE.md`).
fn claude_file_name() -> &'static str {
    agent::from_id("claude")
        .map(|a| a.project_file_name())
        .unwrap_or("CLAUDE.md")
}

/// Whether Automatic writes `CLAUDE.md` as an `@AGENTS.md` import for
/// `project`.  True only when all of these hold:
///
/// - Claude Code is one of the project's agents.
/// - Its `claude_md_imports_agents_md` option is on.
/// - Another selected agent that takes instructions uses `AGENTS.md`, so
///   Automatic writes that file.
///
/// Otherwise the option has no effect and `CLAUDE.md` is written in full.
pub fn claude_imports_agents_md(project: &Project) -> bool {
    if !project.agents.iter().any(|a| a == "claude") {
        return false;
    }
    let option_on = project
        .agent_options
        .get("claude")
        .is_some_and(|o| o.claude_md_imports_agents_md);
    option_on
        && project
            .agents
            .iter()
            .filter(|id| id.as_str() != "claude")
            .filter_map(|id| agent::from_id(id))
            .any(|a| a.capabilities().instructions && a.project_file_name() == AGENTS_MD)
}

/// `true` when `filename` is Claude's instruction file and Automatic writes
/// it as the `@AGENTS.md` import (see [`claude_imports_agents_md`]).
pub fn is_claude_import_target(project: &Project, filename: &str) -> bool {
    filename == claude_file_name() && claude_imports_agents_md(project)
}

/// Write `filename` under `directory` as the `@AGENTS.md` import, and
/// remove the rule files Automatic wrote under `.claude/rules/`.  The
/// removal is the same pruning sync runs when a rule leaves the project: it
/// deletes only files that carry Automatic's managed header.  Returns the
/// paths written or removed.
///
/// `directory` is the folder sync writes to, so in Silent mode it is
/// `.automatic/silent/` and the project root is never touched.
///
/// Refuses, writing nothing, when `filename` is a link or the same file as
/// `AGENTS.md` (see [`claude_import_link_refusal`]).
pub fn write_claude_agents_md_import(
    directory: &str,
    filename: &str,
) -> Result<Vec<String>, String> {
    if let Some(reason) = claude_import_link_refusal(std::path::Path::new(directory), filename) {
        return Err(reason);
    }
    save_project_file(directory, filename, AGENTS_MD_IMPORT)?;
    let mut touched = vec![PathBuf::from(directory)
        .join(filename)
        .display()
        .to_string()];
    touched.extend(sync_rules_to_dot_claude_rules(directory, &[])?);
    Ok(touched)
}

/// Why Automatic may not write the `@AGENTS.md` import into `filename` under
/// `directory`, or `None` when it may.  A repository can link `CLAUDE.md` to
/// `AGENTS.md`.  Writing the import through that link would replace the
/// user's `AGENTS.md` with a line that imports itself.  So a link, or a path
/// that resolves to the same file as `AGENTS.md`, is refused.
pub fn claude_import_link_refusal(directory: &std::path::Path, filename: &str) -> Option<String> {
    let path = directory.join(filename);
    let is_link = fs::symlink_metadata(&path).is_ok_and(|meta| meta.file_type().is_symlink());
    let same_as_agents_md = match (
        fs::canonicalize(&path),
        fs::canonicalize(directory.join(AGENTS_MD)),
    ) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    (is_link || same_as_agents_md).then(|| {
        format!(
            "{filename} is a link, so Automatic will not write the @{AGENTS_MD} import \
             through it. Replace the link with a plain file, or turn off \
             \"Point CLAUDE.md at AGENTS.md\"."
        )
    })
}

/// `true` when `filename` holds only the `@AGENTS.md` import that Automatic
/// wrote, so its text is not the user's instructions and must not be used
/// as a source or reported as a conflict.  Sync and drift read `AGENTS.md`
/// instead.
///
/// While the option is effective, a pure import in `CLAUDE.md` is always in
/// sync.  After the option is switched off, it still counts while the
/// snapshot shows Automatic wrote that import.  Sync then writes the full
/// text back into `CLAUDE.md` instead of reporting a conflict that would
/// never clear.  An import the user typed into `CLAUDE.md` themselves has
/// no such snapshot and is treated as their own text.
pub fn is_agents_md_import_placeholder(
    project: &Project,
    filename: &str,
    user_content: &str,
    snapshot: Option<&str>,
) -> bool {
    filename == claude_file_name()
        && project.agents.iter().any(|a| a == "claude")
        && is_agents_md_import(user_content)
        && (claude_imports_agents_md(project) || snapshot.is_some_and(is_agents_md_import))
}

/// Returns `true` if rules for the given project file should be written to
/// `.cursor/rules/` (MDC files) rather than injected inline into `AGENTS.md`.
///
/// `key` can be an actual filename (e.g. `"AGENTS.md"`), `"_unified"`, or
/// `"_project"`.
///
/// This gate deliberately returns `false` when another (non-Cursor) agent in
/// the project also uses `AGENTS.md` as its instruction file: those agents
/// still need the rules injected inline, so inline injection must not be
/// suppressed.  The `.mdc` files are then written separately by the sync
/// engine (see `sync_agent_configs_step`).
pub fn project_uses_cursor_mdc_rules(project: &Project, key: &str) -> bool {
    if !project.agents.iter().any(|a| a == "cursor") {
        return false;
    }
    let cursor_file = agent::from_id("cursor")
        .map(|a| a.project_file_name())
        .unwrap_or("AGENTS.md");
    if key != cursor_file && key != "_unified" && key != "_project" {
        return false;
    }
    if !project
        .agent_options
        .get("cursor")
        .cloned()
        .unwrap_or_default()
        .cursor_rules_in_dot_cursor
    {
        return false;
    }
    // Shared-file check: any other agent using the same instruction file
    // still needs inline rules.
    let shared = project
        .agents
        .iter()
        .filter(|a| a.as_str() != "cursor")
        .filter_map(|a| agent::from_id(a))
        .any(|a| a.project_file_name() == cursor_file);
    !shared
}

/// Collect the unique project filenames for all agents in a project.
pub fn collect_agent_filenames(project: &Project) -> Vec<String> {
    let mut filenames = Vec::new();
    for agent_id in &project.agents {
        if let Some(a) = agent::from_id(agent_id) {
            let f = a.project_file_name().to_string();
            if !filenames.contains(&f) {
                filenames.push(f);
            }
        }
    }
    filenames
}

/// Resolve a save target (`"_unified"` or a concrete filename) to the actual
/// instruction files it writes for the given project.
pub fn resolve_instruction_target_filenames(project: &Project, filename: &str) -> Vec<String> {
    if filename == "_unified" || project.instruction_mode == "unified" {
        collect_agent_filenames(project)
    } else {
        vec![filename.to_string()]
    }
}

/// Resolve the user-authored content Automatic should restore for an
/// instruction file overwrite action.
///
/// For concrete filenames this is simply the stored snapshot for that file.
/// For unified requests we prefer the first non-empty snapshot from the
/// participating files, since unified-mode files should normally share the
/// same user-authored content.  A `CLAUDE.md` snapshot that is only the
/// `@AGENTS.md` import is skipped when other files take part, so the import
/// line is never copied into `AGENTS.md`.
pub fn resolve_instruction_snapshot_content(project: &Project, filename: &str) -> String {
    let target_files = resolve_instruction_target_filenames(project, filename);
    let shared = target_files.len() > 1;
    let snapshots: Vec<String> = target_files
        .iter()
        .map(|target| read_instruction_snapshot(&project.directory, target).unwrap_or_default())
        .zip(&target_files)
        .filter(|(snapshot, target)| {
            !(shared && is_agents_md_import_placeholder(project, target, snapshot, Some(snapshot)))
        })
        .map(|(snapshot, _)| snapshot)
        .collect();

    snapshots
        .iter()
        .find(|snapshot| !snapshot.trim().is_empty())
        .or(snapshots.first())
        .cloned()
        .unwrap_or_default()
}

/// Public wrapper for `strip_managed_section` (used by sync).
pub fn strip_managed_section_pub(content: &str) -> String {
    strip_managed_section(content)
}

/// Strip the `<!-- automatic:skills:start -->...<!-- automatic:skills:end -->` section.
pub(crate) fn strip_managed_section(content: &str) -> String {
    let start_marker = "<!-- automatic:skills:start -->";
    let end_marker = "<!-- automatic:skills:end -->";

    if let (Some(start), Some(end)) = (content.find(start_marker), content.find(end_marker)) {
        let before = &content[..start];
        let after = &content[end + end_marker.len()..];
        let result = format!("{}{}", before.trim_end(), after.trim_start());
        if result.trim().is_empty() {
            String::new()
        } else {
            result
        }
    } else {
        content.to_string()
    }
}

// ── Instruction file hash tracking ──────────────────────────────────────────

/// Compute a deterministic hash of file content.  Used to detect external
/// modifications to instruction files.
pub fn compute_content_hash(content: &str) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    content.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// Read all instruction files for a project's agents from disk and return a
/// map of `filename → hash(full_content)`.  Only files that exist on disk are
/// included.
pub fn compute_instruction_hashes(project: &Project) -> BTreeMap<String, String> {
    let mut hashes = BTreeMap::new();
    if project.directory.is_empty() {
        return hashes;
    }

    // The Silent folder in Silent mode, where sync writes the files.  A
    // refused Silent folder keeps the stored hashes, as
    // [`record_instruction_hashes_for_filenames`] does, so drift still
    // reports the files.
    let dir = match crate::sync::checked_project_write_dir(project, false) {
        Ok(dir) => dir,
        Err(reason) => {
            eprintln!("[automatic] keeping the stored instruction hashes: {reason}");
            return project.instruction_file_hashes.clone();
        }
    };
    if !dir.exists() {
        return hashes;
    }

    let mut seen = std::collections::HashSet::new();
    for agent_id in &project.agents {
        if let Some(a) = agent::from_id(agent_id) {
            if !a.capabilities().instructions {
                continue;
            }
            let filename = a.project_file_name().to_string();
            if seen.contains(&filename) {
                continue;
            }
            seen.insert(filename.clone());

            match crate::sync::read_project_text(&dir, &dir.join(&filename)) {
                Ok(Some(content)) => {
                    hashes.insert(filename, compute_content_hash(&content));
                }
                Ok(None) => {}
                // Refused: keep the stored hash, so drift still reports it.
                Err(_) => {
                    if let Some(stored) = project.instruction_file_hashes.get(&filename) {
                        hashes.insert(filename, stored.clone());
                    }
                }
            }
        }
    }

    hashes
}

/// Record the current on-disk hashes for all instruction files into the
/// project's config and persist to the registry.  Call after any operation
/// that writes instruction files. Saved under the project's own identifier
/// ([`project_ident`]), since its name may be shared.
pub fn record_instruction_hashes(project: &mut Project) {
    project.instruction_file_hashes = compute_instruction_hashes(project);

    // Persist updated hashes to the registry.
    if let Ok(data) = serde_json::to_string_pretty(project) {
        let _ = save_project(project_ident(project), &data);
    }
}

/// Set the stored hash of each of `filenames` that is in `valid_filenames`
/// from its file in `dir`.  A missing file drops its hash; a refused one
/// keeps it, so drift still reports the file.
fn update_instruction_hashes(
    project: &mut Project,
    dir: &std::path::Path,
    filenames: &[String],
    valid_filenames: &HashSet<String>,
) {
    let mut seen = HashSet::new();
    for filename in filenames {
        if !seen.insert(filename.clone()) || !valid_filenames.contains(filename) {
            continue;
        }
        match crate::sync::read_project_text(dir, &dir.join(filename)) {
            Ok(Some(content)) => {
                project
                    .instruction_file_hashes
                    .insert(filename.clone(), compute_content_hash(&content));
            }
            Ok(None) => {
                project.instruction_file_hashes.remove(filename);
            }
            // Refused: leave the stored hash, so drift still reports the file.
            Err(_) => {}
        }
    }
}

/// Update the stored hashes for only the instruction files Automatic just
/// wrote, leaving unrelated files untouched so unresolved conflicts remain
/// visible to drift detection. Saved under [`project_ident`].
pub fn record_instruction_hashes_for_filenames(
    project: &mut Project,
    filenames: &[String],
) {
    let valid_filenames: HashSet<String> = collect_agent_filenames(project).into_iter().collect();
    project
        .instruction_file_hashes
        .retain(|filename, _| valid_filenames.contains(filename));

    if project.directory.is_empty() {
        return;
    }

    // Hash the files where they were written: the Silent folder in Silent
    // mode, as sync does.  A refused Silent folder leaves the stored hashes
    // alone, so drift still reports the files.
    match crate::sync::checked_project_write_dir(project, false) {
        Ok(dir) => update_instruction_hashes(project, &dir, filenames, &valid_filenames),
        Err(reason) => eprintln!("[automatic] not recording instruction hashes: {reason}"),
    }

    if let Ok(data) = serde_json::to_string_pretty(project) {
        let _ = save_project(project_ident(project), &data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn tmp() -> TempDir {
        tempfile::tempdir().expect("tempdir")
    }

    /// Build a minimal project with the given agents and directory.
    fn make_project(dir: &str, agents: &[&str]) -> Project {
        Project {
            name: "test-project".to_string(),
            directory: dir.to_string(),
            agents: agents.iter().map(|s| s.to_string()).collect(),
            instruction_mode: "per-agent".to_string(),
            ..Default::default()
        }
    }

    fn make_unified_project(dir: &str, agents: &[&str]) -> Project {
        Project {
            name: "test-project".to_string(),
            directory: dir.to_string(),
            agents: agents.iter().map(|s| s.to_string()).collect(),
            instruction_mode: "unified".to_string(),
            ..Default::default()
        }
    }

    // ── Bug: Instructions not saved to AGENTS.md ────────────────────────────
    //
    // When a user types instructions in the UI and saves, the content should
    // appear in AGENTS.md (for OpenCode/Codex agents).

    #[test]
    fn save_writes_user_content_to_agents_md() {
        let dir = tmp();
        let project = make_project(dir.path().to_str().unwrap(), &["opencode"]);

        save_project_file_for_project(&project, "AGENTS.md", "# My Instructions\n\nDo the thing.")
            .expect("save");

        let on_disk = fs::read_to_string(dir.path().join("AGENTS.md")).expect("read");
        assert!(
            on_disk.contains("# My Instructions"),
            "User content should be written to AGENTS.md, but file contains: {:?}",
            on_disk
        );
        assert!(
            on_disk.contains("Do the thing."),
            "User content should be written to AGENTS.md"
        );
    }

    #[test]
    fn save_writes_user_content_to_claude_md() {
        let dir = tmp();
        let project = make_project(dir.path().to_str().unwrap(), &["claude"]);

        save_project_file_for_project(
            &project,
            "CLAUDE.md",
            "# Claude Instructions\n\nBe helpful.",
        )
        .expect("save");

        let on_disk = fs::read_to_string(dir.path().join("CLAUDE.md")).expect("read");
        assert!(
            on_disk.contains("# Claude Instructions"),
            "User content should be written to CLAUDE.md, but file contains: {:?}",
            on_disk
        );
        assert!(
            on_disk.contains("Be helpful."),
            "User content should be written to CLAUDE.md"
        );
    }

    #[test]
    fn read_project_file_returns_empty_for_directory_path() {
        let dir = tmp();
        fs::create_dir_all(dir.path().join(".clinerules")).expect("create dir");

        let content = read_project_file(dir.path().to_str().unwrap(), ".clinerules").expect("read");

        assert_eq!(content, "");
    }

    #[test]
    fn compute_instruction_hashes_ignores_directory_paths() {
        let dir = tmp();
        fs::create_dir_all(dir.path().join(".clinerules")).expect("create dir");
        fs::write(dir.path().join("CLAUDE.md"), "# Claude").expect("write file");

        let project = make_project(dir.path().to_str().unwrap(), &["claude", "cline"]);
        let hashes = compute_instruction_hashes(&project);

        assert!(hashes.contains_key("CLAUDE.md"));
        assert!(!hashes.contains_key(".clinerules"));
    }

    #[test]
    fn record_instruction_hashes_for_filenames_only_updates_written_files() {
        let dir = tmp();
        fs::write(dir.path().join("AGENTS.md"), "# Agents").expect("write AGENTS");
        fs::write(dir.path().join("CLAUDE.md"), "# Claude").expect("write CLAUDE");

        let mut project =
            make_unified_project(dir.path().to_str().unwrap(), &["claude", "opencode"]);
        // Recording saves the project to the registry, so it needs its own home.
        let home = tmp();
        crate::core::paths::with_test_home(home.path().to_path_buf(), || {
            record_instruction_hashes_for_filenames(
                &mut project,
                &["AGENTS.md".to_string()],
            );
        });

        assert!(
            project.instruction_file_hashes.contains_key("AGENTS.md"),
            "written file hash should be recorded"
        );
        assert!(
            !project.instruction_file_hashes.contains_key("CLAUDE.md"),
            "unwritten file hash should remain unset"
        );
    }

    #[test]
    fn resolve_instruction_snapshot_content_returns_saved_snapshot() {
        let dir = tmp();
        let project = make_project(dir.path().to_str().unwrap(), &["opencode"]);
        save_instruction_snapshot(
            dir.path().to_str().unwrap(),
            "AGENTS.md",
            "# Stored Instructions\n\nKeep this.",
        )
        .expect("save snapshot");

        let content = resolve_instruction_snapshot_content(&project, "AGENTS.md");
        assert_eq!(content, "# Stored Instructions\n\nKeep this.");
    }

    // ── Snapshot writes must work for nested filenames (VEL-141) ────────────
    //
    // Agents like Junie (`.junie/AGENTS.md`), Cline (`.clinerules/automatic.md`),
    // and Copilot (`.github/copilot-instructions.md`) place their instruction
    // file inside a subdirectory.  The snapshot writer must create the parent
    // directory under `.automatic/snapshots/` before writing, otherwise the
    // caller's `let _ = save_instruction_snapshot(...)` swallows an I/O error
    // and drift detection loses its baseline.

    #[test]
    fn save_and_read_instruction_snapshot_with_nested_filename() {
        let dir = tmp();
        let dir_str = dir.path().to_str().unwrap();

        save_instruction_snapshot(dir_str, ".junie/AGENTS.md", "hello").expect("save snapshot");

        let expected_path = dir.path().join(".automatic/snapshots/.junie/AGENTS.md");
        assert!(
            expected_path.is_file(),
            "snapshot should exist at {}",
            expected_path.display()
        );
        assert_eq!(
            fs::read_to_string(&expected_path).expect("read snapshot"),
            "hello"
        );

        let round_trip =
            read_instruction_snapshot(dir_str, ".junie/AGENTS.md").expect("read snapshot back");
        assert_eq!(round_trip, "hello");
    }

    #[test]
    fn save_and_read_instruction_snapshot_with_flat_filename() {
        let dir = tmp();
        let dir_str = dir.path().to_str().unwrap();

        save_instruction_snapshot(dir_str, "AGENTS.md", "hello").expect("save snapshot");

        let expected_path = dir.path().join(".automatic/snapshots/AGENTS.md");
        assert!(
            expected_path.is_file(),
            "snapshot should exist at {}",
            expected_path.display()
        );

        let round_trip =
            read_instruction_snapshot(dir_str, "AGENTS.md").expect("read snapshot back");
        assert_eq!(round_trip, "hello");
    }

    // Cline moved from a single `.clinerules` file to `.clinerules/automatic.md`.
    // A snapshot left from the old layout is a file where the new snapshot's
    // folder must go, which made every drift poll log "Not a directory".

    #[test]
    fn read_instruction_snapshot_ignores_legacy_clinerules_snapshot() {
        let dir = tmp();
        let dir_str = dir.path().to_str().unwrap();
        let snapshots = dir.path().join(".automatic/snapshots");
        fs::create_dir_all(&snapshots).unwrap();
        fs::write(snapshots.join(".clinerules"), "old").unwrap();

        assert!(read_instruction_snapshot(dir_str, ".clinerules/automatic.md").is_none());
        assert!(
            snapshots.join(".clinerules").is_file(),
            "a read must not remove files"
        );
    }

    #[test]
    fn save_instruction_snapshot_replaces_legacy_clinerules_snapshot() {
        let dir = tmp();
        let dir_str = dir.path().to_str().unwrap();
        let snapshots = dir.path().join(".automatic/snapshots");
        fs::create_dir_all(&snapshots).unwrap();
        fs::write(snapshots.join(".clinerules"), "old").unwrap();

        save_instruction_snapshot(dir_str, ".clinerules/automatic.md", "new")
            .expect("save snapshot");

        assert!(snapshots.join(".clinerules").is_dir());
        assert_eq!(
            read_instruction_snapshot(dir_str, ".clinerules/automatic.md").as_deref(),
            Some("new")
        );
    }

    #[cfg(unix)]
    #[test]
    fn save_instruction_snapshot_leaves_a_linked_legacy_clinerules_snapshot() {
        let dir = tmp();
        let dir_str = dir.path().to_str().unwrap();
        let snapshots = dir.path().join(".automatic/snapshots");
        fs::create_dir_all(&snapshots).unwrap();
        let target = dir.path().join("keep.md");
        fs::write(&target, "keep").unwrap();
        std::os::unix::fs::symlink(&target, snapshots.join(".clinerules")).unwrap();

        assert!(save_instruction_snapshot(dir_str, ".clinerules/automatic.md", "new").is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "keep");
    }

    #[cfg(unix)]
    #[test]
    fn save_instruction_snapshot_keeps_a_legacy_snapshot_behind_a_linked_automatic_dir() {
        let dir = tmp();
        let dir_str = dir.path().to_str().unwrap();
        let outside = tmp();
        let outside_snapshots = outside.path().join("snapshots");
        fs::create_dir_all(&outside_snapshots).unwrap();
        fs::write(outside_snapshots.join(".clinerules"), "keep").unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join(".automatic")).unwrap();

        assert!(save_instruction_snapshot(dir_str, ".clinerules/automatic.md", "new").is_err());
        assert_eq!(
            fs::read_to_string(outside_snapshots.join(".clinerules")).unwrap(),
            "keep"
        );
    }

    #[test]
    fn read_instruction_snapshot_returns_none_for_missing_nested_filename() {
        let dir = tmp();
        let dir_str = dir.path().to_str().unwrap();

        assert!(read_instruction_snapshot(dir_str, ".junie/AGENTS.md").is_none());
    }

    #[test]
    fn save_project_file_creates_parent_directories() {
        let dir = tmp();

        save_project_file(
            dir.path().to_str().unwrap(),
            ".clinerules/automatic.md",
            "# Instructions",
        )
        .expect("save");

        let on_disk = fs::read_to_string(dir.path().join(".clinerules").join("automatic.md"))
            .expect("read saved file");
        assert_eq!(on_disk, "# Instructions");
    }

    /// Project file names that would land outside the project folder, or
    /// that Windows reads as something other than a relative path.
    const UNSAFE_PROJECT_FILE_NAMES: [&str; 17] = [
        "CLAUDE.md.",
        "trailing /CLAUDE.md",
        "docs/...",
        "",
        "/etc/passwd",
        "../escaped.md",
        "docs/../../escaped.md",
        "./CLAUDE.md",
        "docs//README.md",
        "docs/",
        "..",
        "back\\slash.md",
        "..\\escaped.md",
        "C:escaped.md",
        "C:/Windows/escaped.md",
        "name:stream",
        "line\nbreak.md",
    ];

    #[test]
    fn project_file_path_rule_refuses_paths_that_leave_the_project() {
        for name in UNSAFE_PROJECT_FILE_NAMES {
            assert!(!is_valid_project_file_path(name), "{name:?} should be refused");
        }
        assert!(!is_valid_project_file_path("nul\0byte.md"));
    }

    #[test]
    fn windows_device_names_are_refused_only_on_windows() {
        assert_eq!(is_valid_project_file_path("docs/CON.md"), !cfg!(windows));
        assert_eq!(is_valid_project_file_path("CONIN$"), !cfg!(windows));
    }

    #[test]
    fn project_file_path_rule_allows_relative_names() {
        for name in [
            "CLAUDE.md",
            "docs/README.md",
            ".junie/AGENTS.md",
            ".clinerules/automatic.md",
            ".github/copilot-instructions.md",
        ] {
            assert!(is_valid_project_file_path(name), "{name:?} should be allowed");
        }
    }

    #[test]
    fn every_agent_instruction_file_name_passes_the_project_file_path_rule() {
        for agent in agent::all() {
            let name = agent.project_file_name();
            assert!(
                is_valid_project_file_path(name),
                "{} instruction file {name:?} should be allowed",
                agent.id()
            );
        }
    }

    #[test]
    fn save_project_file_refuses_unsafe_names_and_writes_nothing() {
        let sandbox = tmp();
        let project = sandbox.path().join("project");
        fs::create_dir(&project).expect("create project dir");
        let outside = sandbox.path().join("outside.md");

        let absolute = outside.to_str().unwrap().to_string();
        let escaping = "../outside.md".to_string();
        for name in [absolute, escaping] {
            let err = save_project_file(project.to_str().unwrap(), &name, "# Escaped")
                .expect_err("unsafe name should be refused");
            assert!(err.contains("cannot be used"), "unexpected error: {err}");
        }

        assert!(!outside.exists(), "nothing may be written outside the project");
        assert_eq!(
            fs::read_dir(&project).expect("list project").count(),
            0,
            "nothing may be written inside the project either"
        );
    }

    #[test]
    fn save_project_file_writes_a_nested_relative_name() {
        let dir = tmp();

        save_project_file(dir.path().to_str().unwrap(), "docs/README.md", "# Docs")
            .expect("save nested file");

        let on_disk =
            fs::read_to_string(dir.path().join("docs").join("README.md")).expect("read saved file");
        assert_eq!(on_disk, "# Docs");
    }

    #[test]
    fn read_project_file_refuses_an_absolute_name() {
        let sandbox = tmp();
        let project = sandbox.path().join("project");
        fs::create_dir(&project).expect("create project dir");
        let outside = sandbox.path().join("outside.md");
        fs::write(&outside, "secret").expect("write outside file");

        let err = read_project_file(project.to_str().unwrap(), outside.to_str().unwrap())
            .expect_err("absolute name should be refused");
        assert!(err.contains("cannot be used"), "unexpected error: {err}");
    }

    #[test]
    fn read_project_file_falls_back_to_legacy_clinerules_file() {
        let dir = tmp();
        fs::write(
            dir.path().join(".clinerules"),
            "# Legacy Cline Instructions\n\nKeep existing rules.",
        )
        .expect("write legacy file");

        let content = read_project_file(dir.path().to_str().unwrap(), ".clinerules/automatic.md")
            .expect("read legacy content");

        assert_eq!(
            content,
            "# Legacy Cline Instructions\n\nKeep existing rules."
        );
    }

    #[test]
    fn save_project_file_migrates_legacy_clinerules_file_to_directory() {
        let dir = tmp();
        fs::write(dir.path().join(".clinerules"), "# Legacy").expect("write legacy file");

        save_project_file(
            dir.path().to_str().unwrap(),
            ".clinerules/automatic.md",
            "# Updated Instructions",
        )
        .expect("save");

        let clinerules_path = dir.path().join(".clinerules");
        assert!(
            clinerules_path.is_dir(),
            "legacy file should become a directory"
        );
        let on_disk = fs::read_to_string(clinerules_path.join("automatic.md"))
            .expect("read migrated instruction file");
        assert_eq!(on_disk, "# Updated Instructions");
    }

    // ── Bug: Unified mode should write to ALL agent files ───────────────────

    #[test]
    fn unified_save_writes_to_both_agents_md_and_claude_md() {
        let dir = tmp();
        let project = make_unified_project(dir.path().to_str().unwrap(), &["claude", "opencode"]);

        save_project_file_for_project(
            &project,
            "_unified",
            "# Shared Instructions\n\nApply everywhere.",
        )
        .expect("save");

        let claude_content = fs::read_to_string(dir.path().join("CLAUDE.md")).expect("read CLAUDE");
        let agents_content = fs::read_to_string(dir.path().join("AGENTS.md")).expect("read AGENTS");

        assert!(
            claude_content.contains("# Shared Instructions"),
            "Unified save should write to CLAUDE.md, but file contains: {:?}",
            claude_content
        );
        assert!(
            agents_content.contains("# Shared Instructions"),
            "Unified save should write to AGENTS.md, but file contains: {:?}",
            agents_content
        );
    }

    // ── Bug: Rules should NOT be inline in CLAUDE.md when dot-claude is on ──

    #[test]
    fn save_inlines_custom_rules_in_claude_md_even_with_dot_claude_enabled() {
        let dir = tmp();
        let mut project = make_project(dir.path().to_str().unwrap(), &["claude"]);

        // Enable dot-claude rules (default).
        // Global rules go to .claude/rules/ but custom rules are always inline
        // because they don't have a machine name for a separate file.
        project.agent_options.insert(
            "claude".to_string(),
            AgentOptions {
                claude_rules_in_dot_claude: true,
                ..Default::default()
            },
        );

        // Add custom rules to the project
        project.custom_rules = vec![CustomRule {
            name: "test-rule".to_string(),
            content: "Always test your code.".to_string(),
        }];

        save_project_file_for_project(&project, "CLAUDE.md", "# Instructions").expect("save");

        let on_disk = fs::read_to_string(dir.path().join("CLAUDE.md")).expect("read");

        // User instructions should be present
        assert!(
            on_disk.contains("# Instructions"),
            "User content should be in CLAUDE.md"
        );

        // Custom rules SHOULD be inline even in dot-claude mode (they have no
        // machine name to use as a filename in .claude/rules/).
        assert!(
            on_disk.contains("<!-- automatic:rules:start -->"),
            "Custom rules should be inline in CLAUDE.md even with dot-claude enabled, but found: {:?}",
            on_disk
        );
        assert!(
            on_disk.contains("Always test your code."),
            "Custom rule content should be inline in CLAUDE.md, but found: {:?}",
            on_disk
        );
    }

    // ── Verify custom rules are included in non-claude files ────────────────

    #[test]
    fn save_includes_custom_rules_in_agents_md() {
        let dir = tmp();
        let mut project = make_project(dir.path().to_str().unwrap(), &["opencode"]);

        project.custom_rules = vec![CustomRule {
            name: "test-rule".to_string(),
            content: "Always test your code.".to_string(),
        }];

        save_project_file_for_project(&project, "AGENTS.md", "# Instructions").expect("save");

        let on_disk = fs::read_to_string(dir.path().join("AGENTS.md")).expect("read");

        // User instructions should be present
        assert!(
            on_disk.contains("# Instructions"),
            "User content should be in AGENTS.md"
        );

        // Custom rules should be inline for non-claude agents
        assert!(
            on_disk.contains("Always test your code."),
            "Custom rule content should be inline in AGENTS.md for non-claude agents, but found: {:?}",
            on_disk
        );
    }

    // ── Unified mode: custom rules should be in AGENTS.md but not CLAUDE.md ─

    #[test]
    fn unified_save_puts_custom_rules_in_both_agents_and_claude() {
        let dir = tmp();
        let mut project =
            make_unified_project(dir.path().to_str().unwrap(), &["claude", "opencode"]);

        project.agent_options.insert(
            "claude".to_string(),
            AgentOptions {
                claude_rules_in_dot_claude: true,
                ..Default::default()
            },
        );

        project.custom_rules = vec![CustomRule {
            name: "test-rule".to_string(),
            content: "Always test your code.".to_string(),
        }];

        save_project_file_for_project(&project, "_unified", "# Shared Instructions").expect("save");

        let claude_content = fs::read_to_string(dir.path().join("CLAUDE.md")).expect("read CLAUDE");
        let agents_content = fs::read_to_string(dir.path().join("AGENTS.md")).expect("read AGENTS");

        // User content in both files
        assert!(
            claude_content.contains("# Shared Instructions"),
            "User content should be in CLAUDE.md"
        );
        assert!(
            agents_content.contains("# Shared Instructions"),
            "User content should be in AGENTS.md"
        );

        // Custom rules SHOULD be inline in CLAUDE.md (custom rules have no
        // machine name for .claude/rules/, so they go inline even in dot-claude
        // mode — matching the engine sync behaviour).
        assert!(
            claude_content.contains("Always test your code."),
            "Custom rules should be inline in CLAUDE.md, but found: {:?}",
            claude_content
        );

        // Custom rules SHOULD be inline in AGENTS.md
        assert!(
            agents_content.contains("Always test your code."),
            "Custom rules should be inline in AGENTS.md, but found: {:?}",
            agents_content
        );
    }

    // ── Read roundtrip: saved instructions can be read back ─────────────────

    #[test]
    fn read_project_file_returns_user_content_without_rules() {
        let dir = tmp();
        let dir_str = dir.path().to_str().unwrap();

        // Write a file with both user content and a rules section
        let content = "# User Content\n\nMy instructions.\n\n<!-- automatic:rules:start -->\nSome rule.\n<!-- automatic:rules:end -->\n";
        fs::write(dir.path().join("AGENTS.md"), content).expect("write");

        let user_content = read_project_file(dir_str, "AGENTS.md").expect("read");
        assert!(user_content.contains("# User Content"));
        assert!(user_content.contains("My instructions."));
        assert!(!user_content.contains("<!-- automatic:rules:start -->"));
        assert!(!user_content.contains("Some rule."));
    }

    // ── save + read roundtrip ───────────────────────────────────────────────

    #[test]
    fn save_then_read_roundtrips_user_content() {
        let dir = tmp();
        let dir_str = dir.path().to_str().unwrap();
        let project = make_project(dir_str, &["opencode"]);

        let original_content = "# My Instructions\n\nDo the thing.";
        save_project_file_for_project(&project, "AGENTS.md", original_content).expect("save");

        let read_back = read_project_file(dir_str, "AGENTS.md").expect("read");
        assert_eq!(
            read_back.trim(),
            original_content.trim(),
            "Read should return exactly the user content that was saved"
        );
    }

    // ── Mandatory rule enforcement ──────────────────────────────────────────

    #[test]
    fn save_always_includes_mandatory_rule_even_with_no_file_rules() {
        let home = tmp();
        crate::core::paths::with_test_home(home.path().to_path_buf(), || {
            crate::core::install_default_rules().expect("install bundled rules");

            let dir = tmp();
            let project = make_project(dir.path().to_str().unwrap(), &["opencode"]);
            save_project_file_for_project(&project, "AGENTS.md", "# Instructions").expect("save");

            let on_disk = fs::read_to_string(dir.path().join("AGENTS.md")).expect("read");
            assert!(
                on_disk.contains("<!-- automatic:rules:start -->"),
                "Mandatory rule should be injected even with no configured rules, but found: {:?}",
                on_disk
            );
        });
    }

    #[test]
    fn save_does_not_duplicate_mandatory_rule_when_already_configured() {
        let home = tmp();
        crate::core::paths::with_test_home(home.path().to_path_buf(), || {
            crate::core::install_default_rules().expect("install bundled rules");

            let dir = tmp();
            let mut project = make_project(dir.path().to_str().unwrap(), &["opencode"]);
            project.file_rules.insert(
                "_project".to_string(),
                vec!["automatic-service".to_string()],
            );

            save_project_file_for_project(&project, "AGENTS.md", "# Instructions").expect("save");

            let on_disk = fs::read_to_string(dir.path().join("AGENTS.md")).expect("read");
            let marker_count = on_disk.matches("<!-- automatic:rules:start -->").count();
            assert_eq!(
                marker_count, 1,
                "Rules section should appear exactly once, found {} in: {:?}",
                marker_count, on_disk
            );
        });
    }

    /// Drift diffs the snapshot and "overwrite" writes it back into the
    /// instruction file, so a snapshot that links out of the project, or is
    /// a FIFO, is ignored instead of read.
    #[cfg(unix)]
    #[test]
    fn read_instruction_snapshot_ignores_links_out_and_fifos() {
        let dir = tmp();
        let outside = tmp();
        let snapshots = dir.path().join(SNAPSHOT_DIR);
        fs::create_dir_all(&snapshots).expect("mkdir");
        let secret = outside.path().join("credentials");
        fs::write(&secret, "SECRET").expect("write secret");
        std::os::unix::fs::symlink(&secret, snapshots.join("CLAUDE.md")).expect("link");
        let status = std::process::Command::new("mkfifo")
            .arg(snapshots.join("AGENTS.md"))
            .status()
            .expect("run mkfifo");
        assert!(status.success());
        let directory = dir.path().to_str().expect("utf-8");

        assert_eq!(read_instruction_snapshot(directory, "CLAUDE.md"), None);
        assert_eq!(read_instruction_snapshot(directory, "AGENTS.md"), None);
    }

    // ── CLAUDE.md imports AGENTS.md ─────────────────────────────────────────

    const MANAGED_RULE_HEADER: &str = "<!-- managed by Automatic — do not edit by hand -->\n\n";

    /// A project with the import option on, a library rule, a custom rule,
    /// an old Automatic rule file and a user rule file in `.claude/rules/`.
    fn import_project(dir: &std::path::Path, agents: &[&str], mode: &str) -> Project {
        crate::core::save_rule("team-style", "Team style", "Use short names.").expect("rule");
        let rules_dir = dir.join(".claude").join("rules");
        fs::create_dir_all(&rules_dir).expect("rules dir");
        fs::write(
            rules_dir.join("old.md"),
            format!("{MANAGED_RULE_HEADER}Old rule.\n"),
        )
        .expect("managed rule");
        fs::write(rules_dir.join("mine.md"), "My own rule.\n").expect("user rule");
        let mut project = make_project(dir.to_str().unwrap(), agents);
        project.instruction_mode = mode.to_string();
        project
            .file_rules
            .insert("_project".to_string(), vec!["team-style".to_string()]);
        project.custom_rules = vec![CustomRule {
            name: "house".to_string(),
            content: "Write short sentences.".to_string(),
        }];
        project.agent_options.insert(
            "claude".to_string(),
            AgentOptions {
                claude_md_imports_agents_md: true,
                ..Default::default()
            },
        );
        project
    }

    fn assert_claude_imports_agents_md(dir: &std::path::Path) {
        let claude = fs::read_to_string(dir.join("CLAUDE.md")).expect("read CLAUDE");
        assert_eq!(claude, AGENTS_MD_IMPORT);
        let agents = fs::read_to_string(dir.join("AGENTS.md")).expect("read AGENTS");
        assert!(
            agents.contains("# Shared"),
            "AGENTS.md keeps the text: {agents:?}"
        );
        assert!(
            agents.contains("Use short names."),
            "library rule inline: {agents:?}"
        );
        assert!(
            agents.contains("Write short sentences."),
            "custom rule inline: {agents:?}"
        );
        let rules_dir = dir.join(".claude").join("rules");
        assert!(
            !rules_dir.join("old.md").exists(),
            "Automatic rule files are removed"
        );
        assert!(
            !rules_dir.join("team-style.md").exists(),
            "no new rule files"
        );
        assert!(rules_dir.join("mine.md").exists(), "user rule files stay");
    }

    #[test]
    fn import_line_is_recognised_without_surrounding_space() {
        assert!(is_agents_md_import("@AGENTS.md"));
        assert!(is_agents_md_import("\n@AGENTS.md\n\n"));
        assert!(!is_agents_md_import("@AGENTS.md\nMore text."));
        assert!(!is_agents_md_import(""));
    }

    #[test]
    fn the_import_line_is_dropped_from_kept_text() {
        assert_eq!(
            without_agents_md_import_line("@AGENTS.md\n\nAlso lint.\n"),
            "Also lint.\n"
        );
        assert_eq!(without_agents_md_import_line("@AGENTS.md\n"), "");
        assert_eq!(
            without_agents_md_import_line("Keep @AGENTS.md here\n"),
            "Keep @AGENTS.md here\n"
        );
    }

    #[test]
    fn import_takes_effect_only_with_another_agents_md_agent() {
        let dir = tmp();
        let mut project = make_project(dir.path().to_str().unwrap(), &["claude"]);
        project.agent_options.insert(
            "claude".to_string(),
            AgentOptions {
                claude_md_imports_agents_md: true,
                ..Default::default()
            },
        );
        assert!(!claude_imports_agents_md(&project), "Claude alone");
        project.agents.push("codex".to_string());
        assert!(claude_imports_agents_md(&project));
        assert!(is_claude_import_target(&project, "CLAUDE.md"));
        assert!(!is_claude_import_target(&project, "AGENTS.md"));
        assert!(!project_uses_dot_claude_rules(&project, "CLAUDE.md"));
        project.agent_options.clear();
        assert!(!claude_imports_agents_md(&project), "option off");
    }

    #[test]
    fn unified_save_with_import_writes_only_the_import_into_claude_md() {
        let _home = crate::core::temp_test_home();
        let dir = tmp();
        let project = import_project(dir.path(), &["claude", "codex"], "unified");

        save_project_file_for_project(&project, "_unified", "# Shared\n").expect("save");

        assert_claude_imports_agents_md(dir.path());
        assert_eq!(
            read_instruction_snapshot(dir.path().to_str().unwrap(), "CLAUDE.md").as_deref(),
            Some(AGENTS_MD_IMPORT)
        );
        assert_eq!(
            resolve_instruction_snapshot_content(&project, "_unified").trim(),
            "# Shared",
            "an overwrite never copies the import line into AGENTS.md"
        );
    }

    #[test]
    fn per_agent_save_with_import_writes_only_the_import_into_claude_md() {
        let _home = crate::core::temp_test_home();
        let dir = tmp();
        let project = import_project(dir.path(), &["claude", "codex"], "per-agent");

        save_project_file_for_project(&project, "AGENTS.md", "# Shared\n").expect("save AGENTS");
        save_project_file_for_project(&project, "CLAUDE.md", "# Typed into CLAUDE.md\n")
            .expect("save CLAUDE");

        assert_claude_imports_agents_md(dir.path());
    }

    #[test]
    fn import_option_without_another_agents_md_agent_changes_nothing() {
        let _home = crate::core::temp_test_home();
        let dir = tmp();
        let project = import_project(dir.path(), &["claude"], "per-agent");

        save_project_file_for_project(&project, "CLAUDE.md", "# Claude only\n").expect("save");

        let claude = fs::read_to_string(dir.path().join("CLAUDE.md")).expect("read");
        assert!(claude.starts_with("# Claude only"));
        assert!(claude.contains("Write short sentences."));
        assert!(dir.path().join(".claude/rules/team-style.md").exists());
        assert!(!dir.path().join("AGENTS.md").exists());
    }

    #[test]
    fn an_import_line_is_never_saved_into_agents_md() {
        let dir = tmp();
        let project = make_unified_project(dir.path().to_str().unwrap(), &["claude", "codex"]);
        assert!(save_project_file_for_project(&project, "_unified", "@AGENTS.md\n").is_err());
        let per_agent = make_project(dir.path().to_str().unwrap(), &["claude", "codex"]);
        assert!(save_project_file_for_project(&per_agent, "AGENTS.md", " @AGENTS.md ").is_err());
        assert!(!dir.path().join("AGENTS.md").exists(), "nothing written");
        assert!(!dir.path().join("CLAUDE.md").exists(), "nothing written");
    }

    #[test]
    fn kept_claude_text_is_added_after_the_agents_md_text() {
        assert_eq!(
            append_kept_claude_text("# Shared\n", "@AGENTS.md\n\nAlso lint.\n"),
            "# Shared\n\nAlso lint.\n"
        );
        assert_eq!(
            append_kept_claude_text("", "@AGENTS.md\nOnly.\n"),
            "Only.\n"
        );
        assert_eq!(
            append_kept_claude_text("# Shared\n", "@AGENTS.md\n"),
            "# Shared\n"
        );
    }

    // ── VEL-716: Silent mode never writes the root agent files ──────────────

    const ROOT_CLAUDE_MD: &str = "# The user's own CLAUDE.md\n";
    const ROOT_AGENTS_MD: &str = "# The user's own AGENTS.md\n";
    const ROOT_USER_RULE: &str = "# A rule the user wrote\n";
    /// Carries the managed header, so a `.claude/rules/` sync in this
    /// folder would delete it as stale.
    const ROOT_MANAGED_RULE: &str =
        "<!-- managed by Automatic — do not edit by hand -->\n\n# Old managed rule\n";

    /// Seed the project root with files a Silent-mode save must not touch.
    fn seed_root_files(root: &std::path::Path) {
        fs::write(root.join("CLAUDE.md"), ROOT_CLAUDE_MD).expect("seed CLAUDE.md");
        fs::write(root.join("AGENTS.md"), ROOT_AGENTS_MD).expect("seed AGENTS.md");
        let rules = root.join(".claude/rules");
        fs::create_dir_all(&rules).expect("seed rules dir");
        fs::write(rules.join("mine.md"), ROOT_USER_RULE).expect("seed user rule");
        fs::write(rules.join("stale.md"), ROOT_MANAGED_RULE).expect("seed managed rule");
    }

    /// Fails unless every seeded root file is byte-for-byte unchanged.
    fn assert_root_untouched(root: &std::path::Path) {
        let bytes = |rel: &str| fs::read(root.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
        assert_eq!(bytes("CLAUDE.md"), ROOT_CLAUDE_MD.as_bytes(), "root CLAUDE.md changed");
        assert_eq!(bytes("AGENTS.md"), ROOT_AGENTS_MD.as_bytes(), "root AGENTS.md changed");
        assert_eq!(bytes(".claude/rules/mine.md"), ROOT_USER_RULE.as_bytes());
        assert_eq!(
            bytes(".claude/rules/stale.md"),
            ROOT_MANAGED_RULE.as_bytes(),
            "a root .claude/rules/ file was pruned or rewritten"
        );
        let mut names: Vec<String> = fs::read_dir(root.join(".claude/rules"))
            .expect("rules dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, vec!["mine.md", "stale.md"], "a root rule file was added");
    }

    /// A Silent-mode Claude project that keeps its rules in `.claude/rules/`.
    fn silent_claude_project(dir: &str, agents: &[&str], mode: &str) -> Project {
        let mut project = make_project(dir, agents);
        project.mode = ProjectMode::Silent;
        project.instruction_mode = mode.to_string();
        project.agent_options.insert(
            "claude".to_string(),
            AgentOptions {
                claude_rules_in_dot_claude: true,
                ..Default::default()
            },
        );
        project.custom_rules = vec![CustomRule {
            name: "test-rule".to_string(),
            content: "Always test your code.".to_string(),
        }];
        project
    }

    #[test]
    fn silent_per_agent_save_writes_the_silent_folder_only() {
        let _home = crate::core::temp_test_home();
        let dir = tmp();
        seed_root_files(dir.path());
        let project =
            silent_claude_project(dir.path().to_str().unwrap(), &["claude", "opencode"], "per-agent");

        save_project_file_for_project(&project, "CLAUDE.md", "# Silent Claude\n").expect("save");
        save_project_file_for_project(&project, "AGENTS.md", "# Silent Agents\n").expect("save");

        assert_root_untouched(dir.path());
        let silent = dir.path().join(".automatic/silent");
        let claude = fs::read_to_string(silent.join("CLAUDE.md")).expect("silent CLAUDE.md");
        assert!(claude.contains("# Silent Claude"), "{claude:?}");
        assert!(claude.contains("Always test your code."), "{claude:?}");
        let agents = fs::read_to_string(silent.join("AGENTS.md")).expect("silent AGENTS.md");
        assert!(agents.contains("# Silent Agents"), "{agents:?}");
        // The snapshots stay under the project folder, where sync keeps them.
        assert_eq!(
            read_instruction_snapshot(dir.path().to_str().unwrap(), "CLAUDE.md").as_deref(),
            Some("# Silent Claude\n")
        );
    }

    #[test]
    fn silent_unified_save_writes_the_silent_folder_only() {
        let _home = crate::core::temp_test_home();
        let dir = tmp();
        seed_root_files(dir.path());
        let project =
            silent_claude_project(dir.path().to_str().unwrap(), &["claude", "opencode"], "unified");

        save_project_file_for_project(&project, "_unified", "# Shared\n").expect("save");

        assert_root_untouched(dir.path());
        let silent = dir.path().join(".automatic/silent");
        for file in ["CLAUDE.md", "AGENTS.md"] {
            let text = fs::read_to_string(silent.join(file)).expect(file);
            assert!(text.contains("# Shared"), "{file}: {text:?}");
        }
    }

    #[test]
    fn silent_save_with_claude_importing_agents_md_writes_the_silent_folder_only() {
        let _home = crate::core::temp_test_home();
        let dir = tmp();
        seed_root_files(dir.path());
        let mut project =
            silent_claude_project(dir.path().to_str().unwrap(), &["claude", "codex"], "per-agent");
        project
            .agent_options
            .get_mut("claude")
            .expect("claude options")
            .claude_md_imports_agents_md = true;

        save_project_file_for_project(&project, "CLAUDE.md", "ignored").expect("save");

        assert_root_untouched(dir.path());
        let claude = fs::read_to_string(dir.path().join(".automatic/silent/CLAUDE.md"))
            .expect("silent CLAUDE.md");
        assert_eq!(claude.trim(), AGENTS_MD_IMPORT.trim());
    }

    #[test]
    fn silent_hashes_are_taken_from_the_silent_folder() {
        let _home = crate::core::temp_test_home();
        let dir = tmp();
        seed_root_files(dir.path());
        let mut project =
            silent_claude_project(dir.path().to_str().unwrap(), &["claude"], "per-agent");
        save_project_file_for_project(&project, "CLAUDE.md", "# Silent\n").expect("save");

        record_instruction_hashes_for_filenames(&mut project, &["CLAUDE.md".to_string()]);

        let silent = fs::read_to_string(dir.path().join(".automatic/silent/CLAUDE.md"))
            .expect("silent CLAUDE.md");
        let expected = compute_content_hash(&silent);
        assert_eq!(project.instruction_file_hashes.get("CLAUDE.md"), Some(&expected));
        assert_eq!(compute_instruction_hashes(&project).get("CLAUDE.md"), Some(&expected));
    }

    #[cfg(unix)]
    #[test]
    fn silent_save_refuses_a_silent_folder_linked_out_of_the_project() {
        let _home = crate::core::temp_test_home();
        let dir = tmp();
        let outside = tmp();
        seed_root_files(dir.path());
        fs::create_dir_all(dir.path().join(".automatic")).expect("mkdir");
        std::os::unix::fs::symlink(outside.path(), dir.path().join(".automatic/silent"))
            .expect("link");
        let project =
            silent_claude_project(dir.path().to_str().unwrap(), &["claude"], "per-agent");

        let err = save_project_file_for_project(&project, "CLAUDE.md", "# x\n")
            .expect_err("a linked Silent folder must be refused");
        assert!(err.contains("outside the project"), "{err}");
        assert_root_untouched(dir.path());
        assert_eq!(fs::read_dir(outside.path()).expect("outside").count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn a_refused_silent_folder_keeps_the_stored_hashes() {
        let dir = tmp();
        let outside = tmp();
        fs::write(outside.path().join("CLAUDE.md"), "# Outside\n").expect("outside file");
        fs::create_dir_all(dir.path().join(".automatic")).expect("mkdir");
        std::os::unix::fs::symlink(outside.path(), dir.path().join(".automatic/silent"))
            .expect("link");
        let mut project =
            silent_claude_project(dir.path().to_str().unwrap(), &["claude"], "per-agent");
        project
            .instruction_file_hashes
            .insert("CLAUDE.md".to_string(), "stored".to_string());

        let hashes = compute_instruction_hashes(&project);

        assert_eq!(hashes.get("CLAUDE.md").map(String::as_str), Some("stored"));
    }
}
