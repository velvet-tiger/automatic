use super::*;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration as StdDuration;

use chrono::Duration;
use serde_json::{json, Value};

use crate::agent_sessions::events::PromptOrigin;
use crate::agent_sessions::task_move_log::PressedCommit;
use crate::agent_sessions::transcript::{SavedEvent, SessionRepository};
use crate::agent_sessions::AgentKind;
use crate::core::github::{Mergeable, ProjectTag};
use crate::core::integrations::forget_known_key;
use crate::core::tasks::linear::test_server::{Answer, TestServer};
use crate::core::tasks::linear::add_api_key;
use crate::core::tasks::{save_status_updates, save_task_tracker, LinearProject};
use crate::core::{secret_store, set_app_plugin_enabled, temp_test_home, Project, TempTestHome};

/// Never a real key. Any output that holds it leaks one.
const KEY: &str = "lin_api_MARKERmoves01";
/// Text of the task that must not leave the tracker.
const SECRET_TITLE: &str = "MARKER title";
const ONE: &str = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";
const TWO: &str = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c12";
const BRANCH: &str = "session/one";

// ── A stand-in for Linear that keeps the task ────────────────────────────

/// How the next write goes wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// It is made, and the answer is lost.
    LostAnswer,
    /// It is not made, and the answer is lost.
    LostRequest,
    Status(u16),
    /// HTTP 200 with errors. The change was not made.
    Errors,
}

struct Task {
    status: String,
    archived: bool,
    review: Option<&'static str>,
    fault: Option<Fault>,
    /// Reads that fail before one works.
    failing_reads: usize,
    /// Called with each read, after its answer is made.
    after_read: Option<Box<dyn FnMut() + Send>>,
}

fn answer(task: &mut Task, request: &str) -> Option<Answer> {
    let states = [
        ("backlog", "backlog"), ("todo", "unstarted"), ("doing", "started"), ("review", "started"),
        ("done", "completed"), ("released", "completed"), ("canceled", "canceled"),
    ];
    let node = |id: &str| {
        let at = states.iter().position(|(known, _)| *known == id).expect("a status");
        json!({ "id": id, "name": format!("Our {id}"), "color": "#fff", "type": states[at].1, "position": at })
    };
    if request.contains("KeyOwner") {
        let viewer = json!({ "id": "sam", "displayName": "Sam", "organization": { "id": "acme", "name": "Acme" } });
        return Some(Answer::json(200, json!({ "data": { "viewer": viewer } })));
    }
    if request.contains("TaskStanding") {
        if task.failing_reads > 0 {
            task.failing_reads -= 1;
            return Some(Answer::json(503, json!({})));
        }
        let all: Vec<Value> = states.iter().map(|(id, _)| node(id)).collect();
        let rules: Vec<Value> = task.review.iter().map(|id| json!({ "event": "review", "state": { "id": id }, "targetBranch": null })).collect();
        let found = json!({
            "id": "t1", "title": SECRET_TITLE, "archivedAt": task.archived.then_some("2026-12-30T01:02:03.000Z"),
            "state": node(&task.status),
            "team": {
                "id": "team", "name": "Shop",
                "states": { "nodes": all, "pageInfo": { "hasNextPage": false } },
                "gitAutomationStates": { "nodes": rules },
            },
        });
        if let Some(after) = &mut task.after_read {
            after();
        }
        return Some(Answer::json(200, json!({ "data": { "found": { "nodes": [found] } } })));
    }
    let body: Value = serde_json::from_str(request.split("\r\n\r\n").nth(1).expect("body")).expect("json");
    assert!(body["query"].as_str().unwrap().starts_with("mutation SetTaskStatus"), "{request}");
    let status = body["variables"]["status"].as_str().expect("status").to_string();
    let fault = task.fault.take();
    if matches!(fault, None | Some(Fault::LostAnswer)) {
        task.status = status.clone();
    }
    let errors = json!({ "errors": [{ "message": format!("{KEY} {SECRET_TITLE}"), "extensions": {} }] });
    match fault {
        None => Some(Answer::json(200, json!({ "data": { "issueUpdate": { "success": true, "issue": { "state": { "id": status } } } } }))),
        Some(Fault::LostAnswer | Fault::LostRequest) => None,
        Some(Fault::Status(code)) => Some(Answer::json(code, errors)),
        Some(Fault::Errors) => Some(Answer::json(200, errors)),
    }
}

// ── A project with a session in a worktree ───────────────────────────────

/// Saves steps as the app does for a session that is not running.
struct TestLog {
    /// Stops saving from this step on.
    fails_from: Mutex<Option<MoveStep>>,
}

impl MoveLog for TestLog {
    async fn record(&self, session_id: &str, entry: TaskMove) {
        if *lock(&self.fails_from) != Some(entry.step) {
            save(session_id, SessionEvent::TaskStatusUpdated(Box::new(entry)));
        }
    }
}

fn store() -> TranscriptStore {
    TranscriptStore::default_location().unwrap()
}

fn save(session_id: &str, event: SessionEvent) {
    let seq = store().last_seq(session_id).unwrap() + 1;
    store().append_event(session_id, &SavedEvent { seq, event }).unwrap();
}

struct Setup {
    _home: TempTestHome,
    _dir: tempfile::TempDir,
    root: PathBuf,
    wt: PathBuf,
    account: String,
    task: Arc<Mutex<Task>>,
    server: TestServer,
    client: LinearClient,
    log: TestLog,
    state: TaskMoves,
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(output.status.success(), "git {:?}: {}", args, String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn commit(dir: &Path, name: &str) -> String {
    std::fs::write(dir.join(name), name).unwrap();
    git(dir, &["add", name]);
    git(dir, &["commit", "-q", "-m", name]);
    git(dir, &["rev-parse", "HEAD"])
}

fn init(root: &Path) {
    std::fs::create_dir_all(root).unwrap();
    git(root, &["init", "-q", "-b", "main"]);
    std::fs::write(root.join(".gitignore"), ".automatic*\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "init"]);
}

/// The project `app`, whose task is at `status`, with a session of it in a
/// worktree that has one commit.
async fn set_up(status: &str) -> Setup {
    let home = temp_test_home();
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap().join("app");
    init(&root);
    let project = Project { name: "app".into(), directory: root.to_string_lossy().into_owned(), ..Default::default() };
    crate::core::save_project("app", &serde_json::to_string(&project).unwrap()).unwrap();
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "--allow-empty", "-m", "project"]);
    let wt = root.join(".automatic/worktrees/session-one");
    git(&root, &["worktree", "add", "-q", "-b", BRANCH, &wt.to_string_lossy()]);
    set_app_plugin_enabled("tasks", true).unwrap();
    let task = Arc::new(Mutex::new(Task {
        status: status.into(),
        archived: false,
        review: Some("review"),
        fault: None,
        failing_reads: 0,
        after_read: None,
    }));
    let kept = Arc::clone(&task);
    let server = TestServer::answering(move |request| answer(&mut lock(&kept), request));
    let client = server.client();
    let account = add_api_key(&client, KEY, None).await.unwrap().id;
    let source = LinearProject { id: "p1".into(), name: "Storefront".into() };
    save_task_tracker("app", Some(&TaskTracker::Linear { account: account.clone(), project: source })).unwrap();
    let log = TestLog { fails_from: Mutex::default() };
    let s = Setup { _home: home, _dir: dir, root, wt, account, task, server, client, log, state: TaskMoves::default() };
    store().save_record(&s.session(ONE, &s.wt, Some(BRANCH))).unwrap();
    commit(&s.wt, "work.txt");
    s
}

impl Setup {
    fn link(&self) -> TaskLink {
        TaskLink { tracker: "linear".into(), account: self.account.clone(), task_id: "t1".into(), key: "SHOP-142".into() }
    }

    fn session(&self, id: &str, folder: &Path, branch: Option<&str>) -> SessionRecord {
        let started = (Utc::now() - Duration::seconds(5)).to_rfc3339();
        let record = SessionRecord::new(id, AgentKind::Claude, "app", &folder.to_string_lossy(), &Default::default(), Default::default(), &started);
        SessionRecord { worktree_branch: branch.map(str::to_string), ..record.linked_to(Some(self.link()), &started) }
    }

