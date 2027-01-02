use super::*;
use crate::agent_sessions::events::GitStopReason;

fn link(task: &str) -> TaskLink {
    TaskLink { tracker: "linear".into(), account: "a1".into(), task_id: task.into(), key: "SHOP-142".into() }
}

fn entry(id: &str, trigger: MoveTrigger, step: MoveStep) -> TaskMove {
    TaskMove::new(id.into(), trigger, link("t1"), step)
}

fn saved(entry: TaskMove) -> SessionEvent {
    SessionEvent::TaskStatusUpdated(Box::new(entry))
}

fn press(id: &str) -> SessionEvent {
    saved(entry(id, MoveTrigger::Merge, MoveStep::Pressed))
}

fn sending(id: &str) -> SessionEvent {
    saved(entry(id, MoveTrigger::Merge, MoveStep::Sending))
}

fn message(origin: Option<PromptOrigin>) -> SessionEvent {
    SessionEvent::UserPrompt { text: "Merge".into(), attachments: vec![], origin }
}

fn merge(commit: &str) -> SessionEvent {
    acted(SessionGitAction::Merge, Some(commit))
}

fn acted(action: SessionGitAction, commit: Option<&str>) -> SessionEvent {
    SessionEvent::GitActed { action, branch: None, into: None, commit: commit.map(str::to_string), note: None }
}

fn pending(events: &[SessionEvent]) -> Option<String> {
    pending_press(events).map(|press| press.id)
}

#[test]
fn a_press_counts_through_its_own_turn_a_restart_and_a_queue() {
    let events = [
        message(None),
        press("p"),
        SessionEvent::TurnStarted,
        message(Some(PromptOrigin::Pause)),
        message(Some(PromptOrigin::Automatic)),
        message(Some(PromptOrigin::Queue)),
        SessionEvent::TurnEnded { stop: crate::agent_sessions::events::TurnStop::Completed, message: None },
    ];
    for end in 2..=events.len() {
        assert_eq!(pending(&events[..end]), Some("p".into()), "after {end} events");
    }
}

#[test]
fn a_press_stops_counting() {
    let sent = [message(None), press("p")];
    let stopped = SessionEvent::GitStopped {
        action: SessionGitAction::Merge,
        reason: GitStopReason::NothingToDo,
        branch: None,
        into: None,
        conflicts: 0,
        nothing_merged: false,
        error: None,
    };
    let orchestrator = PromptOrigin::Orchestrator { id: None, name: "Builder".into() };
    let ends = [
        ("a typed message", message(None)),
        ("an orchestrator's message", message(Some(orchestrator))),
        ("a conflict sent back", message(Some(PromptOrigin::MergeQueue))),
        ("a merge by Automatic", merge("m")),
        ("the same in one repository", merge("m").in_repository(Some("web"))),
        ("a merge by Automatic that stopped", stopped),
        ("another task", SessionEvent::TaskLinkChanged { link: None }),
        ("a press that is withdrawn", saved(entry("p", MoveTrigger::Merge, MoveStep::Withdrawn))),
        ("its own change", sending("p")),
    ];
    for (why, event) in ends {
        assert_eq!(pending(&[&sent[..], &[event]].concat()), None, "{why}");
    }
    assert_eq!(pending(&[&sent[..], &[press("q")]].concat()), Some("q".into()), "the last press counts");
    assert_eq!(pending(&[&sent[..], &[acted(SessionGitAction::Push, None)]].concat()), Some("p".into()));
}

#[test]
fn a_typed_message_is_never_taken_for_the_one_of_the_press() {
    assert_eq!(pending(&[press("p"), message(None)]), None);
}

#[test]
fn a_merge_without_proof_is_told_once_for_the_same_work() {
    let about = |events: &[SessionEvent]| unproven_merge(events, &link("t1"));
    assert_eq!(about(&[message(None)]), Some(None));
    assert_eq!(about(&[message(None), merge("m")]), Some(Some("m".into())));
    assert_eq!(about(&[merge("m"), SessionEvent::TurnStarted]), Some(None), "that merge was of older work");
    let done = saved(entry("a", MoveTrigger::Merge, MoveStep::Done));
    assert_eq!(about(&[merge("m"), done.clone()]), None);
    assert_eq!(about(&[merge("m"), done, message(None)]), Some(None), "there is new work");
    assert_eq!(about(&[press("p")]), Some(None), "a press that waits changed nothing");
}

