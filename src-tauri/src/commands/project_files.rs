use crate::agent;
use crate::core;

// ── Project Files ────────────────────────────────────────────────────────────

/// Returns JSON array of unique project file info objects for the project's agents.
/// Each entry: { filename, agents: ["Claude Code", ...], exists }.  A file
/// Automatic writes as an import of another file also has `imports`, the
/// name of that file (`CLAUDE.md` importing `AGENTS.md`).
#[tauri::command]
pub fn get_project_file_info(name: &str) -> Result<String, String> {
    let name = &crate::core::canonical_project_ident(name)?;
    let raw = core::read_project(name)?;
    let project: core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))?;

    // The Silent folder in Silent mode, where the instruction files live.
    let instruction_dir = core::instruction_files_dir(&project, false)?;
    let project_dir = std::path::Path::new(&instruction_dir);

    // Collect all unique agent filenames and their labels
    let mut files: Vec<serde_json::Value> = Vec::new();
    let mut seen_filenames: Vec<String> = Vec::new();

    for agent_id in &project.agents {
        if let Some(a) = agent::from_id(agent_id) {
            let filename = a.project_file_name().to_string();
            let exists = project_dir.join(&filename).is_file();

            if !seen_filenames.contains(&filename) {
                seen_filenames.push(filename.clone());
                let mut entry = serde_json::json!({
                    "filename": filename,
                    "agents": [a.label()],
                    "exists": exists
                });
                if core::is_claude_import_target(&project, &filename) {
                    entry["imports"] = serde_json::json!(core::AGENTS_MD);
                }
                files.push(entry);
            } else {
                // Append agent label to existing entry
                for file in &mut files {
                    if file["filename"].as_str() == Some(&filename) {
                        if let Some(agents) = file["agents"].as_array_mut() {
                            agents.push(serde_json::json!(a.label()));
                        }
                    }
                }
            }
        }
    }

    if project.instruction_mode == "unified" {
        // In unified mode return a single virtual entry that targets all agent files
        let empty_vec = vec![];
        let all_agents: Vec<String> = files
            .iter()
            .flat_map(|f| {
                f["agents"]
                    .as_array()
                    .unwrap_or(&empty_vec)
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
            })
            .collect();
        let all_filenames: Vec<String> = seen_filenames.clone();
        let any_exists = files.iter().any(|f| f["exists"].as_bool().unwrap_or(false));

        let unified = serde_json::json!({
            "filename": "_unified",
            "agents": all_agents,
            "exists": any_exists,
            "target_files": all_filenames
        });
        serde_json::to_string(&vec![unified]).map_err(|e| e.to_string())
    } else {
        files.sort_by(|a, b| {
            let fa = a["filename"].as_str().unwrap_or("");
            let fb = b["filename"].as_str().unwrap_or("");
            fa.cmp(fb)
        });
        serde_json::to_string(&files).map_err(|e| e.to_string())
    }
}

/// Returns JSON for the instruction files the next sync writes for the
/// project: `{ files: [{ filename, agents, content, reason }], silent, notes }`.
/// `content` is the exact text sync writes, or null with a `reason` when
/// sync leaves that file alone.  Read-only: nothing is written, so this is
/// safe for read-only projects.
#[tauri::command]
pub fn preview_instruction_files(name: &str) -> Result<String, String> {
    let name = &crate::core::canonical_project_ident(name)?;
    let raw = core::read_project(name)?;
    let project: core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))?;
    let preview = crate::sync::preview_instruction_files(&project)?;
    serde_json::to_string(&preview).map_err(|e| format!("Failed to serialize preview: {}", e))
}

#[tauri::command]
pub fn read_project_file(name: &str, filename: &str) -> Result<String, String> {
    let name = &crate::core::canonical_project_ident(name)?;
    let raw = core::read_project(name)?;
    let project: core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))?;

    // The Silent folder in Silent mode, where sync and the editor keep the
    // instruction files.  The files in the project root are the user's own.
    let instruction_dir = core::instruction_files_dir(&project, false)?;

    if filename == "_unified" {
        // In unified mode, collect all existing agent files and pick the one
        // with the most recently modified timestamp.  This ensures that if the
        // user edits one file externally, the unified view shows the updated
        // content rather than stale content from an arbitrary first file.
        let project_dir = std::path::Path::new(&instruction_dir);
        let mut candidates: Vec<(String, std::time::SystemTime)> = Vec::new();

        let mut seen = std::collections::HashSet::new();
        for agent_id in &project.agents {
            if let Some(a) = agent::from_id(agent_id) {
                let f = a.project_file_name().to_string();
                if seen.contains(&f) {
                    continue;
                }
                seen.insert(f.clone());

                let path = project_dir.join(&f);
                // A CLAUDE.md that only imports AGENTS.md is not the shared text.
                if path.is_file() && !holds_import_placeholder(&project, &instruction_dir, &f) {
                    let mtime = path
                        .metadata()
                        .and_then(|m| m.modified())
                        .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                    candidates.push((f, mtime));
                }
            }
        }

        if candidates.is_empty() {
            return Ok(String::new());
        }

        // Pick the most recently modified file so external edits are visible.
        candidates.sort_by(|a, b| b.1.cmp(&a.1));
        let best = &candidates[0].0;
        core::read_project_file(&instruction_dir, best)
    } else {
        core::read_project_file(&instruction_dir, filename)
    }
}