    fn moves(&self) -> Moves<'_, TestLog> {
        Moves { state: &self.state, client: &self.client, log: &self.log }
    }

    /// The app after a restart: only what is on disk is left.
    fn restart(&mut self) {
        self.state = TaskMoves::default();
    }

    fn mode(&self, mode: StatusUpdateMode) {
        save_status_updates("app", &StatusUpdates { mode, ..Default::default() }).unwrap();
    }

    fn status(&self) -> String {
        lock(&self.task).status.clone()
    }

    fn set(&self, change: impl FnOnce(&mut Task)) {
        change(&mut lock(&self.task));
    }

    /// What was asked of Linear after the key check, in short.
    fn asked(&self) -> Vec<&'static str> {
        let short = |request: String| if request.contains("mutation") { "write" } else { "read" };
        self.server.requests().into_iter().filter(|request| !request.contains("KeyOwner")).map(short).collect()
    }

    fn writes(&self) -> usize {
        self.asked().iter().filter(|asked| **asked == "write").count()
    }

    fn entries(&self) -> Vec<TaskMove> {
        moves(&events_of(ONE).unwrap())
    }

    fn steps(&self) -> Vec<(MoveStep, Option<MoveReason>)> {
        self.entries().into_iter().map(|entry| (entry.step, entry.reason)).collect()
    }

    /// The user presses the bar's Merge button and the message goes out.
    async fn press(&self, tick: Option<MoveTask>) -> Option<String> {
        let press = self.moves().merge_pressed(ONE, tick).await;
        save(ONE, message(None));
        let press = press?;
        let id = press.id.clone();
        save(ONE, SessionEvent::TaskStatusUpdated(Box::new(press)));
        self.state.press_saved(ONE);
        Some(id)
    }

    /// Merge the session's branch in the project folder, as the agent does.
    fn merge(&self) {
        git(&self.root, &["merge", "-q", "--no-ff", "-m", "merge", BRANCH]);
    }

    /// Remove the worktree and its branch.
    fn clean_up(&self) {
        git(&self.root, &["worktree", "remove", "--force", &self.wt.to_string_lossy()]);
        git(&self.root, &["branch", "-q", "-D", BRANCH]);
    }

    /// A second session of the same task, with a commit of its own.
    fn other_session(&self) -> PathBuf {
        let wt = self.root.join(".automatic/worktrees/session-two");
        git(&self.root, &["worktree", "add", "-q", "-b", "session/two", &wt.to_string_lossy(), "main"]);
        // A branch newer than its session reads as one that was made again.
        let record = SessionRecord { started_at: Utc::now().to_rfc3339(), ..self.session(TWO, &wt, Some("session/two")) };
        store().save_record(&record).unwrap();
        commit(&wt, "other.txt");
        wt
    }

    /// One of Automatic's own merges, with the commit it recorded.
    async fn own_merge(&self, tick: Option<MoveTask>) {
        self.merge();
        let made = git(&self.root, &["rev-parse", "main"]);
        let event = SessionEvent::GitActed {
            action: SessionGitAction::Merge,
            branch: Some(BRANCH.into()),
            into: Some("main".into()),
            commit: Some(made.clone()),
            note: None,
        };
        save(ONE, event.clone());
        self.moves().work_merged(ONE, tick, merged_commit(&[event]).unwrap(), None).await;
    }
}

fn message(origin: Option<PromptOrigin>) -> SessionEvent {
    SessionEvent::UserPrompt { text: "Merge".into(), attachments: vec![], origin }
}

fn tick(status: &str) -> Option<MoveTask> {
    Some(MoveTask { task_id: "t1".into(), status_id: status.into(), even_if_others_open: false })
}

fn anyway(tick: Option<MoveTask>) -> Option<MoveTask> {
    tick.map(|tick| MoveTask { even_if_others_open: true, ..tick })
}

use MoveStep::*;
use StatusUpdateMode::{Always, Never, Offer};

// ── 1. Read first, forward only ──────────────────────────────────────────

#[tokio::test]
async fn a_start_with_the_box_ticked_reads_the_task_and_then_writes_once() {
    let s = set_up("todo").await;
    s.moves().session_started(ONE, tick("doing")).await;
    assert_eq!(s.asked(), ["read", "write"]);
    assert_eq!(s.status(), "doing");
    let entries = s.entries();
    assert_eq!(entries.len(), 1);
    assert_eq!((entries[0].step, entries[0].trigger), (Done, MoveTrigger::Start));
    assert_eq!(entries[0].from.as_ref().unwrap().id, "todo");
    assert_eq!(entries[0].to.as_ref().unwrap().name, "Our doing");
}

#[tokio::test]
async fn a_task_is_never_moved_back_or_out_of_done_or_canceled() {
    for (status, reason) in [
        ("review", MoveReason::NotForward),
        ("done", MoveReason::TaskClosed),
        ("canceled", MoveReason::TaskClosed),
    ] {
        let s = set_up(status).await;
        s.mode(Always);
        s.moves().session_started(ONE, None).await;
        assert_eq!(s.asked(), ["read"], "{status}");
        assert_eq!(s.steps(), [(Skipped, Some(reason))], "{status}");
    }
    let s = set_up("doing").await;
    s.mode(Always);
    s.moves().session_started(ONE, None).await;
    assert_eq!((s.writes(), s.steps()), (0, vec![(AlreadyThere, None)]));
}

#[tokio::test]
async fn an_archived_task_is_left_alone() {
    let s = set_up("todo").await;
    s.set(|task| task.archived = true);
    s.moves().session_started(ONE, tick("doing")).await;
    assert_eq!((s.writes(), s.steps()), (0, vec![(Skipped, Some(MoveReason::TaskArchived))]));
}

#[tokio::test]
async fn a_box_that_named_another_status_than_the_settings_changes_nothing() {
    let s = set_up("todo").await;
    s.moves().session_started(ONE, tick("review")).await;
    assert_eq!((s.writes(), s.steps()), (0, vec![(Skipped, Some(MoveReason::SettingsChanged))]));
    let other_task = MoveTask { task_id: "t2".into(), ..tick("doing").unwrap() };
    s.moves().session_started(ONE, Some(other_task)).await;
    assert_eq!(s.writes(), 0);
}

// ── 2. Off, Never, No change, no tick ────────────────────────────────────

#[tokio::test]
async fn nothing_is_sent_when_the_settings_or_the_box_say_no() {
    let s = set_up("todo").await;
    s.moves().session_started(ONE, None).await;
    s.own_merge(None).await;
    s.mode(Never);
    s.moves().session_started(ONE, tick("doing")).await;
    let none = StatusUpdates { mode: Always, on_start: EventTarget::NoChange, on_merge: EventTarget::NoChange, ..Default::default() };
    save_status_updates("app", &none).unwrap();
    s.moves().session_started(ONE, tick("doing")).await;
    s.own_merge_again().await;
    s.mode(Always);
    set_app_plugin_enabled("tasks", false).unwrap();
    s.moves().session_started(ONE, None).await;
    assert!(s.moves().pick("app", "t1", "done", "todo").await.is_err());
    assert_eq!(s.moves().offer("app", None, &s.link(), MoveTrigger::Start).await, Ok(None));
    assert!(s.asked().is_empty(), "{:?}", s.asked());
    assert_eq!(s.steps(), [(Skipped, Some(MoveReason::Never))], "the ticked box is answered, once");
}

impl Setup {
    async fn own_merge_again(&self) {
        commit(&self.wt, "again.txt");
        self.own_merge(None).await;
    }
}

#[tokio::test]
async fn settings_that_cannot_be_read_change_nothing() {
    let s = set_up("todo").await;
    let path = crate::core::resolve_registry_entry("app").unwrap().unwrap().path;
    let mut pointer: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    pointer["local_task_tracker"]["status_updates"] = json!({ "mode": "sometimes" });
    std::fs::write(&path, pointer.to_string()).unwrap();
    s.moves().session_started(ONE, tick("doing")).await;
    assert!(s.asked().is_empty());
}

