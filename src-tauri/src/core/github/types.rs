//! What the GitHub pull request features return to the app, and the choices
//! the app sends in. Field names are camelCase for the frontend.

use serde::{Deserialize, Serialize};

/// Where the GitHub token came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CredentialSource {
    /// `gh auth token`: the GitHub CLI is installed and signed in.
    Gh,
    /// A personal access token the user saved in Automatic.
    Token,
    /// No token: the user must sign in to the GitHub CLI or save a token.
    None,
}

/// Whether Automatic can reach GitHub, and as whom.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubStatus {
    pub source: CredentialSource,
    /// The signed-in user, when the token works.
    pub login: Option<String>,
    /// Whether the GitHub CLI was found on `PATH`.
    pub gh_installed: bool,
    /// Why the token in use does not work, when it does not.
    pub problem: Option<String>,
    /// GitHub rejected the token (HTTP 401), so the sign-in is gone. False
    /// when the check failed for another reason, such as no network, and
    /// the token may still work.
    pub rejected: bool,
}

/// Why a pull request is in the inbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InboxReason {
    ReviewRequested,
    Authored,
    Assigned,
    Mentioned,
}

/// An Automatic project whose git `origin` is a pull request's repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTag {
    /// The project's `local_key`, or its name while it has none.
    pub key: String,
    pub name: String,
    /// The folder name of the repository inside the project, when the
    /// project folder holds several repositories. `None` when the project
    /// folder is the repository.
    pub repository: Option<String>,
    /// This machine treats the project as read-only.
    pub read_only: bool,
    /// The GitHub owner (organisation or user) of the repository, as its
    /// `origin` names it. The Pull Requests page groups projects by it.
    pub owner: String,
}

/// A user as GitHub shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Actor {
    pub login: String,
    pub avatar_url: Option<String>,
}

/// A pull request label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    pub name: String,
    /// Six hex digits, without `#`.
    pub color: String,
}

/// GitHub's overall review state of a pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReviewDecision {
    Approved,
    ChangesRequested,
    ReviewRequired,
    #[serde(other)]
    Unknown,
}

/// Whether GitHub can merge the pull request without conflicts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Mergeable {
    Mergeable,
    Conflicting,
    #[serde(other)]
    Unknown,
}

/// The combined state of a commit's checks and statuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ChecksState {
    Success,
    Failure,
    Error,
    Pending,
    Expected,
    #[serde(other)]
    Unknown,
}

/// A pull request's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PullState {
    Open,
    Closed,
    Merged,
    #[serde(other)]
    Unknown,
}

/// One pull request in the inbox list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullSummary {
    pub number: u64,
    pub title: String,
    pub url: String,
    /// `owner/name`.
    pub repo: String,
    pub author: Option<Actor>,
    pub is_draft: bool,
    pub created_at: String,
    pub updated_at: String,
    pub review_decision: Option<ReviewDecision>,
    pub mergeable: Mergeable,
    pub checks: Option<ChecksState>,
    pub additions: u64,
    pub deletions: u64,
    pub head_ref: String,
    pub base_ref: String,
    /// The head branch is in another repository, such as a fork. Its
    /// name is then not one of this repository's branches, so it never
    /// identifies an Automatic session.
    pub is_cross_repository: bool,
    pub labels: Vec<Label>,
    /// Why it is listed, in a fixed order.
    pub reasons: Vec<InboxReason>,
    pub projects: Vec<ProjectTag>,
}

/// Every open pull request involving the signed-in user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inbox {
    /// The GitHub login of the account the list was fetched as.
    pub login: String,
    /// Newest update first.
    pub pulls: Vec<PullSummary>,
    /// A search had more results than one page holds, so some are missing.
    pub truncated: bool,
    /// Every project whose repository is on github.com, for the project
    /// filter.
    pub projects: Vec<ProjectTag>,
}

