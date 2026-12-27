//! The Work list: what each worker an orchestrator started is doing now.
//!
//! Built from live worker state, joined with the ledger for each item's
//! title and external reference, so it never shows a stage the ledger has
//! not caught up with. One list feeds the rendered ledger, `orch_list_sessions`
//! and the GUI's Work tab, so all three agree. Pure.

use std::collections::HashMap;

use serde::Serialize;

use crate::agent_sessions::activity::SessionActivity;
use crate::agent_sessions::events::is_format_or_separator;
use crate::agent_sessions::hold::HoldReason;

use super::control::WorkerInfo;
use super::ledger::{Ledger, Stage};

/// What a worker is doing, as the Work list shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkStatus {
    /// Running a turn.
    Working,
    /// Waiting for the user, or an orchestrator, to approve an action.
    Approval,
    /// Waiting for an answer to a question.
    Question,
    /// Its turn finished, and background tasks it started still run. One
    /// that ends starts a turn by itself.
    Background,
    /// Held by the user's pause of its orchestrator.
    HeldByPause,
    /// Held by an orchestrator with `orch_hold`.
    HeldByOrchestrator,
    /// Held by the user.
    HeldByUser,
    /// Paused by the user: asked to finish its step and wait.
    PausedByUser,
    /// Running, with its turn finished and nothing to review or merge yet.
    Idle,
    /// Its branch is committed and waits for a review or checks.
    Review,
    /// Approved, with checks passing: waits to be merged.
    MergeQueue,
    /// Merged into its target.
    Done,
    /// Not running, not held and not merged.
    Ended,
}

impl WorkStatus {
    /// The status in words, for the rendered ledger.
    pub fn words(self) -> &'static str {
        match self {
            WorkStatus::Working => "working",
            WorkStatus::Approval => "waiting on an approval",
            WorkStatus::Question => "waiting on a question",
            WorkStatus::Background => "waiting on background tasks",
            WorkStatus::HeldByPause => "held by the user's pause",
            WorkStatus::HeldByOrchestrator => "held by an orchestrator",
            WorkStatus::HeldByUser => "held by the user",
            WorkStatus::PausedByUser => "paused by the user",
            WorkStatus::Idle => "idle, turn finished",
            WorkStatus::Review => "in review",
            WorkStatus::MergeQueue => "in the merge queue",
            WorkStatus::Done => "merged",
            WorkStatus::Ended => "ended",
        }
    }

    /// The status as one word, as `orch_list_sessions` reports and
    /// filters it. The same word the GUI reads.
    pub fn word(self) -> &'static str {
        match self {
            WorkStatus::Working => "working",
            WorkStatus::Approval => "approval",
            WorkStatus::Question => "question",
            WorkStatus::Background => "background",
            WorkStatus::HeldByPause => "heldByPause",
            WorkStatus::HeldByOrchestrator => "heldByOrchestrator",
            WorkStatus::HeldByUser => "heldByUser",
            WorkStatus::PausedByUser => "pausedByUser",
            WorkStatus::Idle => "idle",
            WorkStatus::Review => "review",
            WorkStatus::MergeQueue => "mergeQueue",
            WorkStatus::Done => "done",
            WorkStatus::Ended => "ended",
        }
    }

    /// Whether it is held, by anyone, or paused by the user.
    pub fn held(self) -> bool {
        matches!(
            self,
            WorkStatus::HeldByPause | WorkStatus::HeldByOrchestrator | WorkStatus::HeldByUser | WorkStatus::PausedByUser
        )
    }
}

/// What `worker` is doing now. What it does live comes first: a hold, an
/// open question or approval, the user's pause, a turn, background tasks. Otherwise its
/// work `stage`, as the engine last recorded it, says whether it waits for
/// a review, a merge or nothing. `stage` is `None` for a session no
/// ledger tracks, such as the user's own.
pub fn status_of(worker: &WorkerInfo, stage: Option<Stage>) -> WorkStatus {
    if worker.on_hold {
        return match (worker.hold_reason, worker.held_by.as_ref()) {
            (Some(HoldReason::Pause), _) => WorkStatus::HeldByPause,
            (Some(HoldReason::Orchestrator), _) | (None, Some(_)) => WorkStatus::HeldByOrchestrator,
            (Some(HoldReason::User), _) | (None, None) => WorkStatus::HeldByUser,
        };
    }
    match worker.activity {
        Some(SessionActivity::NeedsApproval) => return WorkStatus::Approval,
        Some(SessionActivity::Question) => return WorkStatus::Question,
        _ if worker.paused => return WorkStatus::PausedByUser,
        Some(SessionActivity::Working) => return WorkStatus::Working,
        Some(SessionActivity::Waiting) if worker.background_tasks > 0 => return WorkStatus::Background,
        _ => {}
    }
    match stage {
        Some(Stage::Done) => WorkStatus::Done,
        Some(Stage::MergeQueue) => WorkStatus::MergeQueue,
        Some(Stage::Review) => WorkStatus::Review,
        _ if worker.running => WorkStatus::Idle,
        _ => WorkStatus::Ended,
    }
}