#[tokio::test]
async fn a_change_of_the_settings_during_the_read_stops_the_write() {
    let s = set_up("todo").await;
    s.mode(Always);
    let path = crate::core::resolve_registry_entry("app").unwrap().unwrap().path;
    s.set(|task| {
        task.after_read = Some(Box::new(move || {
            let text = std::fs::read_to_string(&path).unwrap().replace("\"always\"", "\"never\"");
            std::fs::write(&path, text).unwrap();
        }));
    });
    s.moves().session_started(ONE, None).await;
    assert_eq!((s.writes(), s.steps()), (0, vec![(Skipped, Some(MoveReason::SettingsChanged))]));
}

// ── 3. Once ──────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_repeat_a_restart_and_two_at_once_give_one_write() {
    let mut s = set_up("todo").await;
    s.mode(Always);
    let moves = s.moves();
    tokio::join!(moves.session_started(ONE, None), moves.session_started(ONE, None));
    assert_eq!(s.writes(), 1);
    // Someone moves it back. The same start must not move it again.
    s.set(|task| task.status = "todo".into());
    s.restart();
    s.moves().session_started(ONE, None).await;
    assert_eq!((s.writes(), s.status().as_str()), (1, "todo"));
}

#[tokio::test]
async fn a_lost_answer_is_settled_by_reading_and_never_by_sending_again() {
    let s = set_up("todo").await;
    s.set(|task| task.fault = Some(Fault::LostAnswer));
    s.moves().session_started(ONE, tick("doing")).await;
    assert_eq!(s.asked(), ["read", "write", "read"]);
    assert_eq!(s.steps(), [(Done, None)]);

    let s = set_up("todo").await;
    s.set(|task| task.fault = Some(Fault::LostRequest));
    s.moves().session_started(ONE, tick("doing")).await;
    assert_eq!(s.asked(), ["read", "write", "read"]);
    assert_eq!(s.steps(), [(Unconfirmed, Some(MoveReason::TimedOut))]);
}

#[tokio::test]
async fn a_change_cut_off_by_a_quit_waits_for_the_user() {
    let mut s = set_up("todo").await;
    s.mode(Always);
    let cut_off = TaskMove::new("m".into(), MoveTrigger::Start, s.link(), Sending);
    save(ONE, SessionEvent::TaskStatusUpdated(Box::new(cut_off)));
    s.restart();
    s.moves().session_started(ONE, None).await;
    s.moves().check_all_presses().await;
    assert!(s.asked().is_empty());
    let shown = s.moves().shown(ONE).await.unwrap();
    assert!(shown[0].can_retry);
    // It had arrived, so the retry only reads.
    s.set(|task| task.status = "doing".into());
    s.moves().retry(ONE, "m").await.unwrap();
    assert_eq!((s.asked(), s.steps()), (vec!["read"], vec![(AlreadyThere, None)]));
}

#[tokio::test]
async fn without_proof_in_the_transcript_nothing_is_sent() {
    let s = set_up("todo").await;
    *lock(&s.log.fails_from) = Some(Sending);
    s.moves().session_started(ONE, tick("doing")).await;
    assert_eq!((s.writes(), s.steps()), (0, vec![(Failed, Some(MoveReason::Failed))]));
}

// ── 4. Undo ──────────────────────────────────────────────────────────────

#[tokio::test]
async fn undo_gives_back_the_status_only_while_automatics_own_is_still_there() {
    let s = set_up("todo").await;
    s.moves().session_started(ONE, tick("doing")).await;
    let id = s.entries()[0].id.clone();
    s.set(|task| task.status = "review".into());
    assert_eq!(s.moves().undo(ONE, &id).await, Err(MoveReason::StatusChanged));
    assert_eq!((s.status().as_str(), s.writes()), ("review", 1));
    s.set(|task| task.status = "doing".into());
    s.moves().undo(ONE, &id).await.unwrap();
    assert_eq!((s.status().as_str(), s.steps()), ("todo", vec![(Undone, None)]));
    assert_eq!(s.moves().undo(ONE, &id).await, Err(MoveReason::StatusChanged), "only once");
    s.moves().session_started(ONE, tick("doing")).await;
    assert_eq!(s.writes(), 2, "an undone start does not count as new");
}

#[tokio::test]
async fn undo_works_out_of_done_and_long_after() {
    let s = set_up("doing").await;
    s.own_merge(tick("done")).await;
    assert_eq!(s.status(), "done");
    let old = TaskMove { at_ms: (Utc::now() - Duration::days(30)).timestamp_millis(), ..s.entries()[0].clone() };
    save(ONE, SessionEvent::TaskStatusUpdated(Box::new(old.clone())));
    s.moves().undo(ONE, &old.id).await.unwrap();
    assert_eq!(s.status(), "doing");
}

// ── 5. By hand ───────────────────────────────────────────────────────────

#[tokio::test]
async fn a_picked_status_goes_any_way_but_not_over_a_change_the_user_did_not_see() {
    let s = set_up("done").await;
    let changed = s.moves().pick("app", "t1", "todo", "done").await.unwrap();
    assert!(matches!(changed, PickedStatus::Changed { .. }), "{changed:?}");
    assert_eq!((s.asked(), s.status().as_str()), (vec!["read", "write"], "todo"));
    let seen_late = s.moves().pick("app", "t1", "doing", "done").await.unwrap();
    let PickedStatus::Unchanged { reason: MoveReason::StatusChanged, now } = seen_late else { panic!("{seen_late:?}") };
    assert_eq!((now.id.as_str(), s.writes()), ("todo", 1));
    // The undo is the same change with the two swapped.
    s.moves().pick("app", "t1", "done", "todo").await.unwrap();
    assert_eq!(s.status(), "done");
}

// ── 6. Merges ────────────────────────────────────────────────────────────

#[tokio::test]
async fn automatics_own_merge_moves_the_task_once() {
    let mut s = set_up("doing").await;
    s.own_merge(tick("done")).await;
    assert_eq!((s.writes(), s.status().as_str()), (1, "done"));
    let made = s.entries()[0].merge_commit.clone().unwrap();
    s.set(|task| task.status = "doing".into());
    s.restart();
    s.moves().work_merged(ONE, tick("done"), made, None).await;
    assert_eq!(s.writes(), 1);
}

#[test]
fn a_merge_of_what_was_merged_before_is_no_new_merge() {
    let merge = |commit: Option<&str>| SessionEvent::GitActed {
        action: SessionGitAction::Merge,
        branch: None,
        into: None,
        commit: commit.map(str::to_string),
        note: None,
    };
    assert_eq!(merged_commit(&[merge(None)]), None);
    assert_eq!(merged_commit(&[]), None);
    let set = [merge(Some("a")).in_repository(Some("web")), merge(None).in_repository(Some("api"))];
    assert_eq!(merged_commit(&set), Some("a".into()));
}

#[tokio::test]
async fn another_sessions_open_work_keeps_the_task_where_it_is() {
    let s = set_up("doing").await;
    s.other_session();
    let offer = s.moves().offer("app", Some(ONE), &s.link(), MoveTrigger::Merge).await.unwrap().unwrap();
    assert!(offer.show && !offer.ticked);
    assert_eq!(offer.reason, Some(MoveReason::OtherSessionOpen));
    let start = s.moves().offer("app", None, &s.link(), MoveTrigger::Start).await.unwrap().unwrap();
    assert!(!start.ticked, "a start too");
    s.own_merge(tick("done")).await;
    assert_eq!((s.writes(), s.steps()), (0, vec![(Skipped, Some(MoveReason::OtherSessionOpen))]));
    // The user ticked the box although it started unticked.
    commit(&s.wt, "more.txt");
    s.own_merge(offer.move_task).await;
    assert_eq!(s.status(), "done");
}

