//! The GraphQL queries the inbox, a project's list and the detail pane run, the response
//! shapes they read, and the pure mapping from those to [`super::types`].

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use super::types::{
    Actor, CheckItem, CheckOutcome, ChecksState, InboxReason, Label, MergeMethod, Mergeable, ProjectTag,
    ProjectPulls, PullDetail, PullState, PullSummary, ReviewDecision, ReviewItem,
};
use super::validate::RepoSlug;

/// Results per search. GitHub's search allows at most 100 per page.
const SEARCH_PAGE: u32 = 50;

/// The search every inbox query starts with: open pull requests in
/// repositories that are not archived.
const SEARCH_BASE: &str = "is:open is:pr archived:false sort:updated-desc";

/// Each inbox search: the response alias ([`InboxData`] reads it) and the
/// search qualifier.
const INBOX_SEARCHES: [(&str, &str); 4] = [
    ("reviewRequested", "review-requested:@me"),
    ("authored", "author:@me"),
    ("assigned", "assignee:@me"),
    ("mentioned", "mentions:@me"),
];

/// Open pull requests read from each repository. GitHub allows at most 100.
const REPO_PAGE: u32 = 50;

/// Repositories read in one request. More are split over several requests,
/// so a project holding many repositories stays inside GitHub's time limit
/// for one query.
const REPOS_PER_REQUEST: usize = 5;

/// The fields the lists show, for each pull request.
const PULL_FIELDS: &str = "id number title url isDraft createdAt updatedAt reviewDecision mergeable \
additions deletions headRefName baseRefName isCrossRepository \
author { login avatarUrl } repository { nameWithOwner } \
labels(first: 10) { nodes { name color } } \
commits(last: 1) { nodes { commit { statusCheckRollup { state } } } }";

/// The inbox query: the signed-in login, then one aliased search per
/// reason. Built from constants only, so nothing the user typed reaches it.
pub(crate) fn inbox_query() -> String {
    let searches: Vec<String> = INBOX_SEARCHES
        .iter()
        .map(|(alias, qualifier)| {
            format!(
                "{alias}: search(query: \"{SEARCH_BASE} {qualifier}\", type: ISSUE, first: {SEARCH_PAGE}) \
                 {{ issueCount nodes {{ __typename ... on PullRequest {{ {PULL_FIELDS} }} }} }}"
            )
        })
        .collect();
    format!("query Inbox {{ viewer {{ login }} {} }}", searches.join(" "))
}

/// One request for the open pull requests of some repositories.
#[derive(Debug)]
pub(crate) struct ProjectPullsRequest {
    pub query: String,
    /// `owner0`, `name0`, `owner1` and so on.
    pub variables: BTreeMap<String, String>,
    /// The repositories asked for, in the order of their aliases.
    pub slugs: Vec<RepoSlug>,
}

/// The requests that read the open pull requests of `slugs`, at most
/// [`REPOS_PER_REQUEST`] repositories each. Without repositories there is
/// still one request, for the signed-in login alone.
pub(crate) fn project_pulls_requests(slugs: &[RepoSlug]) -> Vec<ProjectPullsRequest> {
    if slugs.is_empty() {
        return vec![project_pulls_request(slugs)];
    }
    slugs.chunks(REPOS_PER_REQUEST).map(project_pulls_request).collect()
}

/// The response alias of the repository at `index` in a request.
fn repo_alias(index: usize) -> String {
    format!("repo{index}")
}

/// One request for `slugs`. Owners and names go in as variables, so no text
/// from a repository's config reaches the query.
fn project_pulls_request(slugs: &[RepoSlug]) -> ProjectPullsRequest {
    let mut declared = Vec::new();
    let mut variables = BTreeMap::new();
    let mut repositories = String::new();
    for (index, slug) in slugs.iter().enumerate() {
        declared.push(format!("$owner{index}: String!, $name{index}: String!"));
        variables.insert(format!("owner{index}"), slug.owner().to_string());
        variables.insert(format!("name{index}"), slug.name().to_string());
        repositories.push_str(&format!(
            " {}: repository(owner: $owner{index}, name: $name{index}) {{ \
             pullRequests(states: OPEN, first: {REPO_PAGE}, orderBy: {{field: UPDATED_AT, direction: DESC}}) \
             {{ totalCount nodes {{ {PULL_FIELDS} }} }} }}",
            repo_alias(index)
        ));
    }
    let declared = if declared.is_empty() { String::new() } else { format!("({})", declared.join(", ")) };
    ProjectPullsRequest {
        query: format!("query ProjectPulls{declared} {{ viewer {{ login }}{repositories} }}"),
        variables,
        slugs: slugs.to_vec(),
    }
}

