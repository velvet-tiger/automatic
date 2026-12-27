mod agent_adopt;
mod autodetect;
mod cleanup;
pub mod drift;
mod engine;
mod entry_match;
pub mod global_mcp;
pub(crate) mod plan_homes;
mod helpers;
mod instruction_preview;
mod mcp_entry_edit;
mod plain_text_cleanup;
mod plain_text_removal;
#[cfg(test)]
mod plain_text_tests;
#[cfg(test)]
mod plain_text_removal_tests;
mod plain_text_values;
mod rebuild;
mod rule_status;
pub(crate) mod session_sets;
mod worktrees;

// Re-export the public API so callers can use `sync::function_name` as before.
pub use autodetect::autodetect_project_dependencies;
pub use cleanup::{get_agent_cleanup_preview, remove_agent_from_project};
pub use drift::{
    check_project_drift, check_project_problems, collect_instruction_conflicts_pub,
    mcp_config_sync_notes, project_sync_warnings, AgentDrift, ProjectSyncWarnings,
    DriftReport, DriftedFile, InstructionFileConflict, MissingSkill, PlainTextFile, ProjectProblem, ProjectProblemKind,
    ProjectProblemsReport, WritableFoldersTargetNotice,
};
pub use plain_text_cleanup::replace_plain_text_values;
pub use plain_text_removal::{remove_plain_text_values, FailedFile, ValuesRemoval};
pub use helpers::{CustomAssetConflict, CustomAssetKind, McpConfigSyncNotes, McpServerNote};
pub(crate) use helpers::{automatic_project_env_value, automatic_server_entry};
pub(crate) use helpers::{
    build_servers_with_values, load_mcp_server_configs, strip_internal_fields,
};
// Contained project reads and writes, shared with the agent writers and the
// core instruction and rule writers.
pub(crate) use helpers::{
    checked_project_write_dir, create_project_dir, escaped_silent_dir, project_write_dir,
    project_write_refusal,
    read_project_text,
    remove_dropped_agent_files, write_project_file, write_project_file_or_skip,
};
// Adopting a custom agent resolves the conflict the scan reported.
pub(crate) use agent_adopt::{
    adopted_agent_markdown, other_agent_files_matching, rewrite_other_agent_files,
    unwritable_other_agent_files, OtherAgentFile,
};
pub(crate) use helpers::{scan_custom_agent, CustomAgentFinding};
pub(crate) use rule_status::{project_rule_current, project_rule_names};

/// Force-write custom agents (empty skip set). Used by overwrite resolution.
pub fn sync_custom_agents_force(
    root: &std::path::Path,
    agents_dir: &std::path::Path,
    custom_agents: &[crate::core::CustomAgent],
    agent: &dyn crate::agent::Agent,
) -> Result<Vec<String>, String> {
    helpers::sync_custom_agents(
        root,
        agents_dir,
        custom_agents,
        agent,
        &std::collections::HashSet::new(),
    )
}
pub use engine::{
    discover_new_agent_mcp_configs, sync_new_project_from_existing_files, sync_project,
    sync_project_without_autodetect, sync_to_directory,
};
pub(crate) use engine::{begin_auto_commit, sync_project_and_commit};
pub use instruction_preview::{
    preview_instruction_files, InstructionFilePreview, InstructionPreview,
};
pub use session_sets::{
    add_to_session_set, create_session_set, remove_session_set_folder, restore_session_set_folder, session_set_of, undo_added_repositories, undo_session_set,
    worktrees_in_set, CreatedSet, CreatedSetRepository, SetFolderRemoval,
};
pub use worktrees::{
    check_out_session_worktree, copy_session_worktree_config, ensure_session_worktree_place, has_pull_request_folder_name, is_pull_request_branch, is_pull_request_worktree, takes_pull_request_folder_name, create_review_worktree, create_session_worktree, remove_session_worktree, undo_session_worktree, session_worktree_branch, restore_session_worktree, session_repositories, sync_linked_worktree, unsynced_linked_worktree,
    BranchRemoval, CreatedWorktree, pull_request_base_ref, PullRequestCheckout, PullRequestPurpose, Remember, RestoredWorktree, review_worktree_folder, SessionRepositories, SessionWorktreeRemoval, UntrackedFiles, WorktreeRemoval, WorktreeSync, WorktreeWatch,
};
pub(crate) use worktrees::{checked_out_branch, holds_only_ds_store, linked_worktrees, lost_git_record, main_checkout_of, shown_path};
pub use rebuild::{
    rebuild_instruction_snapshots, rebuild_project_state, rebuild_project_with_refusals,
};
