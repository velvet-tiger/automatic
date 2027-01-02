//! The fixed queries and the one fixed change, the shapes of their answers, and the mapping to the
//! shared task types. Everything the user chose goes in as a variable.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::core::integrations::{KeyOwner, NamedId};
use crate::core::tasks::agent_text::without_hidden;
use crate::core::tasks::types::{
    ProjectStatuses, ReadAt, Task, TaskAssignee, TaskComment, TaskCycle, TaskDetail, TaskList, TaskPriority,
    TaskStanding, TaskStatus, TaskStatusKind, TeamStatus, TeamStatuses,
};

/// Open tasks read in one list. Linear allows 250 a page, and refuses a query
/// above 10,000 complexity points. One task costs about 20.
const OPEN_TASKS: u32 = 200;
/// Done and canceled tasks read in one list.
const CLOSED_TASKS: u32 = 50;
/// Labels read for each task in a list. Each one adds to the cost of every
/// task.
const LIST_LABELS: u32 = 10;
const DETAIL_LABELS: u32 = 50;
const COMMENTS: u32 = 100;
/// Projects offered at once. The user can search for the others.
const PROJECTS: u32 = 250;
/// Teams read for one project, statuses for each team, and the team's own
/// rules for git events. Together they stay under the 10,000 points.
const TEAMS: u32 = 20;
const STATUSES: u32 = 100;
const GIT_RULES: u32 = 20;

/// The types of a status that ends the work. A type this version does not
/// know is read as open, so its tasks are not hidden.
const CLOSED_TYPES: &str = r#"["completed", "canceled", "duplicate"]"#;

/// One query with its variables.
#[derive(Debug, Serialize)]
pub(super) struct Request {
    pub query: String,
    pub variables: Value,
}

/// Who a key belongs to.
pub(super) fn key_owner() -> Request {
    Request {
        query: "query KeyOwner { viewer { id displayName organization { id name } } }".to_string(),
        variables: json!({}),
    }
}

/// The projects a key can see, most recently updated first. `search` keeps
/// those with the text in their name.
pub(super) fn projects(search: Option<&str>) -> Request {
    let filter = match search {
        Some(text) => json!({ "name": { "containsIgnoreCase": text } }),
        None => json!({}),
    };
    Request {
        query: format!(
            "query Projects($filter: ProjectFilter) {{ \
             projects(first: {PROJECTS}, orderBy: updatedAt, filter: $filter) \
             {{ nodes {{ id name }} pageInfo {{ hasNextPage }} }} }}"
        ),
        variables: json!({ "filter": filter }),
    }
}

/// The fields of [`IssueNode`].
fn task_fields(labels: u32) -> String {
    format!(
        "id identifier title priority url updatedAt \
         state {{ id name color type }} \
         assignee {{ id displayName isMe }} \
         cycle {{ id name number isActive }} \
         labels(first: {labels}) {{ nodes {{ name }} }}"
    )
}

/// The tasks of one project.
///
/// Open and closed tasks have caps of their own, so old finished work cannot
/// push out open tasks. The project is asked for too: the tasks of a project
/// that is gone would only look like an empty list.
pub(super) fn tasks(project: &str) -> Request {
    let fields = task_fields(LIST_LABELS);
    let part = |alias: &str, first: u32, comparison: &str| {
        format!(
            "{alias}: issues(first: {first}, orderBy: updatedAt, filter: {{ \
             project: {{ id: {{ eq: $project }} }}, \
             state: {{ type: {{ {comparison}: {CLOSED_TYPES} }} }} }}) \
             {{ nodes {{ {fields} }} pageInfo {{ hasNextPage }} }}"
        )
    };
    Request {
        query: format!(
            "query ProjectTasks($project: ID!) {{ \
             source: projects(first: 1, filter: {{ id: {{ eq: $project }} }}) {{ nodes {{ id }} }} \
             {} {} }}",
            part("open", OPEN_TASKS, "nin"),
            part("closed", CLOSED_TASKS, "in"),
        ),
        variables: json!({ "project": project }),
    }
}