/// The detail query. Owner, name and number go in as variables.
pub(crate) const DETAIL_QUERY: &str = "query Detail($owner: String!, $name: String!, $number: Int!) { \
repository(owner: $owner, name: $name) { nameWithOwner viewerPermission mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed \
pullRequest(number: $number) { number title url body state isDraft createdAt updatedAt reviewDecision mergeable \
additions deletions changedFiles headRefName baseRefName headRefOid isCrossRepository viewerCanUpdate viewerDidAuthor \
author { login avatarUrl } labels(first: 20) { nodes { name color } } \
latestReviews(first: 30) { nodes { author { login avatarUrl } state body submittedAt } } \
commits(last: 1) { nodes { commit { statusCheckRollup { state contexts(first: 100) { totalCount nodes { \
__typename ... on CheckRun { name status conclusion detailsUrl } \
... on StatusContext { context state targetUrl description } } } } } } } } } }";

/// The detail query's variables.
#[derive(Debug, Serialize)]
pub(crate) struct DetailVariables<'a> {
    pub owner: &'a str,
    pub name: &'a str,
    pub number: u64,
}

// ── Response envelope ────────────────────────────────────────────────────────

/// A GraphQL response. GitHub can return data and errors together, for
/// example when one field was not readable.
#[derive(Debug, Deserialize)]
pub(crate) struct Response<T> {
    pub data: Option<T>,
    #[serde(default)]
    pub errors: Vec<ResponseError>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ResponseError {
    pub message: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
}

/// Why a GraphQL response holds no usable data.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ResponseFailure {
    RateLimited,
    Failed(String),
}

/// The response's data. Errors that came with data are dropped, since the
/// data is still usable. With no data, the first error explains why.
pub(crate) fn take_data<T>(response: Response<T>) -> Result<T, ResponseFailure> {
    if let Some(data) = response.data {
        return Ok(data);
    }
    match response.errors.into_iter().next() {
        Some(e) if e.kind.as_deref() == Some("RATE_LIMITED") => Err(ResponseFailure::RateLimited),
        Some(e) => Err(ResponseFailure::Failed(e.message)),
        None => Err(ResponseFailure::Failed("GitHub sent an empty response".to_string())),
    }
}

// ── Shared response pieces ───────────────────────────────────────────────────

/// A GraphQL connection's `nodes`, any of which can be null.
#[derive(Debug, Deserialize)]
pub(crate) struct Nodes<T> {
    #[serde(default = "Vec::new")]
    pub nodes: Vec<Option<T>>,
}

impl<T> Default for Nodes<T> {
    fn default() -> Self {
        Self { nodes: Vec::new() }
    }
}