#[tokio::test]
async fn always_waits_for_the_other_session_too() {
    let s = set_up("doing").await;
    s.mode(Always);
    let other = s.other_session();
    s.own_merge(None).await;
    assert_eq!((s.writes(), s.steps()), (0, vec![(Skipped, Some(MoveReason::OtherSessionOpen))]));
    git(&s.root, &["merge", "-q", "--no-ff", "-m", "two", "session/two"]);
    assert!(other.is_dir());
    commit(&s.wt, "last.txt");
    s.own_merge(None).await;
    assert_eq!((s.status().as_str(), s.steps().pop()), ("done", Some((Done, None))));
}

#[tokio::test]
async fn files_the_session_did_not_commit_hold_its_merge_back() {
    let s = set_up("doing").await;
    std::fs::write(s.wt.join("loose.txt"), "x").unwrap();
    let offer = s.moves().offer("app", Some(ONE), &s.link(), MoveTrigger::Merge).await.unwrap().unwrap();
    assert_eq!((offer.ticked, offer.reason), (false, Some(MoveReason::OwnWorkLeft)));
    s.own_merge(tick("done")).await;
    assert_eq!((s.writes(), s.steps()), (0, vec![(Skipped, Some(MoveReason::OwnWorkLeft))]));
}

// ── 7. Failures ──────────────────────────────────────────────────────────

#[tokio::test]
async fn a_failed_change_is_reported_and_try_again_works_once() {
    for (fault, reason, asked) in [
        (Fault::Status(403), MoveReason::NoAccess, vec!["read", "write"]),
        (Fault::Status(429), MoveReason::RateLimited, vec!["read", "write"]),
        (Fault::Errors, MoveReason::Failed, vec!["read", "write", "read"]),
    ] {
        let s = set_up("doing").await;
        s.set(|task| task.fault = Some(fault));
        s.own_merge(tick("done")).await;
        assert_eq!((s.asked(), s.steps()), (asked, vec![(Failed, Some(reason))]), "{fault:?}");
        if fault == Fault::Status(429) {
            let before = s.asked().len();
            let id = s.entries()[0].id.clone();
            s.moves().retry(ONE, &id).await.unwrap();
            assert_eq!(s.asked().len(), before, "nothing is sent before the wait ends");
            continue;
        }
        let id = s.entries()[0].id.clone();
        let moves = s.moves();
        let (one, two) = tokio::join!(moves.retry(ONE, &id), moves.retry(ONE, &id));
        assert_eq!([one, two].iter().filter(|tried| tried.is_ok()).count(), 1);
        assert_eq!((s.writes(), s.status().as_str()), (2, "done"));
        assert_eq!(s.moves().retry(ONE, &id).await, Err(MoveReason::StatusChanged));
    }
}

#[tokio::test]
async fn a_task_that_cannot_be_read_is_not_changed_and_can_be_tried_again() {
    let s = set_up("doing").await;
    s.set(|task| task.failing_reads = 1);
    s.own_merge(tick("done")).await;
    assert_eq!((s.writes(), s.steps()), (0, vec![(Failed, Some(MoveReason::Failed))]));
    let id = s.entries()[0].id.clone();
    s.moves().retry(ONE, &id).await.unwrap();
    assert_eq!((s.writes(), s.status().as_str()), (1, "done"));
}

#[tokio::test]
async fn a_refused_keychain_is_not_asked_again_in_the_background() {
    let s = set_up("todo").await;
    s.mode(Always);
    forget_known_key(&s.account);
    let secret = format!("connection:{}:api_key", s.account);
    secret_store::set_test_fault(&secret, Some(secret_store::TestFault::Unreadable));
    s.moves().session_started(ONE, None).await;
    secret_store::set_test_fault(&secret, None);
    assert_eq!(s.steps(), [(Failed, Some(MoveReason::SecretStore))]);
    commit(&s.wt, "more.txt");
    s.own_merge(None).await;
    assert!(s.asked().is_empty(), "the next event does not try");
    let id = s.entries()[0].id.clone();
    s.moves().retry(ONE, &id).await.unwrap();
    assert_eq!(s.status(), "doing", "the user can");
}

#[tokio::test]
async fn no_key_and_no_text_of_the_task_is_kept_or_shown() {
    for fault in [None, Some(Fault::Status(403)), Some(Fault::Errors), Some(Fault::LostRequest)] {
        let s = set_up("doing").await;
        s.set(|task| task.fault = fault);
        s.own_merge(tick("done")).await;
        let shown = format!("{:?}", s.moves().shown(ONE).await.unwrap());
        let saved = std::fs::read_to_string(store().transcript_path(ONE).unwrap()).unwrap();
        for text in [shown, saved] {
            assert!(!text.contains("MARKER"), "{text}");
        }
        for request in s.server.requests().iter().filter(|request| request.contains("TaskStanding")) {
            assert!(!request.contains("title") && !request.contains("description"), "{request}");
        }
    }
    let s = set_up("doing").await;
    s.set(|task| task.fault = Some(Fault::Errors));
    let error = s.moves().pick("app", "t1", "done", "doing").await.unwrap_err();
    assert!(!format!("{error:?}").contains("MARKER"));
}

// ── 8. The bar's Merge button ────────────────────────────────────────────

#[tokio::test]
async fn a_press_writes_once_its_commit_is_in_main_even_after_a_clean_up_and_a_restart() {
    let mut s = set_up("doing").await;
    let head = git(&s.wt, &["rev-parse", "HEAD"]);
    s.press(tick("done")).await.expect("kept");
    assert_eq!(s.entries()[0].commits, [PressedCommit { repository: None, commit: head, into: Some("main".into()) }]);
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty(), "nothing is merged yet");
    s.merge();
    s.clean_up();
    s.restart();
    s.moves().check_all_presses().await;
    assert_eq!((s.writes(), s.status().as_str()), (1, "done"));
    s.restart();
    s.set(|task| task.status = "doing".into());
    s.moves().check_all_presses().await;
    s.moves().check_press(ONE).await;
    assert_eq!(s.writes(), 1);
}

#[tokio::test]
async fn a_fast_forward_counts_and_two_checks_at_once_write_once() {
    let s = set_up("doing").await;
    s.press(tick("done")).await.unwrap();
    git(&s.root, &["merge", "-q", "--ff-only", BRANCH]);
    let moves = s.moves();
    tokio::join!(moves.check_press(ONE), moves.check_press(ONE));
    assert_eq!((s.writes(), s.status().as_str()), (1, "done"));
}

#[tokio::test]
async fn a_squash_no_merge_or_a_merge_of_other_commits_writes_nothing() {
    let s = set_up("doing").await;
    s.press(tick("done")).await.unwrap();
    s.moves().check_press(ONE).await;
    let other = s.other_session();
    git(&s.root, &["merge", "-q", "--no-ff", "-m", "two", "session/two"]);
    assert!(other.is_dir());
    s.moves().check_press(ONE).await;
    git(&s.root, &["merge", "-q", "--squash", BRANCH]);
    git(&s.root, &["commit", "-q", "-m", "squashed"]);
    s.moves().check_press(ONE).await;
    s.clean_up();
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty());
}

#[tokio::test]
async fn a_merge_without_the_tick_or_without_a_press_writes_nothing() {
    let s = set_up("doing").await;
    assert_eq!(s.press(None).await, None);
    s.merge();
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty() && s.entries().is_empty());

    let s = set_up("doing").await;
    s.mode(Always);
    save(ONE, message(None));
    s.merge();
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty(), "the user typed it");
}

#[tokio::test]
async fn always_covers_the_button_without_a_box() {
    let s = set_up("doing").await;
    s.mode(Always);
    s.press(None).await.expect("kept");
    s.merge();
    s.moves().check_press(ONE).await;
    assert_eq!((s.writes(), s.status().as_str()), (1, "done"));
}

#[tokio::test]
async fn a_press_with_nothing_left_to_merge_writes_nothing() {
    let s = set_up("doing").await;
    s.merge();
    s.mode(Always);
    assert_eq!(s.press(None).await, None);
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty() && s.entries().is_empty(), "nothing was ticked, so there is nothing to answer");
}