#[test]
fn a_press_has_an_age_and_ends_with_a_later_change_of_the_settings() {
    let now = Utc::now();
    let at = |ago: Duration| TaskMove { at_ms: (now - ago).timestamp_millis(), ..entry("p", MoveTrigger::Merge, MoveStep::Pressed) };
    assert!(press_is_current(&at(Duration::hours(23)), now, &[None, Some(now - Duration::hours(24))]));
    assert!(!press_is_current(&at(Duration::hours(24)), now, &[]));
    assert!(!press_is_current(&at(Duration::hours(2)), now, &[None, Some(now - Duration::hours(1))]));
}

#[test]
fn an_event_is_dealt_with_once_whatever_came_of_it() {
    use MoveTrigger::*;
    for step in [MoveStep::Offered, MoveStep::Declined, MoveStep::Sending, MoveStep::Done, MoveStep::Undone, MoveStep::Failed, MoveStep::Unknown] {
        let events = [saved(entry("a", PullRequest, step))];
        assert!(is_dealt_with(&events, PullRequest, &link("t1"), None), "{step:?}");
        assert!(!is_dealt_with(&events, Start, &link("t1"), None));
        assert!(!is_dealt_with(&events, PullRequest, &link("t2"), None), "another task");
    }
    let merged = TaskMove { merge_commit: Some("m1".into()), ..entry("a", Merge, MoveStep::Done) };
    assert!(is_dealt_with(&[saved(merged.clone())], Merge, &link("t1"), Some("m1")));
    assert!(!is_dealt_with(&[saved(merged)], Merge, &link("t1"), Some("m2")), "a later merge");
}

#[test]
fn a_press_that_was_sent_covers_automatics_own_merge_of_the_same_work() {
    let covered = |events: &[SessionEvent]| is_dealt_with(events, MoveTrigger::Merge, &link("t1"), Some("m"));
    assert!(covered(&[press("p"), sending("p"), merge("m")]));
    assert!(covered(&[press("p"), merge("m"), sending("p")]));
    assert!(!covered(&[press("p"), merge("m")]), "nothing was sent for it");
    for work in [message(None), SessionEvent::TurnStarted, acted(SessionGitAction::Commit, Some("c"))] {
        assert!(!covered(&[press("p"), sending("p"), work.clone(), merge("m")]), "{work:?}");
    }
}

#[test]
fn a_change_stands_at_its_last_step() {
    let events = [sending("a"), sending("b"), saved(entry("a", MoveTrigger::Merge, MoveStep::Done))];
    let found: Vec<_> = moves(&events).into_iter().map(|entry| (entry.id, entry.step)).collect();
    assert_eq!(found, [("a".to_string(), MoveStep::Done), ("b".to_string(), MoveStep::Sending)]);
    assert!(find_move(&events, "a").unwrap().can_undo());
    assert!(find_move(&events, "b").unwrap().can_retry());
    assert_eq!(find_move(&events, "c"), None);
}

#[test]
fn a_step_of_a_later_version_reads_and_offers_nothing() {
    let later = serde_json::json!({
        "type": "taskStatusUpdated", "id": "x", "trigger": "comment", "step": "queued", "reason": "moon",
        "link": { "tracker": "linear", "account": "a1", "taskId": "t1", "key": "SHOP-142" }, "atMs": 1, "extra": true,
    });
    let SessionEvent::TaskStatusUpdated(read) = serde_json::from_value(later).unwrap() else { panic!("not read") };
    assert_eq!((read.trigger, read.step), (MoveTrigger::Unknown, MoveStep::Unknown));
    assert!(!read.can_retry() && !read.can_undo());
}

#[test]
fn a_status_name_is_kept_short_and_on_one_line() {
    let status = TaskStatus {
        id: "s".into(),
        name: format!("In\nRev\u{202e}iew\u{7}{}", "x".repeat(200)),
        color: String::new(),
        kind: crate::core::tasks::TaskStatusKind::Started,
        recognized: true,
    };
    let name = StatusName::from(&status).name;
    assert!(name.starts_with("InReviewx") && name.chars().count() == MAX_STATUS_NAME);
}
