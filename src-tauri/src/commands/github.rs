//! Tauri commands for the GitHub pull request inbox. Thin wrappers over
//! `core::github`, which runs its blocking work (the GitHub CLI, the
//! keychain, git) off the async runtime itself.

use crate::core::github::{
    self, GitHubStatus, Inbox, MergeMethod, MergeOutcome, ProjectPulls, PullDetail, PullFiles, ReviewEvent,
};

/// Where the GitHub token comes from, and who it signs in as. `recheck`
/// asks the GitHub CLI again when it had no token.
#[tauri::command]
pub async fn github_status(recheck: bool) -> Result<GitHubStatus, String> {
    github::status(recheck).await
}

/// Check a personal access token with GitHub and save it.
#[tauri::command]
pub async fn github_save_token(token: String) -> Result<GitHubStatus, String> {
    github::save_token(token).await
}

/// Remove the saved personal access token.
#[tauri::command]
pub async fn github_clear_token() -> Result<GitHubStatus, String> {
    github::clear_token().await
}

/// Every open pull request involving the signed-in user.
#[tauri::command]
pub async fn github_inbox() -> Result<Inbox, String> {
    github::inbox().await
}

/// Every open pull request in the github.com repositories of the project
/// with key `project` (see `ProjectTag::key`).
#[tauri::command]
pub async fn github_project_pulls(project: String) -> Result<ProjectPulls, String> {
    github::project_pulls(project).await
}

/// One pull request's description, checks, reviews and merge options.
#[tauri::command]
pub async fn github_pull_detail(owner: String, repo: String, number: u64) -> Result<PullDetail, String> {
    github::pull_detail(owner, repo, number).await
}

/// One pull request's changed files and diffs.
#[tauri::command]
pub async fn github_pull_files(owner: String, repo: String, number: u64) -> Result<PullFiles, String> {
    github::pull_files(owner, repo, number).await
}

/// Submit a whole-pull-request review of the commit `head_oid`.
#[tauri::command]
pub async fn github_submit_review(
    owner: String,
    repo: String,
    number: u64,
    event: ReviewEvent,
    body: String,
    head_oid: String,
) -> Result<(), String> {
    github::submit_review(owner, repo, number, event, body, head_oid).await
}

/// Merge the pull request, only if its head is still `head_oid`.
#[tauri::command]
pub async fn github_merge_pull(
    owner: String,
    repo: String,
    number: u64,
    method: MergeMethod,
    head_oid: String,
) -> Result<MergeOutcome, String> {
    github::merge(owner, repo, number, method, head_oid).await
}
