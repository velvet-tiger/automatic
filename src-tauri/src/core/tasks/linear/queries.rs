//! The fixed queries, the shapes of their answers, and the mapping to the
//! shared task types. Everything the user chose goes in as a variable.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::core::integrations::{KeyOwner, NamedId};
use crate::core::tasks::types::{
    Task, TaskAssignee, TaskComment, TaskCycle, TaskDetail, TaskList, TaskPriority, TaskStatus,
    TaskStatusKind,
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

impl From<IssueNode> for Task {
    fn from(issue: IssueNode) -> Self {
        let (kind, recognized) = status_kind(&issue.state.kind);
        Self {
            id: issue.id,
            key: issue.identifier,
            title: issue.title,
            status: TaskStatus {
                id: issue.state.id,
                name: issue.state.name,
                color: issue.state.color,
                kind,
                recognized,
            },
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
        for request in [projects(Some(marker)), tasks(marker), task(marker)] {
            assert!(!request.query.contains(marker), "{}", request.query);
            assert!(request.variables.to_string().contains("{ id } #"));
        }
    }

    #[test]
    fn no_query_changes_anything() {
        for request in [key_owner(), projects(None), tasks("p"), task("t")] {
            assert!(request.query.starts_with("query "), "{}", request.query);
            assert_eq!(request.query.matches('{').count(), request.query.matches('}').count());
        }
    }
}
