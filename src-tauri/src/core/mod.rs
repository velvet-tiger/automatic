pub mod agents;
mod agent_package;
pub mod ai;
pub mod ai_generate;
mod app_plugins;
pub mod app_update;
mod archive;
mod asset_security;
mod asset_security_rules;
mod author;
pub mod bundled_app_skills;
pub mod bundled_library;
mod bundled_skills;
pub mod library_refresh;
pub mod pqc_sig;
mod library_item_paths;
pub mod cli_install;
pub mod cloud_sync;
pub mod cloud_sync_diff;
pub mod cloud_sync_reconcile;
pub mod cloud_sync_state;
mod commands;
mod context_sources;
mod contexts;
mod credentials;
mod custom_assets;
pub(crate) mod custom_gateway;
mod claude_code_env;
mod claude_dirs;
mod claude_settings_file;
mod discover;
mod deletion_guards;
mod discover_data;
mod editors;
mod env_crypto;
mod flags;
pub(crate) mod frontmatter_scalar;
pub(crate) mod auto_commit;
pub mod git_activity;
pub(crate) mod git_guard;
pub mod git_ops;
pub mod github;
pub mod gitignore;
pub mod worktreeinclude;
pub mod global_mcp;
mod group_profiles;
mod groups;
mod hooks;
mod instructions;
mod integrations;
mod library_writes;
mod mcp_docker;
mod mcp_scope;
mod mcp_connection_status;
mod mcp_usage;
mod mcp_servers;
mod paths;
mod plugins;
mod profile;
mod profile_confirmation;
mod project_files;
pub mod project_discovery;
mod project_keys;
mod project_layout;
mod project_library_use;
mod project_profiles;
mod project_registry;
mod project_resolution;
mod project_store_keys;
mod project_summary_cache;
mod store_migration;
mod projects;
mod read_only;
mod recently_added;
pub mod remote_sources;
pub mod user_writes;
mod rules;
mod rules_injection;
pub(crate) mod secret_store;
mod settings;
mod remote_skill_folders;
mod skill_store;
pub(crate) mod store_reads;
mod skills;
mod subagents;
pub mod task_log;
mod templates;
mod third_party_licences;
pub mod tools;
mod types;
mod whats_new;
mod workflow_skill_migration;

pub use agent_package::*;
pub use app_plugins::*;
pub use archive::*;
pub use asset_security::*;
pub use author::*;
pub use bundled_skills::*;
pub use cloud_sync::*;
pub use commands::*;
pub use context_sources::*;
pub use contexts::*;
pub use credentials::*;
pub use custom_assets::*;
pub use custom_gateway::{
    clear_custom_gateway, custom_gateway_status, save_custom_gateway, ClearedCustomGateway,
    CustomGateway, CustomGatewayStatus,
};
pub use deletion_guards::{ensure_deletable, protection_of, LibraryAssetKind, Protection};
pub use discover::*;
pub use discover_data::init_discover_files;
pub use editors::*;
pub use flags::*;
pub use group_profiles::*;
pub use groups::*;
pub use hooks::*;
pub use instructions::*;
pub use integrations::*;
pub use library_item_paths::{resolve_library_item_path, resolve_skill_source_dir, LibraryItemKind};
pub use mcp_docker::*;
pub use mcp_scope::*;
pub use mcp_connection_status::*;
pub use mcp_usage::*;
pub use mcp_servers::*;
pub(crate) use library_writes::{hold_library_writes, holds_library_writes};
pub use paths::*;
pub use plugins::*;
pub use profile::*;
pub use claude_dirs::{
    forget_writable_folders, mirror_user_directories_to_plan, mirror_user_directories_to_plans, release_writable_folders, PlanMissingFolders, set_group_agents_edit,
    set_project_writable_folders, shown_claude_files, user_settings_directories, RefusedFolder, set_writable_folders_target,
    set_writable_folders_user_consent, sync_writable_folders, writable_folders_apply,
    writable_folders_findings, paste_json as writable_folders_paste_json, DirsTarget, FolderSource, LocalFileState, MissingFolder,
    UserSettingsReason, WantedFolder, WritableFoldersFindings, WritableFoldersSync,
};
pub use profile_confirmation::*;

/// Claude Code's default user settings file, as Automatic writes it: in
/// `CLAUDE_CONFIG_DIR` when the login shell sets it, else `~/.claude`.
pub(crate) fn claude_user_settings_path() -> Result<std::path::PathBuf, String> {
    claude_settings_file::user_settings_path()
}
pub use project_files::*;
pub use project_keys::*;
pub use project_layout::*;
pub use project_library_use::*;
pub use project_profiles::*;
pub(crate) use project_registry::*;
pub use project_resolution::*;
pub use project_store_keys::*;
pub(crate) use project_summary_cache::*;
pub use store_migration::StoreMigrationReport;
pub use projects::*;
pub use read_only::*;
pub use recently_added::*;
pub use rules::*;
pub use rules_injection::*;
pub use secret_store::{check_secret_store_config, set_unlock_prompt, UnlockPrompt};
pub use settings::*;
pub use skill_store::*;
pub use skills::*;
pub use subagents::*;
pub use templates::*;
pub use third_party_licences::*;
pub use tools::*;
pub use types::*;
pub use whats_new::*;
pub use workflow_skill_migration::*;