#[tokio::test]
async fn a_ticked_press_with_no_commits_to_merge_is_answered() {
    let s = set_up("doing").await;
    s.merge();
    assert_eq!(s.press(tick("done")).await, None);
    // `steps` reads the transcript, so the saved step gives the same reason back.
    assert_eq!(s.steps(), [(Skipped, Some(MoveReason::NothingToMerge))]);
    let saved = serde_json::to_value(s.entries().remove(0)).unwrap();
    assert_eq!(saved["reason"], "nothingToMerge");
    std::fs::write(s.wt.join("open.txt"), "not committed").unwrap();
    assert_eq!(s.press(tick("done")).await, None);
    assert_eq!(s.steps()[1..], [(Skipped, Some(MoveReason::NothingToMerge))]);
    // Git cannot say any more, which is another reason.
    s.clean_up();
    assert_eq!(s.press(tick("done")).await, None);
    assert_eq!(s.steps()[2..], [(Skipped, Some(MoveReason::WorkUnread))]);
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty() && !s.waits().await);
}

#[tokio::test]
async fn a_press_that_stopped_counting_writes_nothing() {
    /// What ends the press of a session.
    type End = fn(&Setup);
    let ends: [(&str, End); 4] = [
        ("a typed message", |_| save(ONE, message(None))),
        ("the settings changed", |s| s.mode(Always)),
        ("the link was made again", |s| {
            let again = SessionRecord { task_linked_at: Some((Utc::now() + Duration::seconds(1)).to_rfc3339()), ..store().load_record(ONE).unwrap() };
            store().save_record(&again).unwrap();
            assert_eq!(again.task_link, Some(s.link()));
        }),
        ("a day went by", |s| {
            let old = s.entries().remove(0);
            let old = TaskMove { at_ms: (Utc::now() - Duration::hours(25)).timestamp_millis(), ..old };
            save(ONE, SessionEvent::TaskStatusUpdated(Box::new(old)));
        }),
    ];
    for (why, end) in ends {
        let mut s = set_up("doing").await;
        s.press(tick("done")).await.unwrap();
        // The settings keep the time of a change to the millisecond.
        tokio::time::sleep(StdDuration::from_millis(5)).await;
        end(&s);
        s.merge();
        s.moves().check_press(ONE).await;
        s.restart();
        s.moves().check_all_presses().await;
        assert!(s.asked().is_empty(), "{why}");
    }
}

#[tokio::test]
async fn a_second_press_without_the_tick_takes_the_first_ones_place() {
    let s = set_up("doing").await;
    s.press(tick("done")).await.unwrap();
    assert_eq!(s.press(None).await, None);
    s.merge();
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty());
    assert!(!s.waits().await);
}

#[tokio::test]
async fn a_press_whose_message_did_not_arrive_is_not_saved() {
    let s = set_up("doing").await;
    assert!(s.moves().merge_pressed(ONE, tick("done")).await.is_some());
    assert!(s.entries().is_empty());
    // The user types something else, and the work is merged.
    save(ONE, message(None));
    s.merge();
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty());
}

#[tokio::test]
async fn commits_added_after_the_press_hold_it_until_they_are_merged_too() {
    let s = set_up("doing").await;
    let pressed = git(&s.wt, &["rev-parse", "HEAD"]);
    s.press(tick("done")).await.unwrap();
    commit(&s.wt, "later.txt");
    git(&s.root, &["merge", "-q", "--no-ff", "-m", "first", &pressed]);
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty());
    s.merge();
    s.moves().check_press(ONE).await;
    assert_eq!(s.writes(), 1);
}

#[tokio::test]
async fn a_press_and_automatics_own_merge_of_the_same_work_write_once() {
    // The press is checked first.
    let s = set_up("doing").await;
    s.press(anyway(tick("done"))).await.unwrap();
    s.merge();
    s.moves().check_press(ONE).await;
    assert_eq!(s.writes(), 1);
    s.set(|task| task.status = "doing".into());
    let made = git(&s.root, &["rev-parse", "main"]);
    save(
        ONE,
        SessionEvent::GitActed { action: SessionGitAction::Merge, branch: None, into: None, commit: Some(made.clone()), note: None },
    );
    s.moves().work_merged(ONE, tick("done"), made, None).await;
    assert_eq!(s.writes(), 1);

    // Automatic's merge comes first.
    let s = set_up("doing").await;
    s.press(tick("done")).await.unwrap();
    s.own_merge(tick("done")).await;
    s.set(|task| task.status = "doing".into());
    s.moves().check_press(ONE).await;
    assert_eq!(s.writes(), 1);
}

/// Make session ONE one over the repositories `api`, `web` and `docs` of the
/// project `many`, with a commit in the first two. Returns the project folder.
fn over_repositories(s: &Setup) -> PathBuf {
    let (root, set) = (s._dir.path().canonicalize().unwrap().join("many"), ".automatic/worktrees/.sets/one");
    let mut repositories = Vec::new();
    for name in ["api", "web", "docs"] {
        init(&root.join(name));
        let wt = root.join(set).join(name);
        git(&root.join(name), &["worktree", "add", "-q", "-b", BRANCH, &wt.to_string_lossy()]);
        if name != "docs" {
            commit(&wt, "work.txt");
        }
        let (folder, branch) = (wt.to_string_lossy().into_owned(), Some(BRANCH.to_string()));
        repositories.push(SessionRepository {
            name: name.into(),
            folder,
            branch,
            start_branch: None,
            other_branch: None,
            head_at_start: None,
            dirty_at_start: None,
        });
    }
    let project = Project { name: "many".into(), directory: root.to_string_lossy().into_owned(), ..Default::default() };
    crate::core::save_project("many", &serde_json::to_string(&project).unwrap()).unwrap();
    let source = LinearProject { id: "p1".into(), name: "Storefront".into() };
    save_task_tracker("many", Some(&TaskTracker::Linear { account: s.account.clone(), project: source })).unwrap();
    let record = SessionRecord { project: "many".into(), repositories, ..s.session(ONE, &root.join(set), None) };
    store().save_record(&record).unwrap();
    root
}

#[tokio::test]
async fn every_repository_with_commits_at_the_press_has_to_be_merged() {
    let s = set_up("doing").await;
    let root = over_repositories(&s);
    s.press(tick("done")).await.unwrap();
    let asked: Vec<_> = s.entries()[0].commits.iter().map(|commit| commit.repository.clone().unwrap()).collect();
    assert_eq!(asked, ["api", "web"]);
    for (name, writes) in [("api", 0), ("web", 1)] {
        git(&root.join(name), &["merge", "-q", "--no-ff", "-m", "merge", BRANCH]);
        s.moves().check_press(ONE).await;
        assert_eq!(s.writes(), writes, "{name}");
    }
}

#[tokio::test]
async fn a_press_over_repositories_counts_after_their_worktrees_and_branches_are_gone() {
    let mut s = set_up("doing").await;
    let root = over_repositories(&s);
    s.press(tick("done")).await.unwrap();
    for (name, writes) in [("api", 0), ("web", 1)] {
        let repository = root.join(name);
        git(&repository, &["merge", "-q", "--no-ff", "-m", "merge", BRANCH]);
        git(&repository, &["worktree", "remove", "--force", &root.join(".automatic/worktrees/.sets/one").join(name).to_string_lossy()]);
        git(&repository, &["branch", "-q", "-D", BRANCH]);
        s.restart();
        s.moves().check_all_presses().await;
        assert_eq!(s.writes(), writes, "{name}");
    }
    assert_eq!(s.status(), "done");
}

// ── 8b. The branch a press is to be merged into ──────────────────────────

/// Make session ONE one in the project folder, on branch `feature` with a
/// commit `main` does not have.
fn in_project_folder(s: &Setup) {
    git(&s.root, &["checkout", "-q", "-b", "feature"]);
    store().save_record(&s.session(ONE, &s.root, None)).unwrap();
    commit(&s.root, "feature.txt");
}