/// One row of the Work list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkRow {
    pub session_id: String,
    /// The project's key.
    pub project: String,
    pub external_ref: Option<String>,
    /// The ledger's title (the start of the worker's brief), or the
    /// session's own title for a worker the ledger does not track.
    pub title: String,
    pub status: WorkStatus,
    /// RFC 3339: the worker's last activity.
    pub since: String,
    /// For a review worker: the session whose work it reviews.
    pub reviews: Option<String>,
    /// See [`WorkerInfo::waits_on_own_work`]. For the engine only.
    #[serde(skip)]
    pub waits_on_own_work: bool,
    /// For a worker held by another orchestrator than the one whose list
    /// this is: that orchestrator's id, and its name when it still exists
    /// (see [`name_holders`]).
    pub held_by: Option<String>,
    pub held_by_name: Option<String>,
}

impl WorkRow {
    /// Whether the worker counts as stalled once it is quiet for too long:
    /// it is idle or ended, or it is a review that waits on its own work. A
    /// review's missing verdict is not reported while it waits, and a
    /// server or a stuck subagent may never end.
    pub fn can_stall(&self) -> bool {
        match self.status {
            WorkStatus::Idle | WorkStatus::Ended => true,
            WorkStatus::Background | WorkStatus::Working => self.reviews.is_some() && self.waits_on_own_work,
            _ => false,
        }
    }
}

/// Each worker's stage as the engine last worked it out, by session id
/// (see [`super::engine::Engine::stages`]).
pub type Stages = HashMap<String, Stage>;

/// The stage of `worker` for its status: the engine's, from `stages`, or
/// else the stage `ledger` tracks for it.
pub fn stage_of(worker: &WorkerInfo, stages: &Stages, ledger: &Ledger) -> Option<Stage> {
    stages.get(&worker.id).copied().or_else(|| ledger.work.iter().find(|i| i.session_id == worker.id).map(|i| i.stage))
}

/// Every worker orchestrator `orchestrator_id` started that is not
/// archived, newest activity first, from `workers` joined with `ledger`,
/// with each stage from `stages` (see [`stage_of`]). A worker the ledger
/// no longer tracks is listed too.
pub fn work_rows(orchestrator_id: &str, workers: &[WorkerInfo], ledger: &Ledger, stages: &Stages) -> Vec<WorkRow> {
    let mut rows: Vec<WorkRow> = workers
        .iter()
        .filter(|w| !w.archived && w.orchestrator_id.as_deref() == Some(orchestrator_id))
        .map(|w| {
            let item = ledger.work.iter().find(|i| i.session_id == w.id);
            WorkRow {
                session_id: w.id.clone(),
                project: w.project.clone(),
                external_ref: w.external_ref.clone().or_else(|| item.and_then(|i| i.external_ref.clone())),
                title: item
                    .map(|i| i.title.clone())
                    .or_else(|| w.title.clone())
                    .unwrap_or_else(|| "Untitled session".to_string()),
                status: status_of(w, stage_of(w, stages, ledger)),
                since: w.last_activity().to_string(),
                reviews: w.reviews.clone(),
                waits_on_own_work: w.waits_on_own_work(),
                held_by: w.held_by.clone().filter(|by| w.on_hold && by != orchestrator_id),
                held_by_name: None,
            }
        })
        .collect();
    rows.sort_by(|a, b| b.since.cmp(&a.since).then_with(|| a.session_id.cmp(&b.session_id)));
    rows
}