impl<T> Nodes<T> {
    fn into_items(self) -> impl Iterator<Item = T> {
        self.nodes.into_iter().flatten()
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RepoName {
    pub name_with_owner: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CommitNode<C> {
    pub commit: C,
}

// ── Inbox ────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InboxData {
    /// The account the token belongs to, so the list is filed under the
    /// account that fetched it.
    pub viewer: Viewer,
    pub review_requested: SearchResult,
    pub authored: SearchResult,
    pub assigned: SearchResult,
    pub mentioned: SearchResult,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Viewer {
    pub login: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SearchResult {
    pub issue_count: u64,
    #[serde(default)]
    pub nodes: Vec<Option<SearchNode>>,
}

/// A search result, told apart by `__typename`. The searches ask for pull
/// requests only, so another type is skipped. A pull request that does not
/// parse is an error, not a silent gap in the list.
#[derive(Debug, Deserialize)]
#[serde(tag = "__typename")]
pub(crate) enum SearchNode {
    PullRequest(Box<PullNode>),
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PullNode {
    pub id: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub is_draft: bool,
    pub created_at: String,
    pub updated_at: String,
    pub review_decision: Option<ReviewDecision>,
    pub mergeable: Mergeable,
    pub additions: u64,
    pub deletions: u64,
    pub head_ref_name: String,
    pub base_ref_name: String,
    pub is_cross_repository: bool,
    pub author: Option<Actor>,
    pub repository: RepoName,
    #[serde(default)]
    pub labels: Option<Nodes<Label>>,
    #[serde(default)]
    pub commits: Nodes<CommitNode<RollupCommit>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RollupCommit {
    pub status_check_rollup: Option<RollupState>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct RollupState {
    pub state: ChecksState,
}

/// The inbox's pull requests, each listed once with every reason it was
/// found for, newest update first. `tags` gives the projects of a
/// repository (`owner/name`). The second value is true when a search had
/// more results than its page.
pub(crate) fn map_inbox(data: InboxData, tags: impl Fn(&str) -> Vec<ProjectTag>) -> (Vec<PullSummary>, bool) {
    let searches = [
        (data.review_requested, InboxReason::ReviewRequested),
        (data.authored, InboxReason::Authored),
        (data.assigned, InboxReason::Assigned),
        (data.mentioned, InboxReason::Mentioned),
    ];
    let mut truncated = false;
    let mut by_id: HashMap<String, PullSummary> = HashMap::new();
    for (result, reason) in searches {
        let found: Vec<Box<PullNode>> = result
            .nodes
            .into_iter()
            .flatten()
            .filter_map(|node| match node {
                SearchNode::PullRequest(pull) => Some(pull),
                SearchNode::Other => None,
            })
            .collect();
        if result.issue_count > found.len() as u64 {
            truncated = true;
        }
        for pull in found {
            let pull = *pull;
            match by_id.get_mut(&pull.id) {
                Some(existing) => {
                    if !existing.reasons.contains(&reason) {
                        existing.reasons.push(reason);
                        existing.reasons.sort();
                    }
                }
                None => {
                    let id = pull.id.clone();
                    let projects = tags(&pull.repository.name_with_owner);
                    by_id.insert(id, summary_of(pull, vec![reason], projects));
                }
            }
        }
    }
    let mut pulls: Vec<PullSummary> = by_id.into_values().collect();
    newest_first(&mut pulls);
    (pulls, truncated)
}

/// Sort by newest update, then by repository and number, so the order is
/// the same on every load.
fn newest_first(pulls: &mut [PullSummary]) {
    pulls.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.repo.cmp(&b.repo))
            .then_with(|| a.number.cmp(&b.number))
    });
}

fn summary_of(pull: PullNode, reasons: Vec<InboxReason>, projects: Vec<ProjectTag>) -> PullSummary {
    PullSummary {
        number: pull.number,
        title: pull.title,
        url: pull.url,
        repo: pull.repository.name_with_owner,
        author: pull.author,
        is_draft: pull.is_draft,
        created_at: pull.created_at,
        updated_at: pull.updated_at,
        review_decision: pull.review_decision,
        mergeable: pull.mergeable,
        checks: pull
            .commits
            .into_items()
            .last()
            .and_then(|node| node.commit.status_check_rollup)
            .map(|rollup| rollup.state),
        additions: pull.additions,
        deletions: pull.deletions,
        head_ref: pull.head_ref_name,
        base_ref: pull.base_ref_name,
        is_cross_repository: pull.is_cross_repository,
        labels: pull.labels.map(|l| l.into_items().collect()).unwrap_or_default(),
        reasons,
        projects,
    }
}

// ── A project's repositories ─────────────────────────────────────────────────

/// The response to a [`ProjectPullsRequest`].
#[derive(Debug, Deserialize)]
pub(crate) struct ProjectPullsData {
    pub viewer: Viewer,
    /// Each repository by its alias. Null when GitHub could not read it.
    /// The error that explains it is dropped with the rest (see
    /// [`take_data`]), so the null must be reported.
    #[serde(flatten)]
    pub repositories: HashMap<String, Option<RepoPulls>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RepoPulls {
    pub pull_requests: Option<PullConnection>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PullConnection {
    pub total_count: u64,
    #[serde(default)]
    pub nodes: Vec<Option<PullNode>>,
}

/// One project's open pull requests from the answers to its requests, each
/// with the repositories it asked for. A pull request is listed once, even
/// when two names lead to its repository. `tags` gives the projects of a
/// repository (`owner/name`). They are looked up by the name asked for as
/// well, since GitHub answers for a renamed repository under its new name.
/// Counts the repositories asked for. The caller adds what was never asked.
pub(crate) fn map_project_pulls(
    answers: Vec<(Vec<RepoSlug>, ProjectPullsData)>,
    tags: impl Fn(&str) -> Vec<ProjectTag>,
) -> Result<ProjectPulls, String> {
    let login = answers.first().map(|(_, data)| data.viewer.login.clone()).ok_or("GitHub sent no answer")?;
    let repository_count = answers.iter().map(|(slugs, _)| slugs.len()).sum();
    let mut truncated = false;
    let mut unreadable = Vec::new();
    let mut by_id: HashMap<String, PullSummary> = HashMap::new();
    for (slugs, mut data) in answers {
        for (index, slug) in slugs.iter().enumerate() {
            let read = data.repositories.remove(&repo_alias(index)).flatten().and_then(|repo| repo.pull_requests);
            let Some(connection) = read else {
                unreadable.push(slug.full());
                continue;
            };
            let found: Vec<PullNode> = connection.nodes.into_iter().flatten().collect();
            truncated |= connection.total_count > found.len() as u64;
            for pull in found {
                let mut projects = tags(&slug.full());
                projects.extend(tags(&pull.repository.name_with_owner));
                let id = pull.id.clone();
                let listed = by_id.entry(id).or_insert_with(|| summary_of(pull, Vec::new(), Vec::new()));
                for tag in projects {
                    if !listed.projects.contains(&tag) {
                        listed.projects.push(tag);
                    }
                }
            }
        }
    }
    let mut pulls: Vec<PullSummary> = by_id.into_values().collect();
    newest_first(&mut pulls);
    Ok(ProjectPulls {
        login,
        pulls,
        truncated,
        unreadable,
        unreadable_folders: Vec::new(),
        repository_count,
        skipped_count: 0,
    })
}

// ── Detail ───────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub(crate) struct DetailData {
    pub repository: Option<DetailRepo>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DetailRepo {
    pub name_with_owner: String,
    /// `ADMIN`, `MAINTAIN`, `WRITE`, `TRIAGE` or `READ`. Null when GitHub
    /// does not say.
    pub viewer_permission: Option<String>,
    pub merge_commit_allowed: bool,
    pub squash_merge_allowed: bool,
    pub rebase_merge_allowed: bool,
    pub pull_request: Option<DetailPull>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DetailPull {
    pub number: u64,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub body: String,
    pub state: PullState,
    pub is_draft: bool,
    pub created_at: String,
    pub updated_at: String,
    pub review_decision: Option<ReviewDecision>,
    pub mergeable: Mergeable,
    pub additions: u64,
    pub deletions: u64,
    pub changed_files: u64,
    pub head_ref_name: String,
    pub base_ref_name: String,
    pub head_ref_oid: String,
    pub is_cross_repository: bool,
    pub viewer_can_update: bool,
    pub viewer_did_author: bool,
    pub author: Option<Actor>,
    #[serde(default)]
    pub labels: Option<Nodes<Label>>,
    #[serde(default)]
    pub latest_reviews: Option<Nodes<DetailReview>>,
    #[serde(default)]
    pub commits: Nodes<CommitNode<DetailCommit>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DetailReview {
    pub author: Option<Actor>,
    pub state: String,
    #[serde(default)]
    pub body: String,
    pub submitted_at: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DetailCommit {
    pub status_check_rollup: Option<DetailRollup>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct DetailRollup {
    pub state: ChecksState,
    pub contexts: CheckContexts,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CheckContexts {
    pub total_count: u64,
    #[serde(default)]
    pub nodes: Vec<Option<CheckContext>>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "__typename")]
pub(crate) enum CheckContext {
    CheckRun(CheckRun),
    StatusContext(StatusContext),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CheckRun {
    pub name: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub details_url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StatusContext {
    pub context: String,
    pub state: String,
    pub target_url: Option<String>,
    pub description: Option<String>,
}

/// The detail pane's data, or an error when the repository or the pull
/// request cannot be read.
pub(crate) fn map_detail(data: DetailData, projects: Vec<ProjectTag>) -> Result<PullDetail, String> {
    let repo = data
        .repository
        .ok_or("The repository was not found, or your token cannot read it")?;
    let merge_methods = allowed_merge_methods(&repo);
    let viewer_can_merge = can_merge(repo.viewer_permission.as_deref());
    let pull = repo.pull_request.ok_or("The pull request was not found")?;
    let rollup = pull.commits.into_items().last().and_then(|node| node.commit.status_check_rollup);
    let (checks_state, checks, checks_truncated) = match rollup {
        Some(rollup) => {
            let total = rollup.contexts.total_count;
            let items: Vec<CheckItem> = rollup.contexts.nodes.into_iter().flatten().map(check_item).collect();
            let truncated = total > items.len() as u64;
            (Some(rollup.state), items, truncated)
        }
        None => (None, Vec::new(), false),
    };
    Ok(PullDetail {
        number: pull.number,
        title: pull.title,
        url: pull.url,
        repo: repo.name_with_owner,
        state: pull.state,
        body: pull.body,
        author: pull.author,
        is_draft: pull.is_draft,
        created_at: pull.created_at,
        updated_at: pull.updated_at,
        review_decision: pull.review_decision,
        mergeable: pull.mergeable,
        checks_state,
        checks,
        checks_truncated,
        reviews: pull
            .latest_reviews
            .map(|r| {
                r.into_items()
                    .map(|review| ReviewItem {
                        author: review.author,
                        state: review.state,
                        body: review.body,
                        submitted_at: review.submitted_at,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        additions: pull.additions,
        deletions: pull.deletions,
        changed_files: pull.changed_files,
        head_ref: pull.head_ref_name,
        base_ref: pull.base_ref_name,
        head_ref_oid: pull.head_ref_oid,
        is_cross_repository: pull.is_cross_repository,
        labels: pull.labels.map(|l| l.into_items().collect()).unwrap_or_default(),
        viewer_can_update: pull.viewer_can_update,
        viewer_did_author: pull.viewer_did_author,
        viewer_can_merge,
        merge_methods,
        projects,
    })
}

/// Whether the viewer's permission lets them merge: write access or more.
/// The author of a pull request from a fork can update it without it.
fn can_merge(permission: Option<&str>) -> bool {
    matches!(permission, Some("WRITE" | "MAINTAIN" | "ADMIN"))
}

fn allowed_merge_methods(repo: &DetailRepo) -> Vec<MergeMethod> {
    [
        (repo.merge_commit_allowed, MergeMethod::Merge),
        (repo.squash_merge_allowed, MergeMethod::Squash),
        (repo.rebase_merge_allowed, MergeMethod::Rebase),
    ]
    .into_iter()
    .filter_map(|(allowed, method)| allowed.then_some(method))
    .collect()
}

fn check_item(context: CheckContext) -> CheckItem {
    match context {
        CheckContext::CheckRun(run) => CheckItem {
            outcome: check_run_outcome(&run.status, run.conclusion.as_deref()),
            name: run.name,
            description: None,
            url: run.details_url,
        },
        CheckContext::StatusContext(status) => CheckItem {
            outcome: status_outcome(&status.state),
            name: status.context,
            description: status.description,
            url: status.target_url,
        },
    }
}

/// A check run's outcome. A run that has not finished is pending.
fn check_run_outcome(status: &str, conclusion: Option<&str>) -> CheckOutcome {
    if status != "COMPLETED" {
        return CheckOutcome::Pending;
    }
    match conclusion {
        Some("SUCCESS") => CheckOutcome::Success,
        Some("NEUTRAL") => CheckOutcome::Neutral,
        Some("SKIPPED") | Some("STALE") => CheckOutcome::Skipped,
        Some(_) => CheckOutcome::Failure,
        None => CheckOutcome::Pending,
    }
}

/// A commit status's outcome.
fn status_outcome(state: &str) -> CheckOutcome {
    match state {
        "SUCCESS" => CheckOutcome::Success,
        "FAILURE" | "ERROR" => CheckOutcome::Failure,
        _ => CheckOutcome::Pending,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INBOX_FIXTURE: &str = r#"{
      "data": {
        "viewer": { "login": "ana" },
        "reviewRequested": { "issueCount": 1, "nodes": [
          { "__typename": "PullRequest", "id": "PR_1", "number": 7, "title": "Add login", "url": "https://github.com/acme/web/pull/7",
            "isDraft": false, "createdAt": "2026-12-01T00:00:00Z", "updatedAt": "2026-12-10T00:00:00Z",
            "reviewDecision": "REVIEW_REQUIRED", "mergeable": "MERGEABLE", "additions": 10, "deletions": 2,
            "headRefName": "login", "baseRefName": "main", "isCrossRepository": false,
            "author": { "login": "ana", "avatarUrl": "https://avatars.githubusercontent.com/u/1" },
            "repository": { "nameWithOwner": "acme/web" },
            "labels": { "nodes": [ { "name": "feature", "color": "00ff00" } ] },
            "commits": { "nodes": [ { "commit": { "statusCheckRollup": { "state": "SUCCESS" } } } ] } }
        ] },
        "authored": { "issueCount": 2, "nodes": [
          { "__typename": "PullRequest", "id": "PR_2", "number": 3, "title": "Fix crash", "url": "https://github.com/acme/api/pull/3",
            "isDraft": true, "createdAt": "2026-11-01T00:00:00Z", "updatedAt": "2026-12-11T00:00:00Z",
            "reviewDecision": null, "mergeable": "CONFLICTING", "additions": 1, "deletions": 1,
            "headRefName": "fix", "baseRefName": "main", "isCrossRepository": true, "author": null,
            "repository": { "nameWithOwner": "acme/api" }, "labels": { "nodes": [] },
            "commits": { "nodes": [ { "commit": { "statusCheckRollup": null } } ] } },
          { "__typename": "Issue" }
        ] },
        "assigned": { "issueCount": 0, "nodes": [] },
        "mentioned": { "issueCount": 1, "nodes": [
          { "__typename": "PullRequest", "id": "PR_1", "number": 7, "title": "Add login", "url": "https://github.com/acme/web/pull/7",
            "isDraft": false, "createdAt": "2026-12-01T00:00:00Z", "updatedAt": "2026-12-10T00:00:00Z",
            "reviewDecision": "REVIEW_REQUIRED", "mergeable": "SOMETHING_NEW", "additions": 10, "deletions": 2,
            "headRefName": "login", "baseRefName": "main", "isCrossRepository": false,
            "author": { "login": "ana", "avatarUrl": null },
            "repository": { "nameWithOwner": "acme/web" },
            "labels": { "nodes": [] }, "commits": { "nodes": [] } }
        ] }
      }
    }"#;

    fn tag(name: &str) -> ProjectTag {
        ProjectTag { key: name.into(), name: name.into(), repository: None, read_only: false, owner: "acme".into() }
    }

    #[test]
    fn the_inbox_query_runs_each_search_on_open_pull_requests() {
        let query = inbox_query();
        for qualifier in ["review-requested:@me", "author:@me", "assignee:@me", "mentions:@me"] {
            assert!(
                query.contains(&format!("is:open is:pr archived:false sort:updated-desc {qualifier}")),
                "{qualifier} missing from {query}"
            );
        }
        assert_eq!(query.matches("search(").count(), 4);
        assert!(query.contains("viewer { login }"), "viewer missing from {query}");
        assert_eq!(query.matches("isCrossRepository").count(), 4);
        assert_eq!(query.matches('{').count(), query.matches('}').count());
    }

    #[test]
    fn the_detail_query_has_balanced_braces() {
        assert_eq!(DETAIL_QUERY.matches('{').count(), DETAIL_QUERY.matches('}').count());
        assert!(DETAIL_QUERY.contains("isCrossRepository"));
    }

    #[test]
    fn inbox_lists_each_pull_once_with_every_reason() {
        let response: Response<InboxData> = serde_json::from_str(INBOX_FIXTURE).expect("parse");
        let data = take_data(response).expect("data");
        assert_eq!(data.viewer.login, "ana");
        let (pulls, truncated) = map_inbox(data, |repo| if repo == "acme/web" { vec![tag("web")] } else { vec![] });

        // `authored` reported 2 results but sent one pull request.
        assert!(truncated);
        assert_eq!(pulls.len(), 2);
        // Newest update first.
        assert_eq!(pulls[0].repo, "acme/api");
        assert_eq!(pulls[0].reasons, vec![InboxReason::Authored]);
        assert_eq!(pulls[0].checks, None);
        assert_eq!(pulls[0].mergeable, Mergeable::Conflicting);
        assert!(pulls[0].is_draft);
        assert!(pulls[0].projects.is_empty());
        assert!(pulls[0].is_cross_repository);

        let web = &pulls[1];
        assert_eq!(web.number, 7);
        assert_eq!(web.reasons, vec![InboxReason::ReviewRequested, InboxReason::Mentioned]);
        assert_eq!(web.checks, Some(ChecksState::Success));
        assert_eq!(web.review_decision, Some(ReviewDecision::ReviewRequired));
        assert_eq!(web.labels, vec![Label { name: "feature".into(), color: "00ff00".into() }]);
        assert_eq!(web.projects, vec![tag("web")]);
        assert!(!web.is_cross_repository);
        assert_eq!(web.author.as_ref().map(|a| a.login.as_str()), Some("ana"));
    }

    fn slugs(names: &[&str]) -> Vec<RepoSlug> {
        names.iter().map(|name| RepoSlug::parse_full(name).unwrap()).collect()
    }

    #[test]
    fn a_project_query_reads_open_pull_requests_with_names_as_variables() {
        let requests = project_pulls_requests(&slugs(&["acme/web", "beta/api"]));
        assert_eq!(requests.len(), 1);
        let ProjectPullsRequest { query, variables, slugs } = &requests[0];
        assert!(query.starts_with(
            "query ProjectPulls($owner0: String!, $name0: String!, $owner1: String!, $name1: String!) { viewer { login }"
        ));
        assert!(query.contains("repo1: repository(owner: $owner1, name: $name1)"));
        assert_eq!(
            query
                .matches("pullRequests(states: OPEN, first: 50, orderBy: {field: UPDATED_AT, direction: DESC}) { totalCount nodes {")
                .count(),
            2
        );
        assert!(!query.contains("search("));
        assert_eq!(query.matches('{').count(), query.matches('}').count());
        for name in ["acme", "web", "beta", "api"] {
            assert!(!query.contains(name), "{name} is in the query text");
        }
        assert_eq!(
            serde_json::to_value(variables).unwrap(),
            serde_json::json!({ "owner0": "acme", "name0": "web", "owner1": "beta", "name1": "api" })
        );
        assert_eq!(slugs.len(), 2);
    }

    #[test]
    fn a_project_with_many_repositories_is_read_in_several_requests() {
        let names: Vec<String> = (0..12).map(|n| format!("acme/r{n}")).collect();
        let all = slugs(&names.iter().map(String::as_str).collect::<Vec<_>>());
        let requests = project_pulls_requests(&all);
        assert_eq!(requests.iter().map(|r| r.slugs.len()).collect::<Vec<_>>(), vec![5, 5, 2]);
        assert_eq!(requests.iter().flat_map(|r| r.slugs.clone()).collect::<Vec<_>>(), all);
        assert_eq!(requests[2].variables["name1"], "r11");
    }

    #[test]
    fn a_project_without_repositories_asks_for_the_login_only() {
        let requests = project_pulls_requests(&[]);
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].query, "query ProjectPulls { viewer { login } }");
        let data = project_data(serde_json::json!({ "viewer": { "login": "ana" } }));
        let list = map_project_pulls(vec![(Vec::new(), data)], |_| Vec::new()).unwrap();
        assert_eq!(list.login, "ana");
        assert!(list.pulls.is_empty() && list.unreadable.is_empty() && !list.truncated);
        assert_eq!(list.repository_count, 0);
    }

    /// The data of a response, read as the client reads it.
    fn project_data(data: serde_json::Value) -> ProjectPullsData {
        let response = serde_json::from_value(serde_json::json!({
            "data": data, "errors": [{ "type": "NOT_FOUND", "message": "Could not resolve to a Repository" }]
        }))
        .expect("parse");
        take_data(response).expect("data")
    }

    fn pull_node(id: &str, number: u64, repo: &str, updated: &str) -> serde_json::Value {
        serde_json::json!({
            "id": id, "number": number, "title": "Change", "url": format!("https://github.com/{repo}/pull/{number}"),
            "isDraft": true, "createdAt": "2026-12-01T00:00:00Z", "updatedAt": updated,
            "reviewDecision": null, "mergeable": "MERGEABLE", "additions": 1, "deletions": 0,
            "headRefName": "fix", "baseRefName": "main", "isCrossRepository": true,
            "author": { "login": "outsider", "avatarUrl": null }, "repository": { "nameWithOwner": repo },
            "labels": { "nodes": [] },
            "commits": { "nodes": [ { "commit": { "statusCheckRollup": { "state": "SUCCESS" } } } ] }
        })
    }

    fn repo_node(total: u64, nodes: Vec<serde_json::Value>) -> serde_json::Value {
        serde_json::json!({ "pullRequests": { "totalCount": total, "nodes": nodes } })
    }

    #[test]
    fn project_pulls_are_listed_newest_first_with_no_reasons() {
        let (old, new) = ("2026-12-10T00:00:00Z", "2026-12-20T00:00:00Z");
        let first = project_data(serde_json::json!({
            "viewer": { "login": "ana" },
            "repo0": repo_node(2, vec![pull_node("PR_2", 2, "acme/web", old), pull_node("PR_1", 1, "acme/web", old)]),
        }));
        let second = project_data(serde_json::json!({
            "viewer": { "login": "ana" }, "repo0": repo_node(1, vec![pull_node("PR_3", 3, "acme/api", new)]),
        }));
        let answers = vec![(slugs(&["acme/web"]), first), (slugs(&["acme/api"]), second)];
        let list = map_project_pulls(answers, |repo| vec![tag(repo)]).unwrap();
        assert_eq!(list.login, "ana");
        assert_eq!(list.pulls.iter().map(|p| p.number).collect::<Vec<_>>(), vec![3, 1, 2]);
        assert!(!list.truncated);
        assert!(list.unreadable.is_empty());
        let pull = &list.pulls[0];
        assert!(pull.reasons.is_empty());
        assert!(pull.is_draft);
        assert_eq!(pull.checks, Some(ChecksState::Success));
        assert_eq!(pull.projects, vec![tag("acme/api")]);
        assert_eq!(pull.author.as_ref().map(|a| a.login.as_str()), Some("outsider"));
    }

    #[test]
    fn a_repository_github_cannot_read_is_reported_not_shown_as_empty() {
        let data = project_data(serde_json::json!({
            "viewer": { "login": "ana" }, "repo0": null, "repo1": repo_node(0, vec![]), "repo2": { "pullRequests": null },
        }));
        // `repo3` is missing from the answer altogether.
        let asked = slugs(&["acme/gone", "acme/web", "acme/half", "acme/lost"]);
        let list = map_project_pulls(vec![(asked, data)], |_| Vec::new()).unwrap();
        assert_eq!(list.unreadable, vec!["acme/gone", "acme/half", "acme/lost"]);
        assert_eq!(list.repository_count, 4);
        assert!(list.pulls.is_empty());
    }

    #[test]
    fn more_open_pull_requests_than_a_page_holds_is_truncated() {
        let updated = "2026-12-10T00:00:00Z";
        let data = project_data(serde_json::json!({
            "viewer": { "login": "ana" }, "repo0": repo_node(51, vec![pull_node("PR_1", 1, "acme/web", updated)]),
        }));
        assert!(map_project_pulls(vec![(slugs(&["acme/web"]), data)], |_| Vec::new()).unwrap().truncated);
    }

    #[test]
    fn a_renamed_repository_keeps_its_project_and_lists_each_pull_once() {
        let updated = "2026-12-10T00:00:00Z";
        // The project holds a clone under the old name, another one under the new.
        let node = || repo_node(1, vec![pull_node("PR_1", 1, "acme/new", updated)]);
        let data = project_data(serde_json::json!({ "viewer": { "login": "ana" }, "repo0": node(), "repo1": node() }));
        let tags = |repo: &str| match repo {
            "acme/old" => vec![tag("web")],
            "acme/new" => vec![tag("other")],
            _ => vec![],
        };
        let list = map_project_pulls(vec![(slugs(&["acme/old", "acme/new"]), data)], tags).unwrap();
        assert_eq!(list.pulls.len(), 1);
        assert_eq!(list.pulls[0].repo, "acme/new");
        assert_eq!(list.pulls[0].projects, vec![tag("web"), tag("other")]);
    }

    #[test]
    fn an_error_without_data_is_reported() {
        let response: Response<InboxData> =
            serde_json::from_str(r#"{ "errors": [ { "type": "RATE_LIMITED", "message": "slow down" } ] }"#)
                .expect("parse");
        assert_eq!(take_data(response).err(), Some(ResponseFailure::RateLimited));

        let response: Response<InboxData> =
            serde_json::from_str(r#"{ "data": null, "errors": [ { "message": "Bad query" } ] }"#).expect("parse");
        assert_eq!(take_data(response).err(), Some(ResponseFailure::Failed("Bad query".into())));
    }

    const DETAIL_FIXTURE: &str = r#"{ "data": { "repository": {
      "nameWithOwner": "acme/web", "viewerPermission": "WRITE", "mergeCommitAllowed": false, "squashMergeAllowed": true, "rebaseMergeAllowed": true,
      "pullRequest": {
        "number": 7, "title": "Add login", "url": "https://github.com/acme/web/pull/7", "body": "Adds **login**.",
        "state": "OPEN", "isDraft": false, "createdAt": "2026-12-01T00:00:00Z", "updatedAt": "2026-12-10T00:00:00Z",
        "reviewDecision": "APPROVED", "mergeable": "MERGEABLE", "additions": 10, "deletions": 2, "changedFiles": 3,
        "headRefName": "login", "baseRefName": "main", "headRefOid": "0123456789abcdef0123456789abcdef01234567",
        "isCrossRepository": false, "viewerCanUpdate": true, "viewerDidAuthor": false,
        "author": { "login": "ana", "avatarUrl": null }, "labels": { "nodes": [] },
        "latestReviews": { "nodes": [ { "author": { "login": "bo", "avatarUrl": null }, "state": "APPROVED",
          "body": "", "submittedAt": "2026-12-09T00:00:00Z" } ] },
        "commits": { "nodes": [ { "commit": { "statusCheckRollup": { "state": "FAILURE", "contexts": {
          "totalCount": 5, "nodes": [
            { "__typename": "CheckRun", "name": "build", "status": "COMPLETED", "conclusion": "SUCCESS", "detailsUrl": "https://ci/1" },
            { "__typename": "CheckRun", "name": "lint", "status": "COMPLETED", "conclusion": "TIMED_OUT", "detailsUrl": null },
            { "__typename": "CheckRun", "name": "e2e", "status": "IN_PROGRESS", "conclusion": null, "detailsUrl": null },
            { "__typename": "StatusContext", "context": "deploy", "state": "ERROR", "targetUrl": null, "description": "Broke" }
          ] } } } } ] }
      } } } }"#;

    #[test]
    fn detail_maps_checks_reviews_and_merge_methods() {
        let response: Response<DetailData> = serde_json::from_str(DETAIL_FIXTURE).expect("parse");
        let detail = map_detail(take_data(response).unwrap(), vec![tag("web")]).expect("detail");
        assert_eq!(detail.merge_methods, vec![MergeMethod::Squash, MergeMethod::Rebase]);
        assert_eq!(detail.state, PullState::Open);
        assert_eq!(detail.checks_state, Some(ChecksState::Failure));
        let outcomes: Vec<(String, CheckOutcome)> =
            detail.checks.iter().map(|c| (c.name.clone(), c.outcome)).collect();
        assert_eq!(
            outcomes,
            vec![
                ("build".into(), CheckOutcome::Success),
                ("lint".into(), CheckOutcome::Failure),
                ("e2e".into(), CheckOutcome::Pending),
                ("deploy".into(), CheckOutcome::Failure),
            ]
        );
        assert!(detail.checks_truncated);
        assert_eq!(detail.reviews.len(), 1);
        assert_eq!(detail.reviews[0].state, "APPROVED");
        assert_eq!(detail.head_ref_oid, "0123456789abcdef0123456789abcdef01234567");
        assert!(!detail.is_cross_repository);
        assert!(detail.viewer_can_update);
        assert!(detail.viewer_can_merge);
    }

    #[test]
    fn only_write_access_or_more_can_merge() {
        for (permission, expected) in
            [(Some("ADMIN"), true), (Some("MAINTAIN"), true), (Some("WRITE"), true), (Some("TRIAGE"), false), (Some("READ"), false), (None, false)]
        {
            assert_eq!(can_merge(permission), expected, "{permission:?}");
        }
    }

    #[test]
    fn a_pull_request_that_does_not_parse_is_an_error() {
        let broken = r#"{ "issueCount": 1, "nodes": [ { "__typename": "PullRequest", "id": "PR_1" } ] }"#;
        assert!(serde_json::from_str::<SearchResult>(broken).is_err());
        let other = r#"{ "issueCount": 1, "nodes": [ { "__typename": "Issue" }, null ] }"#;
        assert!(serde_json::from_str::<SearchResult>(other).is_ok());
    }

    #[test]
    fn detail_without_a_repository_or_pull_is_an_error() {
        let none: DetailData = serde_json::from_str(r#"{ "repository": null }"#).unwrap();
        assert!(map_detail(none, vec![]).is_err());
        let no_pull: DetailData = serde_json::from_str(
            r#"{ "repository": { "nameWithOwner": "a/b", "mergeCommitAllowed": true,
                 "squashMergeAllowed": true, "rebaseMergeAllowed": true, "pullRequest": null } }"#,
        )
        .unwrap();
        assert_eq!(map_detail(no_pull, vec![]).err().as_deref(), Some("The pull request was not found"));
    }
}