fn set_merge_branch(name: &str) {
    let mut project: Project = serde_json::from_str(&crate::core::read_project("app").unwrap()).unwrap();
    project.merge_branch = Some(name.into());
    crate::core::save_project("app", &serde_json::to_string(&project).unwrap()).unwrap();
}

#[tokio::test]
async fn a_changed_merge_branch_setting_does_not_move_a_press_to_it() {
    let s = set_up("doing").await;
    in_project_folder(&s);
    s.press(tick("done")).await.unwrap();
    set_merge_branch("feature");
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty());
    // The branch of the press still proves it.
    git(&s.root, &["checkout", "-q", "main"]);
    git(&s.root, &["merge", "-q", "--no-ff", "-m", "merge", "feature"]);
    s.moves().check_press(ONE).await;
    assert_eq!((s.writes(), s.status().as_str()), (1, "done"));
}

#[tokio::test]
async fn a_third_branch_that_holds_the_work_of_a_worktree_is_no_main_branch() {
    let s = set_up("doing").await;
    s.press(tick("done")).await.unwrap();
    git(&s.root, &["branch", "copy", BRANCH]);
    set_merge_branch("copy");
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty());
}

#[tokio::test]
async fn a_checkout_of_a_branch_started_from_the_work_does_not_move_a_press_to_it() {
    let s = set_up("doing").await;
    in_project_folder(&s);
    s.press(tick("done")).await.unwrap();
    git(&s.root, &["checkout", "-q", "-b", "session/kept"]);
    git(&s.root, &["config", "--local", "branch.session/kept.automaticBase", "feature"]);
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty());
}

#[tokio::test]
async fn later_commits_are_compared_with_the_branch_of_the_press_too() {
    let s = set_up("doing").await;
    in_project_folder(&s);
    let pressed = git(&s.root, &["rev-parse", "HEAD"]);
    s.press(tick("done")).await.unwrap();
    commit(&s.root, "later.txt");
    set_merge_branch("feature");
    git(&s.root, &["branch", "-f", "main", &pressed]);
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty(), "the later commit is not in main");
}

#[tokio::test]
async fn a_press_without_a_branch_or_whose_branch_is_gone_moves_nothing() {
    let s = set_up("doing").await;
    s.press(tick("done")).await.unwrap();
    let press = s.entries().remove(0);
    let commits = press.commits.iter().cloned().map(|commit| PressedCommit { into: None, ..commit }).collect();
    save(ONE, SessionEvent::TaskStatusUpdated(Box::new(TaskMove { commits, ..press })));
    assert!(!s.waits().await);
    s.merge();
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty(), "no name");

    let s = set_up("doing").await;
    s.press(tick("done")).await.unwrap();
    s.merge();
    git(&s.root, &["branch", "-m", "main", "trunk"]);
    set_merge_branch("trunk");
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty(), "the branch is gone");
}

// ── 8c. What the user is told ────────────────────────────────────────────

impl Setup {
    /// Whether a screen shows a press that waits for its merge.
    async fn waits(&self) -> bool {
        self.moves().shown(ONE).await.unwrap().iter().any(|shown| shown.is_waiting)
    }
}

#[tokio::test]
async fn only_a_press_that_still_counts_is_shown_as_waiting() {
    let ends: [(&str, fn(&Setup)); 3] = [
        ("a typed message", |_| save(ONE, message(None))),
        ("the settings", |s| s.mode(Always)),
        ("its age", |s| {
            let old = s.entries().remove(0);
            let old = TaskMove { at_ms: (Utc::now() - Duration::hours(25)).timestamp_millis(), ..old };
            save(ONE, SessionEvent::TaskStatusUpdated(Box::new(old)));
        }),
    ];
    for (why, end) in ends {
        let s = set_up("doing").await;
        s.press(tick("done")).await.unwrap();
        assert!(s.waits().await, "{why}");
        tokio::time::sleep(StdDuration::from_millis(5)).await;
        end(&s);
        assert_eq!(s.entries().last().unwrap().step, Pressed);
        assert!(!s.waits().await, "{why}");
    }
}

#[tokio::test]
async fn a_ticked_press_that_cannot_be_kept_is_answered() {
    let s = set_up("doing").await;
    std::fs::rename(s.root.join(".git"), s.root.join("moved")).unwrap();
    assert_eq!(s.press(tick("done")).await, None);
    assert_eq!(s.steps(), [(Skipped, Some(MoveReason::WorkUnread))]);
    assert!(!s.moves().shown(ONE).await.unwrap()[0].can_retry, "nothing is merged yet");
    std::fs::rename(s.root.join("moved"), s.root.join(".git")).unwrap();
    s.mode(Never);
    assert_eq!(s.press(tick("done")).await, None);
    assert_eq!(s.steps()[1..], [(Skipped, Some(MoveReason::Never))]);
    assert_eq!(s.press(None).await, None);
    assert_eq!(s.entries().len(), 2, "without a tick there is nothing to answer");
}

#[tokio::test]
async fn a_ticked_own_merge_that_the_settings_refuse_is_answered_once() {
    let s = set_up("doing").await;
    let none = StatusUpdates { on_merge: EventTarget::NoChange, ..Default::default() };
    save_status_updates("app", &none).unwrap();
    s.own_merge(tick("done")).await;
    assert_eq!(s.steps(), [(Skipped, Some(MoveReason::NoChange))]);
    let made = s.entries()[0].merge_commit.clone().unwrap();
    s.moves().work_merged(ONE, tick("done"), made, None).await;
    assert_eq!((s.asked().len(), s.entries().len()), (0, 1));
}

#[tokio::test]
async fn a_ticked_box_whose_target_the_team_does_not_have_is_answered() {
    let s = set_up("todo").await;
    let none = EventTarget::Statuses { by_team: Default::default() };
    save_status_updates("app", &StatusUpdates { on_start: none, ..Default::default() }).unwrap();
    s.moves().session_started(ONE, tick("doing")).await;
    assert_eq!((s.writes(), s.steps()), (0, vec![(Skipped, Some(MoveReason::NoChange))]));
}

#[tokio::test]
async fn a_merge_without_proof_changes_nothing_until_the_user_tries_again() {
    let s = set_up("doing").await;
    s.merge();
    s.moves().merge_unproven(ONE, tick("done").unwrap()).await;
    assert_eq!((s.asked().len(), s.steps()), (0, vec![(Failed, Some(MoveReason::Failed))]));
    s.moves().merge_unproven(ONE, tick("done").unwrap()).await;
    assert_eq!(s.entries().len(), 1, "told once");
    let id = s.entries()[0].id.clone();
    s.moves().retry(ONE, &id).await.unwrap();
    assert_eq!((s.writes(), s.status().as_str()), (1, "done"));
}

#[tokio::test]
async fn a_merge_that_was_dealt_with_is_not_reported_or_made_again_after_a_restart() {
    let mut s = set_up("doing").await;
    s.own_merge(tick("done")).await;
    s.set(|task| task.status = "doing".into());
    s.restart();
    s.moves().merge_unproven(ONE, tick("done").unwrap()).await;
    assert_eq!((s.writes(), s.steps()), (1, vec![(Done, None)]));
}

#[test]
fn only_a_merge_with_nothing_left_to_do_was_merged_before() {
    let stopped = |reason| SessionEvent::GitStopped {
        action: SessionGitAction::Merge,
        reason,
        branch: None,
        into: None,
        conflicts: 0,
        nothing_merged: true,
        error: None,
    };
    let nothing = stopped(GitStopReason::NothingToDo);
    assert!(was_merged_before(&[nothing.clone()]));
    assert!(was_merged_before(&[nothing.clone().in_repository(Some("web"))]));
    assert!(!was_merged_before(&[nothing, stopped(GitStopReason::Conflicts)]));
    assert!(!was_merged_before(&[]));
}