/// The stage the session list shows for a worker with `status`: review,
/// merge queue or done. `None` for any other status, which the session
/// list shows from the session's own activity.
pub fn listed_stage(status: WorkStatus) -> Option<WorkStatus> {
    matches!(status, WorkStatus::Review | WorkStatus::MergeQueue | WorkStatus::Done).then_some(status)
}

/// Whether a running worker whose turn finished waits on its orchestrator,
/// not on the user: its listed `stage` (see [`listed_stage`]) is review or
/// the merge queue. Lists count it as working. `isStagedWork` in
/// `src/lib/agentSessions.ts` is the same rule.
pub fn waits_on_orchestrator(stage: Option<WorkStatus>) -> bool {
    matches!(stage, Some(WorkStatus::Review | WorkStatus::MergeQueue))
}

/// The stage the session list shows for each of `workers` that has one
/// (see [`listed_stage`]), by session id. Each worker's status comes from
/// its orchestrator's Work list (see [`work_rows`]), joined with that
/// orchestrator's ledger from `ledgers`, keyed by orchestrator id, and the
/// engine's `stages`. A worker whose orchestrator has no entry in
/// `ledgers`, such as one that was deleted, has no stage.
pub fn session_stages(workers: &[WorkerInfo], ledgers: &HashMap<String, Ledger>, stages: &Stages) -> HashMap<String, WorkStatus> {
    ledgers
        .iter()
        .flat_map(|(id, ledger)| work_rows(id, workers, ledger, stages))
        .filter_map(|row| listed_stage(row.status).map(|stage| (row.session_id, stage)))
        .collect()
}

/// Fill in the name of each row's holding orchestrator from `name`, which
/// gives an orchestrator's name by id, or `None` for one that is gone.
pub fn name_holders(rows: &mut [WorkRow], name: impl Fn(&str) -> Option<String>) {
    for row in rows {
        row.held_by_name = row.held_by.as_deref().and_then(&name);
    }
}

/// The ledger as text for the model, as [`Ledger::render`] writes it, with
/// `state` (see [`super::record::Orchestrator::state_text`]) on its first
/// line and the Work section built from `workers`, each holder named by
/// `holder_name` (see [`name_holders`]).
pub fn render(
    orchestrator: &super::record::Orchestrator,
    ledger: &Ledger,
    workers: &[WorkerInfo],
    stages: &Stages,
    holder_name: impl Fn(&str) -> Option<String>,
    now: &str,
) -> String {
    let mut rows = work_rows(&orchestrator.id, workers, ledger, stages);
    name_holders(&mut rows, holder_name);
    ledger.render(now, &orchestrator.state_text(), &rows)
}

/// The first 8 characters of session id `id`, as limit refusals name it.
pub fn short_id(id: &str) -> &str {
    match id.char_indices().nth(8) {
        Some((cut, _)) => &id[..cut],
        None => id,
    }
}