/// One task, archived or not. It is looked up with a filter, so a task that
/// is gone gives an empty answer and not an error to interpret.
pub(super) fn task(id: &str) -> Request {
    let fields = task_fields(DETAIL_LABELS);
    Request {
        query: format!(
            "query Task($task: ID!) {{ \
             found: issues(first: 1, includeArchived: true, filter: {{ id: {{ eq: $task }} }}) \
             {{ nodes {{ {fields} description \
             comments(first: {COMMENTS}, orderBy: createdAt) {{ \
             nodes {{ id body createdAt parent {{ id }} \
             user {{ displayName }} externalUser {{ displayName }} botActor {{ name }} }} \
             pageInfo {{ hasNextPage }} }} }} }} }}"
        ),
        variables: json!({ "task": id }),
    }
}

/// The fields of [`TeamNode`].
fn team_fields() -> String {
    format!(
        "id name \
         states(first: {STATUSES}) {{ nodes {{ id name color type position }} pageInfo {{ hasNextPage }} }} \
         gitAutomationStates(first: {GIT_RULES}) {{ nodes {{ event state {{ id }} targetBranch {{ id }} }} }}"
    )
}

/// The statuses of every team of one project.
pub(super) fn project_statuses(project: &str) -> Request {
    Request {
        query: format!(
            "query ProjectStatuses($project: ID!) {{ \
             source: projects(first: 1, filter: {{ id: {{ eq: $project }} }}) {{ nodes {{ \
             teams(first: {TEAMS}) {{ nodes {{ {} }} pageInfo {{ hasNextPage }} }} }} }} }}",
            team_fields()
        ),
        variables: json!({ "project": project }),
    }
}

/// Where one task stands now, archived or not, with its team's statuses. No
/// text of the task is asked for.
pub(super) fn task_standing(id: &str) -> Request {
    Request {
        query: format!(
            "query TaskStanding($task: ID!) {{ \
             found: issues(first: 1, includeArchived: true, filter: {{ id: {{ eq: $task }} }}) \
             {{ nodes {{ id archivedAt state {{ id name color type }} team {{ {} }} }} }} }}",
            team_fields()
        ),
        variables: json!({ "task": id }),
    }
}

/// Give a task another status. The only request that changes anything.
pub(super) fn set_status(task: &str, status: &str) -> Request {
    Request {
        query: "mutation SetTaskStatus($task: String!, $status: String!) { \
                issueUpdate(id: $task, input: { stateId: $status }) { \
                success issue { state { id } } } }"
            .to_string(),
        variables: json!({ "task": task, "status": status }),
    }
}