#[tokio::test]
async fn a_change_that_arrived_after_all_can_be_undone_when_automatic_sent_it() {
    for cut_off in [false, true] {
        let s = set_up("todo").await;
        s.moves().session_started(ONE, tick("doing")).await;
        // The app closed, or the answer and the check after it were lost.
        let step = if cut_off { Sending } else { Unconfirmed };
        let sent = s.entries()[0].next(step);
        save(ONE, SessionEvent::TaskStatusUpdated(Box::new(sent.clone())));
        // A try that cannot read the task does not forget that it was sent.
        s.set(|task| task.failing_reads = 1);
        s.moves().retry(ONE, &sent.id).await.unwrap();
        assert_eq!(s.entries()[0].step, Unconfirmed);
        s.moves().retry(ONE, &sent.id).await.unwrap();
        let entry = s.entries().remove(0);
        assert_eq!((entry.step, entry.from, entry.to), (Done, sent.from, sent.to));
        s.moves().undo(ONE, &sent.id).await.unwrap();
        assert_eq!((s.writes(), s.status().as_str()), (2, "todo"));
    }
}

#[tokio::test]
async fn a_status_someone_else_set_cannot_be_undone() {
    let s = set_up("todo").await;
    s.set(|task| task.fault = Some(Fault::Status(403)));
    s.moves().session_started(ONE, tick("doing")).await;
    assert_eq!(s.entries()[0].step, Failed, "Linear refused it");
    s.set(|task| task.status = "doing".into());
    let id = s.entries()[0].id.clone();
    s.moves().retry(ONE, &id).await.unwrap();
    assert_eq!(s.steps(), [(AlreadyThere, None)]);
    assert!(!s.moves().shown(ONE).await.unwrap()[0].can_undo);
}

// ── 9. Pull requests ─────────────────────────────────────────────────────

fn pull(number: u64, draft: bool, created: DateTime<Utc>) -> PullSummary {
    PullSummary {
        number,
        title: "A title".into(),
        url: String::new(),
        repo: "acme/app".into(),
        author: None,
        is_draft: draft,
        created_at: created.to_rfc3339(),
        updated_at: created.to_rfc3339(),
        review_decision: None,
        mergeable: Mergeable::Unknown,
        checks: None,
        additions: 0,
        deletions: 0,
        head_ref: BRANCH.into(),
        base_ref: "main".into(),
        is_cross_repository: false,
        labels: Vec::new(),
        reasons: Vec::new(),
        projects: vec![ProjectTag { key: "app".into(), name: "app".into(), repository: None, read_only: false, owner: "acme".into() }],
    }
}

fn soon() -> DateTime<Utc> {
    Utc::now() + Duration::seconds(1)
}

#[tokio::test]
async fn on_offer_the_session_asks_once_and_one_press_moves_the_task() {
    let mut s = set_up("doing").await;
    for _ in 0..2 {
        s.moves().pulls_listed(&[pull(7, false, soon())]).await;
    }
    assert_eq!((s.asked(), s.steps()), (vec!["read"], vec![(Offered, None)]));
    s.restart();
    s.moves().pulls_listed(&[pull(7, false, soon())]).await;
    assert_eq!(s.entries().len(), 1);
    let id = s.entries()[0].id.clone();
    assert!(s.moves().shown(ONE).await.unwrap()[0].can_answer);
    s.moves().answer(ONE, &id, true).await.unwrap();
    assert_eq!((s.writes(), s.status().as_str(), s.steps()), (1, "review", vec![(Done, None)]));
    assert_eq!(s.moves().answer(ONE, &id, true).await, Err(MoveReason::StatusChanged));
}

#[tokio::test]
async fn a_declined_question_is_not_asked_again() {
    let s = set_up("doing").await;
    s.moves().pulls_listed(&[pull(7, false, soon())]).await;
    let id = s.entries()[0].id.clone();
    s.moves().answer(ONE, &id, false).await.unwrap();
    s.moves().pulls_listed(&[pull(7, false, soon()), pull(8, false, soon())]).await;
    assert_eq!((s.writes(), s.steps()), (0, vec![(Declined, None)]));
}

#[tokio::test]
async fn a_draft_waits_until_it_is_ready_for_review() {
    for (mode, writes, step) in [(Offer, 0, Offered), (Always, 1, Done)] {
        let s = set_up("doing").await;
        s.mode(mode);
        s.moves().pulls_listed(&[pull(7, true, soon())]).await;
        assert!(s.asked().is_empty() && s.entries().is_empty(), "{mode:?}");
        for _ in 0..2 {
            s.moves().pulls_listed(&[pull(7, false, soon())]).await;
        }
        assert_eq!((s.writes(), s.steps()), (writes, vec![(step, None)]), "{mode:?}");
    }
}

#[tokio::test]
async fn a_draft_from_before_the_link_counts_once_it_is_marked_ready() {
    let s = set_up("doing").await;
    let long_ago = Utc::now() - Duration::days(3);
    s.moves().pulls_listed(&[pull(7, true, long_ago)]).await;
    s.moves().pulls_listed(&[pull(7, false, long_ago)]).await;
    assert_eq!(s.steps(), [(Offered, None)]);
}

#[tokio::test]
async fn a_pull_request_that_is_not_the_sessions_own_new_one_changes_nothing() {
    let s = set_up("doing").await;
    s.mode(Always);
    let fork = PullSummary { is_cross_repository: true, ..pull(1, false, soon()) };
    let branch = PullSummary { head_ref: "session/other".into(), ..pull(2, false, soon()) };
    let project = PullSummary { projects: Vec::new(), ..pull(3, false, soon()) };
    let before_the_link = pull(4, false, Utc::now() - Duration::days(1));
    s.moves().pulls_listed(&[fork, branch, project, before_the_link]).await;
    // Opened after the link, but before the user chose Always.
    s.moves().pulls_listed(&[pull(5, false, Utc::now() - Duration::seconds(2))]).await;
    let old_link = SessionRecord { task_linked_at: None, ..store().load_record(ONE).unwrap() };
    store().save_record(&old_link).unwrap();
    s.moves().pulls_listed(&[pull(6, false, soon())]).await;
    let works_on_it = SessionRecord { external_ref: Some("acme/app#6".into()), ..s.session(ONE, &s.wt, Some(BRANCH)) };
    store().save_record(&works_on_it).unwrap();
    s.moves().pulls_listed(&[pull(6, false, soon())]).await;
    assert!(s.asked().is_empty());
    assert!(s.entries().is_empty());
}

#[tokio::test]
async fn a_team_without_a_review_rule_gets_no_change_and_is_asked_about_once() {
    let s = set_up("doing").await;
    s.set(|task| task.review = None);
    for _ in 0..3 {
        s.moves().pulls_listed(&[pull(7, false, soon())]).await;
    }
    assert_eq!((s.asked(), s.entries().len()), (vec!["read"], 0));
}

// ── 10. Offers ───────────────────────────────────────────────────────────

#[tokio::test]
async fn an_offer_says_what_the_box_needs() {
    let s = set_up("todo").await;
    let offer = |trigger| {
        let (moves, link) = (s.moves(), s.link());
        async move { moves.offer("app", None, &link, trigger).await.unwrap() }
    };
    let start = offer(MoveTrigger::Start).await.unwrap();
    // Session ONE has unmerged work for the same task.
    assert_eq!((start.show, start.ticked, start.to.as_ref().unwrap().id.as_str()), (true, false, "doing"));
    store().delete(ONE).unwrap();
    let start = offer(MoveTrigger::Start).await.unwrap();
    assert_eq!((start.ticked, start.reason), (true, None));
    assert_eq!(start.move_task, tick("doing"));
    s.set(|task| task.status = "review".into());
    let back = offer(MoveTrigger::Start).await.unwrap();
    assert_eq!((back.show, back.reason, back.move_task), (false, Some(MoveReason::NotForward), None));
    s.set(|task| task.status = "todo".into());
    s.mode(Always);
    let always = offer(MoveTrigger::Start).await.unwrap();
    assert_eq!((always.show, always.to.unwrap().id.as_str()), (false, "doing"));
    s.mode(Never);
    assert_eq!(offer(MoveTrigger::Start).await, None);
    assert_eq!(s.writes(), 0);
}