/// `true` when `filename` in `instruction_dir` holds only an `@AGENTS.md`
/// import Automatic wrote (see [`core::is_agents_md_import_placeholder`]).
fn holds_import_placeholder(
    project: &core::Project,
    instruction_dir: &str,
    filename: &str,
) -> bool {
    let user_content = core::read_project_file(instruction_dir, filename).unwrap_or_default();
    let snapshot = core::read_instruction_snapshot(&project.directory, filename);
    core::is_agents_md_import_placeholder(project, filename, &user_content, snapshot.as_deref())
}

#[tauri::command(async)]
pub fn save_project_file(name: &str, filename: &str, content: &str) -> Result<(), String> {
    let _writes = super::project_sweeps::hold_library_writes();
    super::projects::ensure_writable(name)?;
    let name = &crate::core::canonical_project_ident(name)?;
    let raw = core::read_project(name)?;
    let mut project: core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))?;
    let touched_files = core::resolve_instruction_target_filenames(&project, filename);

    core::save_project_file_for_project(&project, filename, content)?;

    // Record only the files we actually wrote so unrelated conflicts remain visible.
    core::record_instruction_hashes_for_filenames(&mut project, &touched_files);
    Ok(())
}

/// Adopt the current on-disk content of an instruction file into Automatic's
/// editor.  This is a no-op write: the file is read, its user-authored content
/// is extracted (stripping Automatic-managed sections), and then re-written
/// through the normal save path so that managed sections are correctly
/// re-applied.  After this call the file is considered in sync and the
/// conflict is resolved.
///
/// Call this when the user chooses "Use existing file" in the conflict
/// resolution UI.
#[tauri::command(async)]
pub fn adopt_instruction_file(name: &str, filename: &str) -> Result<String, String> {
    let _writes = super::project_sweeps::hold_library_writes();
    super::projects::ensure_writable(name)?;
    let name = &crate::core::canonical_project_ident(name)?;
    let raw = core::read_project(name)?;
    let mut project: core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))?;
    if core::is_claude_import_target(&project, filename) {
        return adopt_into_agents_md(&mut project, filename);
    }
    let touched_files = core::resolve_instruction_target_filenames(&project, filename);

    // read_project_file strips managed sections and returns only user content.
    // In Silent mode the file is the one in the Silent folder, which the
    // conflict is about; the save below writes it back there.
    let instruction_dir = core::instruction_files_dir(&project, false)?;
    let user_content = core::read_project_file(&instruction_dir, filename)?;

    // Re-write through the standard path so rules are correctly applied.
    core::save_project_file_for_project(&project, filename, &user_content)?;

    // Record only the files we actually wrote so unrelated conflicts remain visible.
    core::record_instruction_hashes_for_filenames(&mut project, &touched_files);

    // Return the adopted user content so the frontend can update its editor state.
    Ok(user_content)
}

/// Adopt the text in a `CLAUDE.md` that imports `AGENTS.md`.  CLAUDE.md
/// itself can only hold the import, so its text is added to the end of
/// `AGENTS.md` and Claude still reads it through the import.  In unified
/// mode the result becomes the shared text of every file.  Returns the new
/// `AGENTS.md` user content.  Refuses a linked CLAUDE.md before writing.
fn adopt_into_agents_md(project: &mut core::Project, filename: &str) -> Result<String, String> {
    let directory = core::instruction_files_dir(project, false)?;
    if let Some(reason) =
        core::claude_import_link_refusal(std::path::Path::new(&directory), filename)
    {
        return Err(reason);
    }
    let kept = core::read_project_file(&directory, filename)?;
    let agents_md = core::read_project_file(&directory, core::AGENTS_MD)?;
    let merged = core::append_kept_claude_text(&agents_md, &kept);

    let touched = if project.instruction_mode == "unified" {
        core::save_project_file_for_project(project, "_unified", &merged)?;
        core::resolve_instruction_target_filenames(project, "_unified")
    } else {
        core::save_project_file_for_project(project, core::AGENTS_MD, &merged)?;
        // Writes the import line, whatever text it is given.
        core::save_project_file_for_project(project, filename, &merged)?;
        vec![core::AGENTS_MD.to_string(), filename.to_string()]
    };
    core::record_instruction_hashes_for_filenames(project, &touched);
    Ok(merged)
}

/// Overwrite an instruction file with Automatic's stored content (empty user
/// content plus any configured rules).  This erases any content that was
/// manually added outside of Automatic.
///
/// Call this when the user chooses "Overwrite with Automatic content" in the
/// conflict resolution UI.
#[tauri::command(async)]
pub fn overwrite_instruction_file(name: &str, filename: &str) -> Result<(), String> {
    let _writes = super::project_sweeps::hold_library_writes();
    super::projects::ensure_writable(name)?;
    let name = &crate::core::canonical_project_ident(name)?;
    let raw = core::read_project(name)?;
    let mut project: core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))?;
    let touched_files = core::resolve_instruction_target_filenames(&project, filename);
    let automatic_content = core::resolve_instruction_snapshot_content(&project, filename);

    // Restore the user-authored content Automatic last stored for this file.
    // If no snapshot exists, this falls back to an empty user-content file.
    core::save_project_file_for_project(&project, filename, &automatic_content)?;

    // Record only the files we actually wrote so unrelated conflicts remain visible.
    core::record_instruction_hashes_for_filenames(&mut project, &touched_files);
    Ok(())
}