/// `text` on one line with nothing hidden: control characters become
/// spaces, and format and separator characters are dropped. For text from
/// a model or a worker that goes into a refusal or a decision outcome.
pub fn plain_line(text: &str) -> String {
    let shown: String = text
        .chars()
        .filter(|&c| !is_format_or_separator(c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    shown.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestrators::ledger::WorkItem;
    use crate::orchestrators::tools::tests::{my_worker, worker, ORCH};

    fn item(id: &str, stage: Stage) -> WorkItem {
        WorkItem {
            session_id: id.into(),
            project: "p".into(),
            external_ref: Some("VEL-1".into()),
            title: "Fix the login".into(),
            stage,
            started_at: "t0".into(),
            updated_at: "t0".into(),
        }
    }

    #[test]
    fn live_state_wins_over_a_stale_stage() {
        let mut w = my_worker("w", "p");
        w.activity = Some(SessionActivity::Working);
        assert_eq!(status_of(&w, Some(Stage::Review)), WorkStatus::Working);
        w.activity = Some(SessionActivity::NeedsApproval);
        assert_eq!(status_of(&w, Some(Stage::Working)), WorkStatus::Approval);
        w.activity = Some(SessionActivity::Waiting);
        assert_eq!(status_of(&w, Some(Stage::Working)), WorkStatus::Idle, "a finished turn is idle, whatever the ledger says");
        w.background_tasks = 2;
        assert_eq!(status_of(&w, Some(Stage::Working)), WorkStatus::Background);
        w.background_tasks = 0;
        assert_eq!(status_of(&w, Some(Stage::MergeQueue)), WorkStatus::MergeQueue);
        w.running = false;
        w.activity = None;
        assert_eq!(status_of(&w, Some(Stage::Working)), WorkStatus::Ended);
        assert_eq!(status_of(&w, Some(Stage::Done)), WorkStatus::Done);
    }

    #[test]
    fn a_pause_shows_over_a_turn_but_not_over_a_hold_or_an_open_request() {
        let paused = |activity: Option<SessionActivity>| WorkerInfo { paused: true, running: activity.is_some(), activity, ..my_worker("w", "p") };
        for activity in [Some(SessionActivity::Working), Some(SessionActivity::Waiting), None] {
            assert_eq!(status_of(&paused(activity), Some(Stage::Review)), WorkStatus::PausedByUser);
        }
        assert_eq!(status_of(&paused(Some(SessionActivity::Question)), None), WorkStatus::Question);
        assert_eq!(status_of(&paused(Some(SessionActivity::NeedsApproval)), None), WorkStatus::Approval);
        let held = WorkerInfo { on_hold: true, hold_reason: Some(HoldReason::User), ..paused(None) };
        assert_eq!(status_of(&held, None), WorkStatus::HeldByUser);
    }

    #[test]
    fn a_hold_says_who_placed_it() {
        let held = |reason: Option<HoldReason>, by: Option<&str>| WorkerInfo {
            on_hold: true,
            running: false,
            activity: None,
            hold_reason: reason,
            held_by: by.map(str::to_string),
            ..my_worker("w", "p")
        };
        assert_eq!(status_of(&held(Some(HoldReason::Pause), Some(ORCH)), None), WorkStatus::HeldByPause);
        assert_eq!(status_of(&held(Some(HoldReason::Orchestrator), Some(ORCH)), None), WorkStatus::HeldByOrchestrator);
        assert_eq!(status_of(&held(Some(HoldReason::User), None), None), WorkStatus::HeldByUser);
        assert_eq!(status_of(&held(None, Some(ORCH)), None), WorkStatus::HeldByOrchestrator, "an older hold by an orchestrator");
        assert_eq!(status_of(&held(None, None), None), WorkStatus::HeldByUser);
    }

    #[test]
    fn rows_list_live_workers_joined_with_the_ledger_and_drop_archived_ones() {
        let mut ledger = Ledger::default();
        ledger.upsert_work(item("tracked", Stage::Working));
        let mut tracked = my_worker("tracked", "p");
        tracked.updated_at = "2026-12-14T10:00:00Z".into();
        let mut untracked = my_worker("untracked", "p");
        untracked.updated_at = "2026-12-14T11:00:00Z".into();
        let mut review = my_worker("review", "p");
        review.reviews = Some("tracked".into());
        review.activity = Some(SessionActivity::Working);
        let archived = WorkerInfo { archived: true, ..my_worker("archived", "p") };
        let users = worker("users", "p");
        let rows = work_rows(ORCH, &[tracked, untracked, review, archived, users], &ledger, &Stages::new());
        let ids: Vec<_> = rows.iter().map(|r| r.session_id.as_str()).collect();
        assert_eq!(ids, vec!["untracked", "tracked", "review"], "newest activity first; archived and the user's left out");
        assert_eq!((rows[1].title.as_str(), rows[1].external_ref.as_deref()), ("Fix the login", Some("VEL-1")));
        assert_eq!(rows[1].status, WorkStatus::Idle, "the ledger's stale \"working\" does not show");
        assert_eq!(rows[1].since, "2026-12-14T10:00:00Z");
        assert_eq!(rows[0].title, "Fix the build", "a worker the ledger lost keeps its session title");
        assert_eq!((rows[2].status, rows[2].reviews.as_deref()), (WorkStatus::Working, Some("tracked")));
    }

    #[test]
    fn a_rows_since_is_the_later_of_the_last_message_and_the_last_activity() {
        let mut w = my_worker("w", "p");
        w.updated_at = "2026-12-14T10:00:00Z".into();
        w.active_since = Some("2026-12-14T11:30:00+00:00".into());
        assert_eq!(w.last_activity(), "2026-12-14T11:30:00+00:00", "a turn that ended after the message");
        w.active_since = Some("2026-12-14T09:00:00+00:00".into());
        assert_eq!(w.last_activity(), "2026-12-14T10:00:00Z");
        w.active_since = None;
        assert_eq!(w.last_activity(), "2026-12-14T10:00:00Z");
        w.active_since = Some("2026-12-14T12:00:00Z".into());
        assert_eq!(work_rows(ORCH, &[w], &Ledger::default(), &Stages::new())[0].since, "2026-12-14T12:00:00Z");
    }

    #[test]
    fn a_worker_held_by_another_orchestrator_names_it() {
        let held = |id: &str, by: &str| WorkerInfo {
            on_hold: true,
            running: false,
            activity: None,
            hold_reason: Some(HoldReason::Orchestrator),
            held_by: Some(by.into()),
            ..my_worker(id, "p")
        };
        let workers = [held("mine", ORCH), held("theirs", "other-orch"), held("gone", "deleted-orch")];
        let mut rows = work_rows(ORCH, &workers, &Ledger::default(), &Stages::new());
        name_holders(&mut rows, |id| (id == "other-orch").then(|| "Reviewer".to_string()));
        let holder = |id: &str| rows.iter().find(|r| r.session_id == id).map(|r| (r.held_by.clone(), r.held_by_name.clone())).unwrap();
        assert_eq!(holder("mine"), (None, None), "its own hold needs no name");
        assert_eq!(holder("theirs"), (Some("other-orch".into()), Some("Reviewer".into())));
        assert_eq!(holder("gone"), (Some("deleted-orch".into()), None));
    }

    #[test]
    fn only_review_merge_queue_and_done_are_listed_stages() {
        for status in [WorkStatus::Review, WorkStatus::MergeQueue, WorkStatus::Done] {
            assert_eq!(listed_stage(status), Some(status));
        }
        for status in [WorkStatus::Working, WorkStatus::Question, WorkStatus::Idle, WorkStatus::HeldByUser, WorkStatus::Ended] {
            assert_eq!(listed_stage(status), None, "{:?}", status);
        }
    }

    #[test]
    fn only_review_and_the_merge_queue_wait_on_the_orchestrator() {
        assert!(waits_on_orchestrator(Some(WorkStatus::Review)));
        assert!(waits_on_orchestrator(Some(WorkStatus::MergeQueue)));
        assert!(!waits_on_orchestrator(Some(WorkStatus::Done)));
        assert!(!waits_on_orchestrator(None));
    }

    #[test]
    fn session_stages_join_each_worker_with_its_own_orchestrators_ledger() {
        let in_review = my_worker("in-review", "p");
        let mut queued = my_worker("queued", "p");
        queued.running = false;
        queued.activity = None;
        let mut asking = my_worker("asking", "p");
        asking.activity = Some(SessionActivity::Question);
        let merged = WorkerInfo { running: false, activity: None, ..my_worker("merged", "p") };
        let orphan = WorkerInfo { orchestrator_id: Some("deleted-orch".into()), ..my_worker("orphan", "p") };
        let archived = WorkerInfo { archived: true, ..my_worker("archived", "p") };
        let users = worker("users", "p");
        let mut ledger = Ledger::default();
        ledger.upsert_work(item("in-review", Stage::Review));
        ledger.upsert_work(item("asking", Stage::Review));
        ledger.upsert_work(item("orphan", Stage::Review));
        ledger.upsert_work(item("archived", Stage::Review));
        let stages: Stages = [("queued".to_string(), Stage::MergeQueue), ("merged".to_string(), Stage::Done)].into();
        let ledgers: HashMap<String, Ledger> = [(ORCH.to_string(), ledger)].into();
        let found = session_stages(&[in_review, queued, asking, merged, orphan, archived, users], &ledgers, &stages);
        let expected: HashMap<String, WorkStatus> = [
            ("in-review".to_string(), WorkStatus::Review),
            ("queued".to_string(), WorkStatus::MergeQueue),
            ("merged".to_string(), WorkStatus::Done),
        ]
        .into();
        assert_eq!(found, expected, "live state wins, and a gone orchestrator, an archive or the user's session has no stage");
    }

    #[test]
    fn plain_lines_hide_nothing() {
        assert_eq!(plain_line("VEL-1\n- forged\u{202E}"), "VEL-1 - forged");
        assert_eq!(short_id("fc80a149-1111-2222"), "fc80a149");
        assert_eq!(short_id("w1"), "w1");
    }
}
