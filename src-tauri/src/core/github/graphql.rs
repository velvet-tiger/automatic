//! The GraphQL queries the inbox and the detail pane run, the response
//! shapes they read, and the pure mapping from those to [`super::types`].

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::types::{
    Actor, CheckItem, CheckOutcome, ChecksState, InboxReason, Label, MergeMethod, Mergeable, ProjectTag,
    PullDetail, PullState, PullSummary, ReviewDecision, ReviewItem,
};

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

/// The fields the inbox list shows, for each pull request a search finds.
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
    PullRequest(Box<SearchPull>),
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SearchPull {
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
        let found: Vec<Box<SearchPull>> = result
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
                    by_id.insert(id, summary_of(pull, reason, &tags));
                }
            }
        }
    }
    let mut pulls: Vec<PullSummary> = by_id.into_values().collect();
    pulls.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.repo.cmp(&b.repo))
            .then_with(|| a.number.cmp(&b.number))
    });
    (pulls, truncated)
}

fn summary_of(pull: SearchPull, reason: InboxReason, tags: &impl Fn(&str) -> Vec<ProjectTag>) -> PullSummary {
    let repo = pull.repository.name_with_owner;
    PullSummary {
        number: pull.number,
        title: pull.title,
        url: pull.url,
        projects: tags(&repo),
        repo,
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
        reasons: vec![reason],
    }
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
        "headRefName": "login", "baseRefName": "main", "isCrossRepository": false, "headRefOid": "0123456789abcdef0123456789abcdef01234567",
        "viewerCanUpdate": true, "viewerDidAuthor": false,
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