/// Per-agent instruction file candidate returned by
/// [`inspect_unified_candidates`] for the unified-mode source picker.
#[derive(serde::Serialize)]
pub struct UnifiedCandidate {
    /// Concrete instruction filename (e.g. `"AGENTS.md"`, `"CLAUDE.md"`).
    pub filename: String,
    /// Agent labels whose primary instruction file is this filename.
    pub agent_labels: Vec<String>,
    /// User-authored content currently on disk (managed sections stripped).
    /// Empty string if the file does not exist on disk.
    pub user_content: String,
    /// True if the file exists on disk.
    pub exists: bool,
    /// Last-modified time as milliseconds since the Unix epoch, or `None` if
    /// the file does not exist or its mtime cannot be read.
    pub modified_ms: Option<u64>,
}

/// Result of inspecting the per-agent files in preparation for switching to
/// unified instruction mode.
#[derive(serde::Serialize)]
pub struct UnifiedInspection {
    /// Per-agent files that would be unified, in agent registration order.
    pub candidates: Vec<UnifiedCandidate>,
    /// True if every existing file's user content matches (whitespace-trimmed).
    /// When this is true the frontend can switch silently; otherwise it must
    /// ask the user which file's content should become the unified source.
    pub consistent: bool,
}

/// Inspect a project's per-agent instruction files in preparation for
/// switching to unified mode.
///
/// Returns each unique agent file with its user-authored content (managed
/// sections stripped) and a `consistent` flag.  When `consistent` is `false`
/// the on-disk files have diverged and the frontend must present a picker so
/// the user can choose which file becomes the canonical unified source —
/// switching silently would let one file's content silently overwrite
/// another's via the next save.
#[tauri::command]
pub fn inspect_unified_candidates(name: &str) -> Result<String, String> {
    let name = &crate::core::canonical_project_ident(name)?;
    let raw = core::read_project(name)?;
    let project: core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))?;

    let empty = UnifiedInspection {
        candidates: vec![],
        consistent: true,
    };

    if project.directory.is_empty() {
        return serde_json::to_string(&empty).map_err(|e| e.to_string());
    }

    let instruction_dir = core::instruction_files_dir(&project, false)?;
    let project_dir = std::path::PathBuf::from(&instruction_dir);
    let mut candidates: Vec<UnifiedCandidate> = Vec::new();

    for agent_id in &project.agents {
        let Some(a) = agent::from_id(agent_id) else {
            continue;
        };
        if !a.capabilities().instructions {
            continue;
        }
        let filename = a.project_file_name().to_string();
        let label = a.label().to_string();

        if let Some(existing) = candidates.iter_mut().find(|c| c.filename == filename) {
            if !existing.agent_labels.iter().any(|l| l == &label) {
                existing.agent_labels.push(label);
            }
            continue;
        }

        let path = project_dir.join(&filename);
        let exists = path.is_file();
        let user_content = if exists {
            core::read_project_file(&instruction_dir, &filename).unwrap_or_default()
        } else {
            String::new()
        };
        // CLAUDE.md holding only the `@AGENTS.md` import is not a source:
        // copying it into AGENTS.md would make AGENTS.md import itself.
        if filename != core::AGENTS_MD && core::is_agents_md_import(&user_content) {
            continue;
        }
        let modified_ms = if exists {
            path.metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
        } else {
            None
        };

        candidates.push(UnifiedCandidate {
            filename,
            agent_labels: vec![label],
            user_content,
            exists,
            modified_ms,
        });
    }

    let non_empty: Vec<&str> = candidates
        .iter()
        .filter(|c| c.exists && !c.user_content.trim().is_empty())
        .map(|c| c.user_content.trim())
        .collect();
    let consistent = non_empty.len() < 2 || non_empty.iter().all(|c| *c == non_empty[0]);

    serde_json::to_string(&UnifiedInspection {
        candidates,
        consistent,
    })
    .map_err(|e| e.to_string())
}