#[tokio::test]
async fn a_run_of_an_orchestrator_or_a_review_changes_no_task() {
    let s = set_up("todo").await;
    s.mode(Always);
    for record in [
        SessionRecord { orchestrator_run: Some("o".into()), ..store().load_record(ONE).unwrap() },
        SessionRecord { reviews: Some(TWO.into()), ..s.session(ONE, &s.wt, Some(BRANCH)) },
    ] {
        store().save_record(&record).unwrap();
        s.moves().session_started(ONE, None).await;
        s.moves().pulls_listed(&[pull(7, false, soon())]).await;
    }
    assert!(s.asked().is_empty());
}

// ── 11. Consent after a failure, and work of others ──────────────────────

#[tokio::test]
async fn trying_a_failed_question_again_asks_it_and_changes_nothing() {
    let s = set_up("doing").await;
    s.set(|task| task.failing_reads = 1);
    s.moves().pulls_listed(&[pull(7, false, soon())]).await;
    assert_eq!(s.steps(), [(Failed, Some(MoveReason::Failed))]);
    let id = s.entries()[0].id.clone();
    s.moves().retry(ONE, &id).await.unwrap();
    assert_eq!((s.writes(), s.steps()), (0, vec![(Offered, None)]));
    // A failure after the answer needs no second one.
    s.set(|task| task.failing_reads = 1);
    s.moves().answer(ONE, &id, true).await.unwrap();
    assert_eq!((s.writes(), s.entries()[0].step), (0, Failed));
    s.moves().retry(ONE, &id).await.unwrap();
    assert_eq!((s.writes(), s.status().as_str()), (1, "review"));
}

#[tokio::test]
async fn trying_again_asks_about_other_work_the_user_did_not_accept() {
    for mode in [Always, Offer] {
        let s = set_up("doing").await;
        s.mode(mode);
        s.set(|task| task.failing_reads = 1);
        s.own_merge(tick("done").filter(|_| mode == Offer)).await;
        s.other_session();
        let id = s.entries()[0].id.clone();
        s.moves().retry(ONE, &id).await.unwrap();
        assert_eq!((s.writes(), s.steps()), (0, vec![(Offered, Some(MoveReason::OtherSessionOpen))]), "{mode:?}");
        s.moves().answer(ONE, &id, true).await.unwrap();
        assert_eq!((s.writes(), s.status().as_str()), (1, "done"), "{mode:?}");
    }
}

#[tokio::test]
async fn other_open_work_holds_back_a_start_and_a_pull_request_too() {
    let s = set_up("todo").await;
    s.mode(Always);
    s.other_session();
    s.moves().session_started(ONE, None).await;
    s.moves().pulls_listed(&[pull(7, false, soon())]).await;
    let held = (Skipped, Some(MoveReason::OtherSessionOpen));
    assert_eq!((s.writes(), s.steps()), (0, vec![held, held]));

    let s = set_up("todo").await;
    s.other_session();
    s.moves().pulls_listed(&[pull(7, false, soon())]).await;
    assert_eq!(s.steps(), [(Offered, Some(MoveReason::OtherSessionOpen))], "the question says so");
}

#[tokio::test]
async fn a_session_whose_project_cannot_be_read_holds_back_and_one_without_a_project_does_not() {
    let s = set_up("todo").await;
    s.mode(Always);
    let other = s._dir.path().canonicalize().unwrap().join("other");
    init(&other);
    let project = Project { name: "other".into(), directory: other.to_string_lossy().into_owned(), ..Default::default() };
    crate::core::save_project("other", &serde_json::to_string(&project).unwrap()).unwrap();
    let record = SessionRecord { project: "other".into(), ..s.session(TWO, &other, None) };
    store().save_record(&record).unwrap();
    std::fs::write(other.join(".automatic.json"), "<<<<<<< HEAD").unwrap();
    s.moves().session_started(ONE, None).await;
    assert_eq!((s.writes(), s.steps()), (0, vec![(Skipped, Some(MoveReason::WorkUnread))]));

    store().save_record(&SessionRecord { project: "gone".into(), ..record }).unwrap();
    s.moves().pulls_listed(&[pull(7, false, soon())]).await;
    assert_eq!((s.writes(), s.status().as_str()), (1, "review"));
}

#[tokio::test]
async fn sessions_that_read_the_task_with_another_key_count_too() {
    let s = set_up("todo").await;
    s.mode(Always);
    s.other_session();
    let record = store().load_record(TWO).unwrap();
    let link = TaskLink { account: "another".into(), ..s.link() };
    store().save_record(&SessionRecord { task_link: Some(link), ..record }).unwrap();
    s.moves().session_started(ONE, None).await;
    assert_eq!((s.writes(), s.steps()), (0, vec![(Skipped, Some(MoveReason::OtherSessionOpen))]));
}

#[tokio::test]
async fn a_press_does_not_count_for_the_sessions_own_branch_as_the_main_one() {
    let s = set_up("doing").await;
    s.press(tick("done")).await.unwrap();
    let mut project: Project = serde_json::from_str(&crate::core::read_project("app").unwrap()).unwrap();
    project.merge_branch = Some(BRANCH.into());
    crate::core::save_project("app", &serde_json::to_string(&project).unwrap()).unwrap();
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty());
}

#[tokio::test]
async fn work_left_is_read_before_an_archive_removes_the_worktree() {
    let s = set_up("doing").await;
    s.merge();
    assert_eq!(s.moves().own_work_left(ONE, tick("done").as_ref()).await, None);
    std::fs::write(s.wt.join("loose.txt"), "x").unwrap();
    let own = s.moves().own_work_left(ONE, tick("done").as_ref()).await;
    assert_eq!(own, Some(MoveReason::OwnWorkLeft));
    s.clean_up();
    let made = git(&s.root, &["rev-parse", "main"]);
    s.moves().work_merged(ONE, tick("done"), made, Some(own)).await;
    assert_eq!((s.writes(), s.steps()), (0, vec![(Skipped, Some(MoveReason::OwnWorkLeft))]));
    assert_eq!(s.moves().own_work_left("0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c19", tick("done").as_ref()).await, Some(MoveReason::WorkUnread));
}

#[tokio::test]
async fn an_orchestrators_merge_ends_a_press() {
    let s = set_up("doing").await;
    s.press(tick("done")).await.unwrap();
    s.moves().others_merge(ONE).await;
    s.merge();
    s.moves().check_press(ONE).await;
    assert!(s.asked().is_empty());
    assert_eq!(s.steps(), [(Withdrawn, None)]);
}

#[tokio::test]
async fn an_undo_that_arrived_without_an_answer_is_done() {
    let s = set_up("todo").await;
    s.moves().session_started(ONE, tick("doing")).await;
    let id = s.entries()[0].id.clone();
    s.set(|task| task.fault = Some(Fault::LostAnswer));
    s.moves().undo(ONE, &id).await.unwrap();
    assert_eq!((s.writes(), s.status().as_str(), s.steps()), (2, "todo", vec![(Undone, None)]));
    // The same, when the app was closed before it could look.
    let cut_off = s.entries()[0].next(Undoing);
    save(ONE, SessionEvent::TaskStatusUpdated(Box::new(cut_off)));
    s.moves().undo(ONE, &id).await.unwrap();
    assert_eq!((s.writes(), s.steps()), (2, vec![(Undone, None)]));
}

#[tokio::test]
async fn a_box_does_not_ask_a_refused_keychain_again() {
    let s = set_up("todo").await;
    forget_known_key(&s.account);
    let secret = format!("connection:{}:api_key", s.account);
    secret_store::set_test_fault(&secret, Some(secret_store::TestFault::Unreadable));
    let offer = || async { s.moves().offer("app", None, &s.link(), MoveTrigger::Start).await.unwrap_err().kind };
    assert_eq!(offer().await, TaskErrorKind::SecretStore);
    secret_store::set_test_fault(&secret, None);
    assert_eq!(offer().await, TaskErrorKind::SecretStore);
    assert!(s.asked().is_empty());
}