// ── Answers ──────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct Nodes<T> {
    nodes: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page<T> {
    nodes: Vec<T>,
    page_info: PageInfo,
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
pub(super) struct KeyOwnerData {
    viewer: Viewer,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Viewer {
    id: String,
    display_name: String,
    organization: NamedId,
}

impl KeyOwnerData {
    pub(super) fn into_owner(self) -> KeyOwner {
        let Viewer { id, display_name, organization } = self.viewer;
        KeyOwner { workspace: organization, user: NamedId { id, name: display_name } }
    }
}

#[derive(Deserialize)]
pub(super) struct ProjectsData {
    projects: Page<NamedId>,
}

impl ProjectsData {
    /// The projects, and whether there are more.
    pub(super) fn into_parts(self) -> (Vec<NamedId>, bool) {
        (self.projects.nodes, self.projects.page_info.has_next_page)
    }
}

#[derive(Deserialize)]
struct StateNode {
    id: String,
    name: String,
    color: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UserNode {
    id: String,
    display_name: String,
    is_me: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CycleNode {
    id: String,
    name: Option<String>,
    /// Linear's schema gives every number as a float.
    number: f64,
    is_active: bool,
}

#[derive(Deserialize)]
struct LabelNode {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IssueNode {
    id: String,
    identifier: String,
    title: String,
    priority: f64,
    url: String,
    updated_at: DateTime<Utc>,
    state: StateNode,
    assignee: Option<UserNode>,
    cycle: Option<CycleNode>,
    labels: Nodes<LabelNode>,
}

#[derive(Deserialize)]
pub(super) struct TasksData {
    source: Nodes<Id>,
    open: Page<IssueNode>,
    closed: Page<IssueNode>,
}

impl TasksData {
    /// The list, or `None` when the project is not there.
    pub(super) fn into_list(self, fetched_at: DateTime<Utc>) -> Option<TaskList> {
        self.source.nodes.first()?;
        Some(TaskList {
            more_open: self.open.page_info.has_next_page,
            more_closed: self.closed.page_info.has_next_page,
            tasks: self.open.nodes.into_iter().chain(self.closed.nodes).map(Task::from).collect(),
            fetched_at,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DisplayName {
    display_name: String,
}

#[derive(Deserialize)]
struct BotNode {
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommentNode {
    id: String,
    body: String,
    created_at: DateTime<Utc>,
    parent: Option<Id>,
    user: Option<DisplayName>,
    external_user: Option<DisplayName>,
    bot_actor: Option<BotNode>,
}

#[derive(Deserialize)]
struct DetailNode {
    #[serde(flatten)]
    issue: IssueNode,
    description: Option<String>,
    comments: Page<CommentNode>,
}

#[derive(Deserialize)]
pub(super) struct TaskData {
    found: Nodes<DetailNode>,
}

impl TaskData {
    /// The task, or `None` when it is not there.
    pub(super) fn into_detail(self, fetched_at: DateTime<Utc>) -> Option<TaskDetail> {
        let DetailNode { issue, description, comments } = self.found.nodes.into_iter().next()?;
        Some(TaskDetail {
            task: issue.into(),
            description: description.unwrap_or_default(),
            more_comments: comments.page_info.has_next_page,
            // Linear sends the newest first.
            comments: comments.nodes.into_iter().rev().map(TaskComment::from).collect(),
            fetched_at,
        })
    }
}

#[derive(Deserialize)]
struct StatusNode {
    #[serde(flatten)]
    state: StateNode,
    position: f64,
}

/// A team's own rule for a git event. One with a `target_branch` is for that
/// branch alone.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GitRuleNode {
    event: String,
    state: Option<Id>,
    target_branch: Option<Id>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TeamNode {
    id: String,
    name: String,
    states: Page<StatusNode>,
    git_automation_states: Nodes<GitRuleNode>,
}

impl TeamNode {
    /// `None` when the team has more statuses than one page: a list with one
    /// missing could make the wrong one the first or the last.
    fn into_statuses(self) -> Option<TeamStatuses> {
        if self.states.page_info.has_next_page {
            return None;
        }
        let review = self.git_automation_states.nodes.into_iter().find_map(|rule| {
            (rule.event == "review" && rule.target_branch.is_none()).then_some(rule.state?.id)
        });
        Some(TeamStatuses { id: self.id, name: self.name, statuses: in_order(self.states.nodes), review })
    }
}

#[derive(Deserialize)]
struct SourceTeams {
    teams: Page<TeamNode>,
}

#[derive(Deserialize)]
pub(super) struct ProjectStatusesData {
    source: Nodes<SourceTeams>,
}

impl ProjectStatusesData {
    /// The project's teams. `Ok(None)` when the project is not there, and
    /// `Err` when a team has more statuses than can be read.
    pub(super) fn into_statuses(self) -> Result<Option<ProjectStatuses>, ()> {
        let Some(source) = self.source.nodes.into_iter().next() else { return Ok(None) };
        let more = source.teams.page_info.has_next_page;
        let teams: Option<Vec<_>> = source.teams.nodes.into_iter().map(TeamNode::into_statuses).collect();
        teams.map(|teams| Some(ProjectStatuses { teams, more })).ok_or(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StandingNode {
    id: String,
    archived_at: Option<DateTime<Utc>>,
    state: StateNode,
    team: TeamNode,
}

#[derive(Deserialize)]
pub(super) struct StandingData {
    found: Nodes<StandingNode>,
}

impl StandingData {
    /// The task, read at `read_at`. As [`ProjectStatusesData::into_statuses`]
    /// for a task that is not there and a team with too many statuses.
    pub(super) fn into_standing(self, read_at: ReadAt) -> Result<Option<TaskStanding>, ()> {
        let Some(node) = self.found.nodes.into_iter().next() else { return Ok(None) };
        Ok(Some(TaskStanding {
            task_id: node.id,
            archived: node.archived_at.is_some(),
            status: node.state.into(),
            team: node.team.into_statuses().ok_or(())?,
            read_at,
        }))
    }
}

#[derive(Deserialize)]
struct ChangedIssue {
    state: Id,
}

#[derive(Deserialize)]
struct IssueChange {
    success: bool,
    issue: Option<ChangedIssue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SetStatusData {
    issue_update: IssueChange,
}

impl SetStatusData {
    /// Whether Linear says the task now has the status `status`.
    pub(super) fn confirms(&self, status: &str) -> bool {
        self.issue_update.success
            && self.issue_update.issue.as_ref().is_some_and(|issue| issue.state.id == status)
    }
}

// ── Mapping ──────────────────────────────────────────────────────────────────

/// The kind of a Linear status type, and whether this version knows the type.
///
/// An unknown one counts as backlog, so the task stays in view and nothing
/// treats its work as started or finished.
fn status_kind(kind: &str) -> (TaskStatusKind, bool) {
    let known = match kind {
        "triage" | "backlog" => TaskStatusKind::Backlog,
        "unstarted" => TaskStatusKind::ToDo,
        "started" => TaskStatusKind::Started,
        "completed" => TaskStatusKind::Done,
        "canceled" | "duplicate" => TaskStatusKind::Canceled,
        _ => return (TaskStatusKind::Backlog, false),
    };
    (known, true)
}

/// Where a status type comes in the flow of work. Linear gives a position
/// only among the statuses of one type.
fn type_rank(kind: &str) -> u32 {
    match kind {
        "triage" => 0,
        "backlog" => 1,
        "unstarted" => 2,
        "started" => 3,
        "completed" => 4,
        "canceled" => 5,
        // `duplicate`, and a type this version does not know. Nothing moves
        // a task to or from either because of an event.
        _ => 6,
    }
}

/// `statuses` in the order of the work, numbered.
fn in_order(mut statuses: Vec<StatusNode>) -> Vec<TeamStatus> {
    let place = |node: &StatusNode| (type_rank(&node.state.kind), node.position);
    statuses.sort_by(|a, b| {
        let ((rank_a, position_a), (rank_b, position_b)) = (place(a), place(b));
        rank_a.cmp(&rank_b).then(position_a.total_cmp(&position_b))
    });
    let mut ordered: Vec<TeamStatus> = Vec::with_capacity(statuses.len());
    let mut last = None;
    for node in statuses {
        let here = place(&node);
        let order = match (ordered.last(), last) {
            (Some(before), Some(last)) => before.order + u32::from(here != last),
            _ => 0,
        };
        last = Some(here);
        // A task becomes a duplicate by naming the other one.
        let reserved = node.state.kind == "duplicate";
        let status = TaskStatus::from(node.state);
        ordered.push(TeamStatus { selectable: status.recognized && !reserved, status, order });
    }
    ordered
}

/// Linear numbers priorities from 1, urgent, to 4, low. 0 is none, and so is
/// a number it does not document.
fn priority(number: f64) -> TaskPriority {
    match number as i64 {
        1 => TaskPriority::Urgent,
        2 => TaskPriority::High,
        3 => TaskPriority::Medium,
        4 => TaskPriority::Low,
        _ => TaskPriority::None,
    }
}

impl From<StateNode> for TaskStatus {
    fn from(state: StateNode) -> Self {
        let (kind, recognized) = status_kind(&state.kind);
        Self { id: state.id, name: without_hidden(&state.name), color: state.color, kind, recognized }
    }
}

impl From<IssueNode> for Task {
    fn from(issue: IssueNode) -> Self {
        Self {
            id: issue.id,
            key: issue.identifier,
            title: issue.title,
            status: issue.state.into(),
            priority: priority(issue.priority),
            assignee: issue.assignee.map(|user| TaskAssignee {
                id: user.id,
                name: user.display_name,
                is_me: user.is_me,
            }),
            cycle: issue.cycle.map(|cycle| TaskCycle {
                id: cycle.id,
                name: cycle.name,
                number: cycle.number as u32,
                is_current: cycle.is_active,
            }),
            labels: issue.labels.nodes.into_iter().map(|label| label.name).collect(),
            url: issue.url,
            updated_at: issue.updated_at,
        }
    }
}

impl From<CommentNode> for TaskComment {
    fn from(comment: CommentNode) -> Self {
        Self {
            id: comment.id,
            author: comment
                .user
                .or(comment.external_user)
                .map(|user| user.display_name)
                .or_else(|| comment.bot_actor.and_then(|bot| bot.name)),
            body: comment.body,
            created_at: comment.created_at,
            parent_id: comment.parent.map(|parent| parent.id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_status_type_linear_documents_has_a_kind() {
        use TaskStatusKind::*;
        let documented = [
            ("triage", Backlog),
            ("backlog", Backlog),
            ("unstarted", ToDo),
            ("started", Started),
            ("completed", Done),
            ("canceled", Canceled),
            ("duplicate", Canceled),
        ];
        for (name, kind) in documented {
            assert_eq!(status_kind(name), (kind, true), "{name}");
        }
    }

    #[test]
    fn an_unknown_status_type_stays_in_view_and_is_marked() {
        assert_eq!(status_kind("paused"), (TaskStatusKind::Backlog, false));
        assert_eq!(status_kind(""), (TaskStatusKind::Backlog, false));
    }

    #[test]
    fn the_closed_types_are_the_ones_that_end_the_work() {
        let closed: Vec<String> = serde_json::from_str(CLOSED_TYPES).expect("types");
        for name in ["triage", "backlog", "unstarted", "started", "completed", "canceled", "duplicate"] {
            let ends =
                matches!(status_kind(name).0, TaskStatusKind::Done | TaskStatusKind::Canceled);
            assert_eq!(closed.iter().any(|closed| closed == name), ends, "{name}");
        }
    }

    #[test]
    fn what_the_user_chose_is_never_part_of_the_query_text() {
        let marker = "x\") { id } #";
        for request in [
            projects(Some(marker)),
            tasks(marker),
            task(marker),
            project_statuses(marker),
            task_standing(marker),
            set_status(marker, marker),
        ] {
            assert!(!request.query.contains(marker), "{}", request.query);
            assert!(request.variables.to_string().contains("{ id } #"));
        }
    }

    #[test]
    fn only_one_request_changes_anything_and_it_changes_only_the_status() {
        let reads =
            [key_owner(), projects(None), tasks("p"), task("t"), project_statuses("p"), task_standing("t")];
        for request in &reads {
            assert!(request.query.starts_with("query "), "{}", request.query);
            assert!(!request.query.contains("mutation"), "{}", request.query);
        }
        let write = set_status("t", "s");
        assert!(write.query.starts_with("mutation "));
        assert!(write.query.contains("input: { stateId: $status }"));
        assert_eq!(write.variables, json!({ "task": "t", "status": "s" }));
        for request in reads.iter().chain([&write]) {
            assert_eq!(request.query.matches('{').count(), request.query.matches('}').count());
        }
    }

    fn status(id: &str, kind: &str, position: f64) -> StatusNode {
        let state = StateNode { id: id.into(), name: id.into(), color: "#fff".into(), kind: kind.into() };
        StatusNode { state, position }
    }

    #[test]
    fn statuses_go_by_type_first_and_then_by_position() {
        let found = in_order(vec![
            status("done", "completed", 0.0),
            status("review", "started", 1002.5),
            status("odd", "paused", -1.0),
            status("progress", "started", 2.0),
            status("todo", "unstarted", 1.0),
            status("same", "started", 2.0),
            status("triage", "triage", 9.0),
            status("dup", "duplicate", 0.0),
            status("backlog", "backlog", 5.0),
            status("canceled", "canceled", 1.0),
        ]);
        let order: Vec<(&str, u32, bool)> =
            found.iter().map(|s| (s.status.id.as_str(), s.order, s.selectable)).collect();
        assert_eq!(
            order,
            [
                ("triage", 0, true),
                ("backlog", 1, true),
                ("todo", 2, true),
                ("progress", 3, true),
                ("same", 3, true),
                ("review", 4, true),
                ("done", 5, true),
                ("canceled", 6, true),
                ("odd", 7, false),
                ("dup", 8, false),
            ]
        );
    }

    #[test]
    fn the_review_status_is_the_teams_rule_for_every_branch() {
        let team = |rules: Value, more: bool| {
            let team: TeamNode = serde_json::from_value(json!({
                "id": "t", "name": "T",
                "states": { "nodes": [], "pageInfo": { "hasNextPage": more } },
                "gitAutomationStates": { "nodes": rules },
            }))
            .expect("team");
            team.into_statuses()
        };
        let rule = |event: &str, state: Value, branch: Value| json!({ "event": event, "state": state, "targetBranch": branch });
        let rules = json!([
            rule("start", json!({ "id": "a" }), Value::Null),
            rule("review", json!({ "id": "b" }), json!({ "id": "release" })),
            rule("review", json!({ "id": "c" }), Value::Null),
        ]);
        assert_eq!(team(rules, false).expect("read").review.as_deref(), Some("c"));
        let off = json!([rule("review", Value::Null, Value::Null)]);
        assert_eq!(team(off, false).expect("read").review, None);
        assert_eq!(team(json!([]), false).expect("read").review, None);
        assert!(team(json!([]), true).is_none(), "a list with statuses missing is not used");
    }
}