/// Switch a project to unified instruction mode.
///
/// `source_filename` must match one of the project's agent instruction files.
/// That file's user-authored content is propagated to **every** agent
/// instruction file — overwriting any divergent content elsewhere — so the
/// project starts unified mode in a consistent state.
///
/// When the project has no agent instruction files, `source_filename` may be
/// empty: only the `instruction_mode` flag is updated.  This permits switching
/// projects with no instruction-capable agents without forcing a picker.
#[tauri::command(async)]
pub fn switch_to_unified_mode(name: &str, source_filename: &str) -> Result<(), String> {
    let _writes = super::project_sweeps::hold_library_writes();
    super::projects::ensure_writable(name)?;
    let name = &crate::core::canonical_project_ident(name)?;
    let raw = core::read_project(name)?;
    let mut project: core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))?;

    let agent_filenames = core::collect_agent_filenames(&project);

    // Guard against the bug that motivated this command: silently switching to
    // unified mode without picking a source file leaves the unified content
    // empty, which then overwrites every per-agent file on the next save.
    if !agent_filenames.is_empty()
        && (source_filename.is_empty() || !agent_filenames.iter().any(|f| f == source_filename))
    {
        return Err(
            "source_filename is required and must match one of the project's agent instruction files"
                .to_string(),
        );
    }

    // Read and check the source before the mode changes, so a refused
    // switch leaves the project as it was.
    let source_content = if source_filename.is_empty() {
        None
    } else {
        let instruction_dir = core::instruction_files_dir(&project, false)?;
        let user_content = core::read_project_file(&instruction_dir, source_filename)?;
        if source_filename != core::AGENTS_MD && core::is_agents_md_import(&user_content) {
            return Err(format!(
                "{source_filename} only imports AGENTS.md, so it cannot be the shared text. \
                 Choose AGENTS.md instead."
            ));
        }
        Some(user_content)
    };

    project.instruction_mode = "unified".to_string();
    project.updated_at = chrono::Utc::now().to_rfc3339();
    let updated_json = serde_json::to_string_pretty(&project).map_err(|e| e.to_string())?;
    core::save_project(name, &updated_json)?;

    if let Some(user_content) = source_content {
        let touched = core::resolve_instruction_target_filenames(&project, "_unified");
        core::save_project_file_for_project(&project, "_unified", &user_content)?;
        core::record_instruction_hashes_for_filenames(&mut project, &touched);
    }

    Ok(())
}

/// Use AI to analyse the project directory and generate a starter markdown body
/// for an agent instruction file (e.g. `CLAUDE.md` or `AGENTS.md`).
///
/// The generated text covers only the **user-authored section** — it does not
/// include Automatic-managed skill/rules blocks.  The frontend previews the
/// result in the editor before the user calls `save_project_file`.
///
/// `filename` is either a concrete filename (e.g. `"CLAUDE.md"`) or the
/// virtual key `"_unified"` for unified-mode projects.  In unified mode the
/// prompt notes that the file will be shared across all configured agents.
#[tauri::command]
pub async fn ai_generate_instruction(name: &str, filename: &str) -> Result<String, String> {
    let name = &crate::core::canonical_project_ident(name)?;
    let raw = core::read_project(name)?;
    let project: core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))?;

    if project.directory.is_empty() {
        return Err("Project has no directory configured".into());
    }

    // Build a project snapshot (directory tree + key config/doc files) so the
    // AI has a rich, factual view of the repository without needing tool calls.
    let snapshot = crate::context::build_project_snapshot(&project.directory)?;

    // Describe which agent(s) will read this file so the AI can tailor wording.
    let agent_context = if filename == "_unified" {
        let labels: Vec<String> = project
            .agents
            .iter()
            .filter_map(|id| crate::agent::from_id(id).map(|a| a.label().to_string()))
            .collect();
        if labels.is_empty() {
            "all configured AI coding agents".to_string()
        } else {
            format!("all configured AI coding agents ({})", labels.join(", "))
        }
    } else {
        // Attempt to map filename → agent label for a friendlier prompt.
        let label = project
            .agents
            .iter()
            .filter_map(|id| crate::agent::from_id(id))
            .find(|a| a.project_file_name() == filename)
            .map(|a| a.label().to_string())
            .unwrap_or_else(|| filename.to_string());
        label
    };

    let existing_content =
        core::read_project_file(&core::instruction_files_dir(&project, false)?, filename)
            .unwrap_or_default();
    let existing_section = if existing_content.trim().is_empty() {
        String::new()
    } else {
        format!(
            "\n\n<existing_user_content>\n{}\n</existing_user_content>\n\
             The user has already written the above content. Improve and expand it — \
             do not discard sections they have already authored.",
            existing_content
        )
    };

    let system = "You are a senior software engineer writing an AI coding agent instruction \
        file for a real software project. Your output is the raw Markdown content \
        of the file — no preamble, no code fences, no meta-commentary. \
        Structure the document with clear ## headings. Cover: \
        (1) Project overview — what the project does and its primary tech stack. \
        (2) Build & run commands. \
        (3) Architecture overview — key modules/directories and what they do. \
        (4) Coding conventions — naming, error handling, typing, style patterns observed in the code. \
        (5) Agent guidance — what the agent should and should not do (e.g. always run tests, \
            never commit secrets, ask before deleting files). \
        Keep each section concise (3–8 bullet points or 2–4 sentences). \
        Use only information evidenced by the snapshot; do not invent facts.";

    let user_msg = format!(
        "Generate a project instruction file for **{}**.\n\
         This file will be read by {}.\n\
         Project name: \"{}\"\n\n\
         Project snapshot:\n{}{}\n\n\
         Write the full Markdown content of the instruction file now.",
        filename, agent_context, project.name, snapshot, existing_section
    );

    crate::core::ai::chat(
        vec![crate::core::ai::AiMessage {
            role: "user".into(),
            content: user_msg,
        }],
        None,
        None,
        Some(system.to_string()),
        Some(4096),
    )
    .await
}