/// Every open pull request in one project's github.com repositories.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPulls {
    /// The GitHub login of the account the list was fetched as.
    pub login: String,
    /// Newest update first. Their `reasons` are empty, as nothing here says
    /// how the user is involved.
    pub pulls: Vec<PullSummary>,
    /// A repository had more open pull requests than one page holds, so
    /// some are missing.
    pub truncated: bool,
    /// The repositories GitHub could not read for the user, as `owner/name`.
    pub unreadable: Vec<String>,
    /// The folder names of repositories whose `origin` could not be read, so
    /// which repository each one is stays unknown.
    pub unreadable_folders: Vec<String>,
    /// How many github.com repositories the project holds. With none, an
    /// empty list says nothing about pull requests.
    pub repository_count: usize,
    /// How many of those were left out, as the project holds more than one
    /// load reads.
    pub skipped_count: usize,
}

/// A merge method. Only the ones the repository allows are offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

/// A whole-pull-request review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReviewEvent {
    Approve,
    RequestChanges,
    Comment,
}

impl ReviewEvent {
    /// Whether GitHub requires a body for this review.
    pub fn needs_body(self) -> bool {
        matches!(self, ReviewEvent::RequestChanges | ReviewEvent::Comment)
    }
}

/// The outcome of one check run or commit status, simplified for display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CheckOutcome {
    Success,
    Failure,
    Pending,
    Neutral,
    Skipped,
}

/// One check run or commit status on the pull request's head commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckItem {
    pub name: String,
    pub outcome: CheckOutcome,
    pub description: Option<String>,
    pub url: Option<String>,
}

/// A reviewer's latest review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewItem {
    pub author: Option<Actor>,
    /// `APPROVED`, `CHANGES_REQUESTED`, `COMMENTED`, `DISMISSED` or `PENDING`.
    pub state: String,
    pub body: String,
    pub submitted_at: Option<String>,
}

/// Everything the detail pane shows apart from the files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullDetail {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub repo: String,
    pub state: PullState,
    pub body: String,
    pub author: Option<Actor>,
    pub is_draft: bool,
    pub created_at: String,
    pub updated_at: String,
    pub review_decision: Option<ReviewDecision>,
    pub mergeable: Mergeable,
    pub checks_state: Option<ChecksState>,
    pub checks: Vec<CheckItem>,
    /// More checks exist than one page holds.
    pub checks_truncated: bool,
    pub reviews: Vec<ReviewItem>,
    pub additions: u64,
    pub deletions: u64,
    pub changed_files: u64,
    pub head_ref: String,
    pub base_ref: String,
    /// The head commit the user is looking at. A merge or review names it,
    /// so GitHub refuses either one if the branch moved since.
    pub head_ref_oid: String,
    /// The head branch is in another repository, such as a fork. A push
    /// to the base repository's `origin` cannot update it, and its name is
    /// not one of this repository's branches, so it never identifies an
    /// Automatic session.
    pub is_cross_repository: bool,
    pub labels: Vec<Label>,
    pub viewer_can_update: bool,
    pub viewer_did_author: bool,
    /// The viewer has write access or more, so GitHub lets them merge.
    pub viewer_can_merge: bool,
    /// The merge methods the repository allows.
    pub merge_methods: Vec<MergeMethod>,
    pub projects: Vec<ProjectTag>,
}

/// One changed file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullFile {
    pub filename: String,
    pub previous_filename: Option<String>,
    /// `added`, `removed`, `modified`, `renamed`, `copied`, `changed` or
    /// `unchanged`.
    pub status: String,
    pub additions: u64,
    pub deletions: u64,
    /// The unified diff, or `None` when GitHub sent none (a binary or very
    /// large file).
    pub patch: Option<String>,
}

/// A pull request's changed files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullFiles {
    pub files: Vec<PullFile>,
    /// Some files or diffs are missing: the file limit was reached, or
    /// GitHub sent a file without its diff.
    pub truncated: bool,
}

/// The result of a merge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeOutcome {
    pub merged: bool,
    pub message: String,
}