/// Use AI to update an **existing** agent instruction file in-place.
///
/// Unlike `ai_generate_instruction` — which produces a fresh document from
/// scratch and may discard nuance the user has added — this command takes the
/// current content and asks the model to refine it while preserving every
/// deliberate decision the user has already made.
///
/// The prompt explicitly instructs the model to:
/// 1. Keep all sections that are already correct.
/// 2. Update stale facts (e.g. commands, paths, version references) based on
///    the latest project snapshot.
/// 3. Fill in obvious gaps discovered from the snapshot but not yet documented.
/// 4. Maintain the existing structure, tone, and level of detail.
///
/// `filename` and `current_content` must both be supplied by the caller.
/// `current_content` is the raw user-authored Markdown currently in the editor
/// (excluding any Automatic-managed skill/rules blocks).
#[tauri::command]
pub async fn ai_update_instruction(
    name: &str,
    filename: &str,
    current_content: &str,
) -> Result<String, String> {
    let name = &crate::core::canonical_project_ident(name)?;
    let raw = core::read_project(name)?;
    let project: core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))?;

    if project.directory.is_empty() {
        return Err("Project has no directory configured".into());
    }

    if current_content.trim().is_empty() {
        return Err(
            "No existing content to update — use Generate to create the file from scratch".into(),
        );
    }

    let snapshot = crate::context::build_project_snapshot(&project.directory)?;

    let agent_context = if filename == "_unified" {
        let labels: Vec<String> = project
            .agents
            .iter()
            .filter_map(|id| crate::agent::from_id(id).map(|a| a.label().to_string()))
            .collect();
        if labels.is_empty() {
            "all configured AI coding agents".to_string()
        } else {
            format!("all configured AI coding agents ({})", labels.join(", "))
        }
    } else {
        project
            .agents
            .iter()
            .filter_map(|id| crate::agent::from_id(id))
            .find(|a| a.project_file_name() == filename)
            .map(|a| a.label().to_string())
            .unwrap_or_else(|| filename.to_string())
    };

    let system = "You are a senior software engineer updating an existing AI coding agent \
        instruction file for a real software project. \
        Your output is the raw Markdown content of the updated file — \
        no preamble, no code fences, no meta-commentary. \
        Rules you must follow: \
        (1) Preserve every section heading and deliberate decision the user has already authored. \
        (2) Correct any facts that have become stale (commands, file paths, version numbers, \
            module names) based on the project snapshot provided. \
        (3) Add concise new content only where genuine gaps exist — do not pad or repeat. \
        (4) Do not remove or rewrite sections simply to show changes; stability is valuable. \
        (5) Maintain the existing tone and level of detail. \
        Use only information evidenced by the snapshot; do not invent facts.";

    let user_msg = format!(
        "Update the existing project instruction file for **{}**.\n\
         This file is read by {}.\n\
         Project name: \"{}\"\n\n\
         <current_content>\n{}\n</current_content>\n\n\
         Project snapshot (latest state of the repository):\n{}\n\n\
         Return the complete updated Markdown content of the instruction file.",
        filename, agent_context, project.name, current_content, snapshot
    );

    crate::core::ai::chat(
        vec![crate::core::ai::AiMessage {
            role: "user".into(),
            content: user_msg,
        }],
        None,
        None,
        Some(system.to_string()),
        Some(4096),
    )
    .await
}

// ── Doc Notes ────────────────────────────────────────────────────────────────

/// Read the contents of a Markdown note stored in `{project_dir}/.automatic/docs/<name>.md`.
///
/// Returns an empty string if the file does not exist yet (so the frontend
/// can treat it as a new note without an extra existence check).
#[tauri::command]
pub fn read_doc_note(name: &str, note_name: &str) -> Result<String, String> {
    let name = &crate::core::canonical_project_ident(name)?;
    let raw = core::read_project(name)?;
    let project: core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))?;

    if project.directory.is_empty() {
        return Err("Project has no directory configured".into());
    }

    // Notes not written yet read as empty, so the editor can treat them as new.
    match crate::doc_notes::resolve_note(&project.directory, note_name)? {
        Some(note_path) if note_path.exists() => {
            std::fs::read_to_string(&note_path).map_err(|e| format!("Failed to read note: {}", e))
        }
        _ => Ok(String::new()),
    }
}

/// Write a Markdown note to `{project_dir}/.automatic/docs/<name>.md`.
///
/// Creates the `.automatic/docs/` directory if it does not exist.
#[tauri::command]
pub fn save_doc_note(name: &str, note_name: &str, content: &str) -> Result<(), String> {
    super::projects::ensure_writable(name)?;
    let name = &crate::core::canonical_project_ident(name)?;
    let raw = core::read_project(name)?;
    let project: core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))?;

    if project.directory.is_empty() {
        return Err("Project has no directory configured".into());
    }

    crate::doc_notes::check_note_name(note_name)?;
    crate::doc_notes::ensure_notes_dir(&project.directory)?;
    let note_path = crate::doc_notes::resolve_note(&project.directory, note_name)?
        .ok_or_else(|| "The notes folder could not be created".to_string())?;
    std::fs::write(&note_path, content).map_err(|e| format!("Failed to save note: {}", e))
}

/// Delete a Markdown note file from `{project_dir}/.automatic/docs/<name>.md`.
///
/// Returns `Ok(())` if the file did not exist (idempotent).
#[tauri::command]
pub fn delete_doc_note(name: &str, note_name: &str) -> Result<(), String> {
    super::projects::ensure_writable(name)?;
    let name = &crate::core::canonical_project_ident(name)?;
    let raw = core::read_project(name)?;
    let project: core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))?;

    if project.directory.is_empty() {
        return Err("Project has no directory configured".into());
    }

    if let Some(note_path) = crate::doc_notes::resolve_note(&project.directory, note_name)? {
        if note_path.exists() {
            std::fs::remove_file(&note_path).map_err(|e| format!("Failed to delete note: {}", e))?;
        }
    }

    Ok(())
}

/// Returns the list of instruction file conflicts for a project — files that
/// exist on disk with user content that differs from what Automatic has stored.
/// Serialised as a JSON array of [`InstructionFileConflict`] objects.
#[tauri::command]
pub fn get_instruction_file_conflicts(name: &str) -> Result<String, String> {
    let name = &crate::core::canonical_project_ident(name)?;
    let raw = core::read_project(name)?;
    let project: core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))?;

    let dir = std::path::PathBuf::from(&project.directory);
    if project.directory.is_empty() || !dir.exists() {
        return serde_json::to_string(&[] as &[crate::sync::InstructionFileConflict])
            .map_err(|e| e.to_string());
    }

    let conflicts = crate::sync::collect_instruction_conflicts_pub(&project, &dir);
    serde_json::to_string(&conflicts).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Project;
    use tempfile::tempdir;

    #[test]
    fn overwrite_instruction_file_restores_snapshot_content() {
        let _home = crate::core::temp_test_home();
        let project_dir = tempdir().expect("project dir");
        let project = Project {
            name: "test-project".to_string(),
            directory: project_dir.path().display().to_string(),
            agents: vec!["opencode".to_string()],
            ..Default::default()
        };

        let project_json = serde_json::to_string_pretty(&project).expect("project json");
        crate::core::save_project(crate::core::project_ident(&project), &project_json).expect("save project");

        crate::core::save_instruction_snapshot(
            project_dir.path().to_str().unwrap(),
            "AGENTS.md",
            "# Stored Instructions\n\nKeep this.",
        )
        .expect("save snapshot");
        std::fs::write(
            project_dir.path().join("AGENTS.md"),
            "# Different\n\nDisk content",
        )
        .expect("write disk content");

        overwrite_instruction_file(&project.name, "AGENTS.md").expect("overwrite");

        let on_disk =
            std::fs::read_to_string(project_dir.path().join("AGENTS.md")).expect("read file");
        assert!(
            on_disk.contains("# Stored Instructions"),
            "overwrite should restore Automatic's stored snapshot content"
        );
        assert!(
            on_disk.contains("Keep this."),
            "restored file should contain the stored user-authored content"
        );
    }

    /// A saved unified project with Claude and Codex and the import option
    /// on, after one save of `"# Shared"`.
    fn saved_import_project(dir: &std::path::Path) -> Project {
        let mut project = Project {
            name: "import-project".to_string(),
            directory: dir.display().to_string(),
            agents: vec!["claude".to_string(), "codex".to_string()],
            instruction_mode: "unified".to_string(),
            ..Default::default()
        };
        project.agent_options.insert(
            "claude".to_string(),
            crate::core::AgentOptions {
                claude_md_imports_agents_md: true,
                ..Default::default()
            },
        );
        let json = serde_json::to_string_pretty(&project).expect("project json");
        crate::core::save_project(crate::core::project_ident(&project), &json).expect("save");
        crate::core::save_project_file_for_project(&project, "_unified", "# Shared\n")
            .expect("save file");
        project
    }

    #[test]
    fn an_import_only_claude_md_is_never_the_unified_text() {
        let _home = crate::core::temp_test_home();
        let project_dir = tempdir().expect("project dir");
        let project = saved_import_project(project_dir.path());
        // CLAUDE.md is the newest file, so it would win without the check.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(project_dir.path().join("CLAUDE.md"), "@AGENTS.md\n").expect("touch");

        let shared = read_project_file(&project.name, "_unified").expect("read");
        assert_eq!(shared.trim(), "# Shared");

        let raw = inspect_unified_candidates(&project.name).expect("inspect");
        let inspection: serde_json::Value = serde_json::from_str(&raw).expect("json");
        let names: Vec<&str> = inspection["candidates"]
            .as_array()
            .expect("candidates")
            .iter()
            .filter_map(|c| c["filename"].as_str())
            .collect();
        assert_eq!(names, vec!["AGENTS.md"]);
        assert!(switch_to_unified_mode(&project.name, "CLAUDE.md").is_err());
    }

    #[test]
    fn project_file_info_marks_claude_md_as_an_import() {
        let _home = crate::core::temp_test_home();
        let project_dir = tempdir().expect("project dir");
        let mut project = saved_import_project(project_dir.path());
        project.instruction_mode = "per-agent".to_string();
        let json = serde_json::to_string_pretty(&project).expect("project json");
        crate::core::save_project(crate::core::project_ident(&project), &json).expect("save");

        let raw = get_project_file_info(&project.name).expect("info");
        let files: Vec<serde_json::Value> = serde_json::from_str(&raw).expect("json");
        let imports = |name: &str| {
            files
                .iter()
                .find(|f| f["filename"] == name)
                .map(|f| f["imports"].clone())
        };
        assert_eq!(imports("CLAUDE.md"), Some(serde_json::json!("AGENTS.md")));
        assert_eq!(imports("AGENTS.md"), Some(serde_json::Value::Null));
    }

    /// Put `@AGENTS.md` plus a line of the user's own into CLAUDE.md.
    fn add_text_to_claude_md(dir: &std::path::Path) {
        std::fs::write(dir.join("CLAUDE.md"), "@AGENTS.md\n\nAlso lint.\n").expect("edit");
    }

    #[test]
    fn adopt_in_unified_mode_keeps_agents_md_text_and_the_added_lines() {
        let _home = crate::core::temp_test_home();
        let project_dir = tempdir().expect("project dir");
        let project = saved_import_project(project_dir.path());
        add_text_to_claude_md(project_dir.path());

        let adopted = adopt_instruction_file(&project.name, "CLAUDE.md").expect("adopt");

        assert_eq!(adopted, "# Shared\n\nAlso lint.\n");
        let agents = std::fs::read_to_string(project_dir.path().join("AGENTS.md")).unwrap();
        assert!(agents.starts_with("# Shared\n\nAlso lint."), "{agents:?}");
        let claude = std::fs::read_to_string(project_dir.path().join("CLAUDE.md")).unwrap();
        assert_eq!(claude, crate::core::AGENTS_MD_IMPORT);
    }

    #[test]
    fn adopt_in_per_agent_mode_moves_the_added_lines_into_agents_md() {
        let _home = crate::core::temp_test_home();
        let project_dir = tempdir().expect("project dir");
        let mut project = saved_import_project(project_dir.path());
        project.instruction_mode = "per-agent".to_string();
        let json = serde_json::to_string_pretty(&project).expect("project json");
        crate::core::save_project(crate::core::project_ident(&project), &json).expect("save");
        add_text_to_claude_md(project_dir.path());

        let adopted = adopt_instruction_file(&project.name, "CLAUDE.md").expect("adopt");

        assert_eq!(adopted, "# Shared\n\nAlso lint.\n");
        let agents = std::fs::read_to_string(project_dir.path().join("AGENTS.md")).unwrap();
        assert!(agents.starts_with("# Shared\n\nAlso lint."), "{agents:?}");
        let claude = std::fs::read_to_string(project_dir.path().join("CLAUDE.md")).unwrap();
        assert_eq!(claude, crate::core::AGENTS_MD_IMPORT);
    }

    #[test]
    fn a_refused_switch_to_unified_leaves_the_project_per_agent() {
        let _home = crate::core::temp_test_home();
        let project_dir = tempdir().expect("project dir");
        let mut project = saved_import_project(project_dir.path());
        project.instruction_mode = "per-agent".to_string();
        let json = serde_json::to_string_pretty(&project).expect("project json");
        crate::core::save_project(crate::core::project_ident(&project), &json).expect("save");

        assert!(switch_to_unified_mode(&project.name, "CLAUDE.md").is_err());

        let raw = crate::core::read_project(&project.name).expect("read");
        let stored: Project = serde_json::from_str(&raw).expect("json");
        assert_eq!(stored.instruction_mode, "per-agent");
    }

    // ── VEL-716: Silent mode never writes the root agent files ──────────────

    const ROOT_CLAUDE_MD: &str = "# The user's own CLAUDE.md\n";
    const ROOT_AGENTS_MD: &str = "# The user's own AGENTS.md\n";
    const ROOT_MANAGED_RULE: &str =
        "<!-- managed by Automatic — do not edit by hand -->\n\n# Old managed rule\n";

    /// A registered Silent-mode project with root files it must never touch.
    fn saved_silent_project(dir: &std::path::Path, agents: &[&str], mode: &str) -> Project {
        std::fs::write(dir.join("CLAUDE.md"), ROOT_CLAUDE_MD).expect("seed CLAUDE.md");
        std::fs::write(dir.join("AGENTS.md"), ROOT_AGENTS_MD).expect("seed AGENTS.md");
        std::fs::create_dir_all(dir.join(".claude/rules")).expect("rules dir");
        std::fs::write(dir.join(".claude/rules/stale.md"), ROOT_MANAGED_RULE).expect("seed rule");
        std::fs::create_dir_all(dir.join(".automatic/silent")).expect("silent dir");
        let mut project = Project {
            name: "silent-project".to_string(),
            directory: dir.display().to_string(),
            agents: agents.iter().map(|a| a.to_string()).collect(),
            instruction_mode: mode.to_string(),
            mode: crate::core::ProjectMode::Silent,
            ..Default::default()
        };
        project.agent_options.insert(
            "claude".to_string(),
            crate::core::AgentOptions {
                claude_rules_in_dot_claude: true,
                ..Default::default()
            },
        );
        let json = serde_json::to_string_pretty(&project).expect("project json");
        crate::core::save_project(crate::core::project_ident(&project), &json).expect("save");
        project
    }

    fn assert_root_untouched(dir: &std::path::Path) {
        let bytes = |rel: &str| std::fs::read(dir.join(rel)).expect(rel);
        assert_eq!(bytes("CLAUDE.md"), ROOT_CLAUDE_MD.as_bytes(), "root CLAUDE.md changed");
        assert_eq!(bytes("AGENTS.md"), ROOT_AGENTS_MD.as_bytes(), "root AGENTS.md changed");
        assert_eq!(bytes(".claude/rules/stale.md"), ROOT_MANAGED_RULE.as_bytes());
        assert_eq!(
            std::fs::read_dir(dir.join(".claude/rules")).expect("rules").count(),
            1,
            "a root .claude/rules/ file was added or removed"
        );
    }

    fn silent_text(dir: &std::path::Path, file: &str) -> String {
        std::fs::read_to_string(dir.join(".automatic/silent").join(file)).expect(file)
    }

    #[test]
    fn silent_editor_save_and_read_use_the_silent_folder() {
        let _home = crate::core::temp_test_home();
        let project_dir = tempdir().expect("project dir");
        let project = saved_silent_project(project_dir.path(), &["claude", "codex"], "per-agent");

        save_project_file(&project.name, "CLAUDE.md", "# Edited in Automatic\n").expect("save");

        assert_root_untouched(project_dir.path());
        assert!(silent_text(project_dir.path(), "CLAUDE.md").contains("# Edited in Automatic"));
        let shown = read_project_file(&project.name, "CLAUDE.md").expect("read");
        assert_eq!(shown.trim(), "# Edited in Automatic");
    }

    #[test]
    fn silent_adopt_reads_and_writes_the_silent_folder() {
        let _home = crate::core::temp_test_home();
        let project_dir = tempdir().expect("project dir");
        let project = saved_silent_project(project_dir.path(), &["claude", "codex"], "per-agent");
        std::fs::write(
            project_dir.path().join(".automatic/silent/AGENTS.md"),
            "# Changed in the Silent folder\n",
        )
        .expect("edit silent file");

        let adopted = adopt_instruction_file(&project.name, "AGENTS.md").expect("adopt");

        assert_eq!(adopted.trim(), "# Changed in the Silent folder");
        assert_root_untouched(project_dir.path());
        assert!(silent_text(project_dir.path(), "AGENTS.md")
            .contains("# Changed in the Silent folder"));
    }

    #[test]
    fn silent_adopt_into_agents_md_stays_in_the_silent_folder() {
        let _home = crate::core::temp_test_home();
        let project_dir = tempdir().expect("project dir");
        let mut project = saved_silent_project(project_dir.path(), &["claude", "codex"], "unified");
        project
            .agent_options
            .get_mut("claude")
            .expect("claude options")
            .claude_md_imports_agents_md = true;
        let json = serde_json::to_string_pretty(&project).expect("project json");
        crate::core::save_project(crate::core::project_ident(&project), &json).expect("save");
        crate::core::save_project_file_for_project(&project, "_unified", "# Shared\n")
            .expect("save file");
        std::fs::write(
            project_dir.path().join(".automatic/silent/CLAUDE.md"),
            "@AGENTS.md\n\nAlso lint.\n",
        )
        .expect("add text to silent CLAUDE.md");

        let merged = adopt_instruction_file(&project.name, "CLAUDE.md").expect("adopt");

        assert!(merged.contains("# Shared") && merged.contains("Also lint."), "{merged:?}");
        assert_root_untouched(project_dir.path());
        assert!(silent_text(project_dir.path(), "AGENTS.md").contains("Also lint."));
        assert_eq!(silent_text(project_dir.path(), "CLAUDE.md").trim(), "@AGENTS.md");
    }

    #[test]
    fn silent_switch_to_unified_uses_the_silent_folder() {
        let _home = crate::core::temp_test_home();
        let project_dir = tempdir().expect("project dir");
        let project = saved_silent_project(project_dir.path(), &["claude", "codex"], "per-agent");
        std::fs::write(
            project_dir.path().join(".automatic/silent/CLAUDE.md"),
            "# From the Silent CLAUDE.md\n",
        )
        .expect("seed silent CLAUDE.md");

        let raw = inspect_unified_candidates(&project.name).expect("inspect");
        let inspection: serde_json::Value = serde_json::from_str(&raw).expect("json");
        let claude = inspection["candidates"]
            .as_array()
            .expect("candidates")
            .iter()
            .find(|c| c["filename"] == "CLAUDE.md")
            .expect("CLAUDE.md candidate");
        assert_eq!(
            claude["user_content"].as_str().map(str::trim),
            Some("# From the Silent CLAUDE.md")
        );

        switch_to_unified_mode(&project.name, "CLAUDE.md").expect("switch");

        assert_root_untouched(project_dir.path());
        for file in ["CLAUDE.md", "AGENTS.md"] {
            assert!(
                silent_text(project_dir.path(), file).contains("# From the Silent CLAUDE.md"),
                "{file}"
            );
        }
    }
}
