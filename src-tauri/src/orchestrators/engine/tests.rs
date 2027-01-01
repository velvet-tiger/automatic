use super::*;
use crate::agent_sessions::events::SessionEvent;
use crate::agent_sessions::mode::PermissionMode;
use crate::orchestrators::control::WorkPlace;
use crate::orchestrators::record::{OrchestratorDraft, Policy, Preset, Scope};
use crate::orchestrators::repo::tests::{commit, git, repo_with_worktree};
use crate::orchestrators::tools::tests::{fixture_with, my_worker, worker, FakeControl, Fixture, ORCH};

const AUTHOR: &str = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";
const REVIEWER: &str = "7b1c0f2e-9a4d-4c3e-8f21-5d6e7a8b9c0d";
const OTHER_ORCH: &str = "5a5a5a5a-1111-4222-8333-444455556666";

fn git_missing() -> bool {
    crate::core::git_guard::git_install().is_none()
}

fn engine(f: &Fixture) -> Engine {
    Engine::new(f.control.clone(), f.records.clone(), f.ledgers.clone(), WorkStore::at(f._dir.path().join("work")), Arc::new(|_: &str| {}))
}

/// An engine whose change notices land in the returned list.
fn engine_heard(f: &Fixture) -> (Engine, Arc<Mutex<Vec<String>>>) {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&heard);
    let on_change = Arc::new(move |id: &str| sink.lock().unwrap().push(id.to_string()));
    (Engine::new(f.control.clone(), f.records.clone(), f.ledgers.clone(), WorkStore::at(f._dir.path().join("work")), on_change), heard)
}

fn place(main: &Path, wt: &Path, readiness: Readiness) -> WorkPlace {
    WorkPlace { worktree: wt.to_path_buf(), branch: Some("work".into()), main_checkout: main.to_path_buf(), target: Some("main".into()), readiness }
}

fn fake_place(readiness: Readiness) -> WorkPlace {
    place(Path::new("/m"), Path::new("/w"), readiness)
}

fn reply(text: &str) -> Vec<SessionEvent> {
    vec![SessionEvent::TurnStarted, SessionEvent::MessageChunk { text: text.into(), subagent_id: None }]
}

fn approved(head: &str) -> Review {
    Review { verdict: Verdict::Approved, head: head.into(), reviewer: REVIEWER.into(), at: "t".into() }
}

fn passed(head: &str) -> Checks {
    Checks { passed: true, head: head.into(), summary: "".into(), at: "t".into() }
}

/// An author worker and a review worker the engine started for it at `h1`.
fn review_fixture() -> (Fixture, Engine) {
    let f = fixture_with(FakeControl::with_projects(&["p"]), Preset::Reviewer);
    f.control.workers.lock().unwrap().push(my_worker(AUTHOR, "p"));
    let mut reviewer = my_worker(REVIEWER, "p");
    reviewer.reviews = Some(AUTHOR.into());
    f.control.workers.lock().unwrap().push(reviewer);
    f.control.places.lock().unwrap().insert(AUTHOR.into(), fake_place(Readiness::Ready { head: "h1".into() }));
    let engine = engine(&f);
    engine.expect_review(AUTHOR, REVIEWER, "h1").unwrap();
    (f, engine)
}

#[test]
fn a_verdict_counts_only_from_the_reviewer_started_for_that_head() {
    let (f, engine) = review_fixture();
    let moved = engine.after_turn(AUTHOR, TurnStop::Completed).unwrap();
    assert_eq!(moved.moves[0].stage, Stage::Review, "a turn ended with the branch ready");
    assert!(engine.after_turn(AUTHOR, TurnStop::Completed).unwrap().moves.is_empty(), "no move when nothing changed");

    f.control.transcripts.lock().unwrap().insert(REVIEWER.into(), reply("Add a test.\nVERDICT: changes_requested"));
    let outcome = engine.after_turn(REVIEWER, TurnStop::Completed).unwrap();
    assert_eq!(outcome.moves[0].stage, Stage::Waiting);
    assert_eq!(outcome.messages[0].session_id, AUTHOR);
    assert_eq!(outcome.messages[0].orchestrator_id, ORCH, "sent as the author's own orchestrator");
    assert!(outcome.messages[0].text.contains("```worker-data (review findings)\nAdd a test."), "{}", outcome.messages[0].text);
    assert_eq!(outcome.messages[0].origin, MessageOrigin::Engine, "the engine wrote it");
    assert!(engine.work.read(AUTHOR).unwrap().pending_review.is_none(), "one verdict per review");

    // A second verdict from the same reviewer, with no review pending, is ignored.
    f.control.transcripts.lock().unwrap().insert(REVIEWER.into(), reply("VERDICT: approved"));
    engine.after_turn(REVIEWER, TurnStop::Completed).unwrap();
    assert_eq!(engine.work.read(AUTHOR).unwrap().review.unwrap().verdict, Verdict::ChangesRequested);
}

#[test]
fn a_verdict_for_code_that_moved_is_set_aside_and_a_new_review_asked_for() {
    let (f, engine) = review_fixture();
    f.control.places.lock().unwrap().insert(AUTHOR.into(), fake_place(Readiness::Ready { head: "h2".into() }));
    f.control.transcripts.lock().unwrap().insert(REVIEWER.into(), reply("VERDICT: approved"));
    let outcome = engine.after_turn(REVIEWER, TurnStop::Completed).unwrap();
    assert!(engine.work.read(AUTHOR).unwrap().review.is_none());
    assert!(outcome.moves.iter().any(|m| m.session_id == AUTHOR && m.stage == Stage::Review), "the reviewer is woken again");
    assert!(f.ledgers.read(ORCH).unwrap().approvals.iter().any(|a| a.summary.contains("changed during its review")));
}

#[test]
fn a_verdict_for_work_no_longer_ready_is_kept_in_needs_you() {
    let (f, engine) = review_fixture();
    f.control.places.lock().unwrap().insert(AUTHOR.into(), fake_place(Readiness::NotReady));
    f.control.transcripts.lock().unwrap().insert(REVIEWER.into(), reply("VERDICT: approved"));
    engine.after_turn(REVIEWER, TurnStop::Completed).unwrap();
    let ledger = f.ledgers.read(ORCH).unwrap();
    assert!(ledger.approvals.iter().any(|a| a.summary.contains("no longer ready")));
    assert!(ledger.decisions.iter().any(|d| d.outcome.contains("not recorded")));
}

#[test]
fn a_cancelled_or_failed_review_turn_records_no_verdict() {
    let (f, engine) = review_fixture();
    f.control.transcripts.lock().unwrap().insert(REVIEWER.into(), reply("VERDICT: approved"));
    for stop in [TurnStop::Cancelled, TurnStop::Failed] {
        engine.after_turn(REVIEWER, stop).unwrap();
        assert!(engine.work.read(AUTHOR).unwrap().review.is_none());
    }
    engine.after_turn(REVIEWER, TurnStop::Completed).unwrap();
    assert!(engine.work.read(AUTHOR).unwrap().approved("h1"));
}

#[test]
fn the_engine_writes_every_stage_into_the_ledger() {
    let (f, engine) = review_fixture();
    f.ledgers
        .update(ORCH, |l| {
            l.upsert_work(crate::orchestrators::ledger::WorkItem {
                session_id: AUTHOR.into(),
                project: "p".into(),
                external_ref: None,
                title: "x".into(),
                stage: Stage::Working,
                started_at: "t".into(),
                updated_at: "t".into(),
            });
            Ok(())
        })
        .unwrap();
    engine.refresh(AUTHOR, &mut Outcome::default()).unwrap();
    assert_eq!(f.ledgers.read(ORCH).unwrap().work[0].stage, Stage::Review);
    f.control.workers.lock().unwrap()[0].activity = Some(SessionActivity::Question);
    engine.refresh(AUTHOR, &mut Outcome::default()).unwrap();
    assert_eq!(f.ledgers.read(ORCH).unwrap().work[0].stage, Stage::Question);
    f.control.workers.lock().unwrap()[0].activity = None;
    f.control.workers.lock().unwrap()[0].running = false;
    f.control.places.lock().unwrap().insert(AUTHOR.into(), fake_place(Readiness::NotReady));
    engine.refresh(AUTHOR, &mut Outcome::default()).unwrap();
    assert_eq!(f.ledgers.read(ORCH).unwrap().work[0].stage, Stage::Ended);
}

#[test]
fn a_review_the_user_paused_is_still_pending_and_asks_nothing_of_the_user() {
    let (f, engine) = review_fixture();
    let decisions = f.ledgers.read(ORCH).unwrap().decisions.len();
    f.control.workers.lock().unwrap().iter_mut().find(|w| w.id == REVIEWER).unwrap().paused = true;
    f.control.transcripts.lock().unwrap().insert(REVIEWER.into(), reply("I stopped after two files."));
    engine.after_turn(REVIEWER, TurnStop::Completed).unwrap();
    let ledger = f.ledgers.read(ORCH).unwrap();
    assert_eq!(ledger.decisions.len(), decisions, "no missing verdict is recorded: {:?}", ledger.decisions);
    assert!(ledger.approvals.is_empty());
    assert!(engine.work.read(AUTHOR).unwrap().pending_review.is_some());

    f.control.workers.lock().unwrap().iter_mut().find(|w| w.id == REVIEWER).unwrap().paused = false;
    f.control.transcripts.lock().unwrap().insert(REVIEWER.into(), reply("VERDICT: approved"));
    engine.after_turn(REVIEWER, TurnStop::Completed).unwrap();
    assert!(engine.work.read(AUTHOR).unwrap().pending_review.is_none(), "the verdict counts after the restart");
}

/// Set what the review worker of a [`review_fixture`] is doing.
fn set_reviewer(f: &Fixture, activity: SessionActivity, background_tasks: usize) {
    let mut workers = f.control.workers.lock().unwrap();
    let reviewer = workers.iter_mut().find(|w| w.id == REVIEWER).unwrap();
    reviewer.activity = Some(activity);
    reviewer.background_tasks = background_tasks;
}

#[test]
fn a_review_still_waiting_on_its_own_work_asks_nothing_of_the_user() {
    // A test run in the background, then a subagent or a turn that has
    // already started again: the reviewer goes on by itself.
    for (activity, tasks) in [(SessionActivity::Waiting, 1), (SessionActivity::Working, 0)] {
        let (f, engine) = review_fixture();
        set_reviewer(&f, activity, tasks);
        f.control.transcripts.lock().unwrap().insert(REVIEWER.into(), reply("Both runs are going. I'll read the results when they finish."));
        engine.after_turn(REVIEWER, TurnStop::Completed).unwrap();
        let ledger = f.ledgers.read(ORCH).unwrap();
        assert!(ledger.approvals.is_empty(), "{:?} with {} tasks: {:?}", activity, tasks, ledger.approvals);
        assert!(!ledger.decisions.iter().any(|d| d.outcome == "no verdict line"));

        set_reviewer(&f, SessionActivity::Waiting, 0);
        f.control.transcripts.lock().unwrap().insert(REVIEWER.into(), reply("All pass.\nVERDICT: approved"));
        engine.after_turn(REVIEWER, TurnStop::Completed).unwrap();
        assert!(engine.work.read(AUTHOR).unwrap().approved("h1"), "the later turn's verdict counts");
    }
}

#[test]
fn a_verdict_clears_the_notice_that_it_was_missing() {
    let (f, engine) = review_fixture();
    f.control.transcripts.lock().unwrap().insert(REVIEWER.into(), reply("I am done."));
    engine.after_turn(REVIEWER, TurnStop::Completed).unwrap();
    let approvals = f.ledgers.read(ORCH).unwrap().approvals;
    assert_eq!(approvals.len(), 1);
    assert_eq!(approvals[0].summary, "A review ended without a verdict line", "a review with nothing left to do still asks");

    f.control.transcripts.lock().unwrap().insert(REVIEWER.into(), reply("VERDICT: changes_requested"));
    engine.after_turn(REVIEWER, TurnStop::Completed).unwrap();
    assert!(f.ledgers.read(ORCH).unwrap().approvals.is_empty(), "nothing is left for the user to do");
}

#[test]
fn a_new_review_or_a_merge_clears_the_notice_from_every_orchestrator() {
    let (f, engine) = review_fixture();
    let mut other = f.records.load(ORCH).unwrap();
    other.id = OTHER_ORCH.into();
    f.records.insert(&other).unwrap();
    let ask = || {
        for id in [ORCH, OTHER_ORCH] {
            f.ledgers.update(id, |l| Ok(l.upsert_approval(&review_need(AUTHOR), "s", None, Some(AUTHOR), &[], "t"))).unwrap();
        }
    };
    let left = || [ORCH, OTHER_ORCH].map(|id| f.ledgers.read(id).unwrap().approvals.len());
    ask();
    engine.expect_review(AUTHOR, REVIEWER, "h1").unwrap();
    assert_eq!(left(), [0, 0], "a new review");
    ask();
    f.control.places.lock().unwrap().insert(AUTHOR.into(), fake_place(Readiness::Merged));
    engine.refresh(AUTHOR, &mut Outcome::default()).unwrap();
    assert_eq!(left(), [0, 0], "a merge");
}

#[test]
fn every_ledger_write_by_the_engine_tells_the_open_view() {
    let (f, _) = review_fixture();
    let (engine, heard) = engine_heard(&f);
    engine.expect_review(AUTHOR, REVIEWER, "h1").unwrap();
    f.ledgers
        .update(ORCH, |l| {
            l.upsert_work(crate::orchestrators::ledger::WorkItem {
                session_id: AUTHOR.into(),
                project: "p".into(),
                external_ref: None,
                title: "x".into(),
                stage: Stage::Working,
                started_at: "t".into(),
                updated_at: "t".into(),
            });
            Ok(())
        })
        .unwrap();
    engine.refresh(AUTHOR, &mut Outcome::default()).unwrap();
    assert_eq!(*heard.lock().unwrap(), vec![ORCH.to_string()], "a stage write");
    heard.lock().unwrap().clear();
    f.control.places.lock().unwrap().insert(AUTHOR.into(), fake_place(Readiness::NotReady));
    f.control.transcripts.lock().unwrap().insert(REVIEWER.into(), reply("VERDICT: approved"));
    engine.after_turn(REVIEWER, TurnStop::Completed).unwrap();
    assert!(heard.lock().unwrap().contains(&ORCH.to_string()), "a Needs you note");
    heard.lock().unwrap().clear();
    let mut o = f.records.load(ORCH).unwrap();
    o.check_commands.insert("p".into(), "make".into());
    engine.request_checks(&o, &the_worker(&f, AUTHOR)).unwrap();
    assert_eq!(*heard.lock().unwrap(), vec![ORCH.to_string()], "a check request");
}

#[test]
fn a_stage_move_tells_the_workers_orchestrator_once_even_when_its_ledger_lost_the_work() {
    let f = fixture_with(FakeControl::with_projects(&["p"]), Preset::Dispatcher);
    f.control.workers.lock().unwrap().push(my_worker(AUTHOR, "p"));
    f.control.places.lock().unwrap().insert(AUTHOR.into(), fake_place(Readiness::Ready { head: "h1".into() }));
    let (engine, heard) = engine_heard(&f);
    let mut outcome = Outcome::default();
    engine.refresh(AUTHOR, &mut outcome).unwrap();
    assert_eq!(outcome.moves.len(), 1, "the work moved to review");
    assert!(f.ledgers.read(ORCH).unwrap().work.is_empty(), "no ledger tracks it");
    assert_eq!(*heard.lock().unwrap(), vec![ORCH.to_string()]);
    heard.lock().unwrap().clear();
    engine.refresh(AUTHOR, &mut Outcome::default()).unwrap();
    assert!(heard.lock().unwrap().is_empty(), "no move, nothing to hear");
}

#[test]
fn refresh_works_the_stage_out_from_the_state_under_the_lock() {
    let (_f, engine) = review_fixture();
    // A state written between reads is the one refresh uses.
    engine.work.update(AUTHOR, |s| {
        s.review = Some(approved("h1"));
        s.checks = Some(passed("h1"));
    })
    .unwrap();
    let mut outcome = Outcome::default();
    engine.refresh(AUTHOR, &mut outcome).unwrap();
    assert_eq!(outcome.moves[0].stage, Stage::MergeQueue);
    assert_eq!(engine.work.read(AUTHOR).unwrap().stage, Some(Stage::MergeQueue));
}

#[test]
fn concurrent_refreshes_leave_the_ledger_matching_the_work_state() {
    let (f, engine) = review_fixture();
    f.ledgers
        .update(ORCH, |l| {
            l.upsert_work(crate::orchestrators::ledger::WorkItem {
                session_id: AUTHOR.into(),
                project: "p".into(),
                external_ref: None,
                title: "x".into(),
                stage: Stage::Working,
                started_at: "t".into(),
                updated_at: "t".into(),
            });
            Ok(())
        })
        .unwrap();
    let engine = Arc::new(engine);
    for round in 0..20 {
        let activity = if round % 2 == 0 { SessionActivity::Working } else { SessionActivity::Waiting };
        let threads: Vec<_> = (0..4)
            .map(|n| {
                let engine = Arc::clone(&engine);
                let control = f.control.clone();
                std::thread::spawn(move || {
                    if n == 2 {
                        control.workers.lock().unwrap()[0].activity = Some(activity);
                    }
                    engine.refresh(AUTHOR, &mut Outcome::default()).unwrap();
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        // One last refresh sees the settled activity; the ledger must agree.
        engine.refresh(AUTHOR, &mut Outcome::default()).unwrap();
        let stage = engine.work.read(AUTHOR).unwrap().stage.unwrap();
        assert_eq!(f.ledgers.read(ORCH).unwrap().work[0].stage, stage, "round {}", round);
    }
}

#[test]
fn repositories_get_one_lock_each() {
    let a = repo_lock(Path::new("/tmp/one"));
    let b = repo_lock(Path::new("/tmp/one"));
    let c = repo_lock(Path::new("/tmp/two"));
    assert!(Arc::ptr_eq(&a, &b));
    assert!(!Arc::ptr_eq(&a, &c));
}

/// A merge queue over a real repository: the author worker is on branch
/// `work` in a worktree beside the main checkout, approved and checked.
fn queue_with_repo() -> (Fixture, Engine, tempfile::TempDir, PathBuf, PathBuf) {
    let f = fixture_with(FakeControl::with_projects(&["p"]), Preset::MergeQueue);
    let mut o = f.records.load(ORCH).unwrap();
    o.check_commands.insert("p".into(), "true".into());
    f.records.save(&o).unwrap();
    let (tmp, main, wt) = repo_with_worktree();
    commit(&wt, "b.txt", "work\n");
    let head = git(&wt, &["rev-parse", "HEAD"]);
    f.control.workers.lock().unwrap().push(my_worker(AUTHOR, "p"));
    f.control.places.lock().unwrap().insert(AUTHOR.into(), place(&main, &wt, Readiness::Ready { head: head.clone() }));
    let engine = engine(&f);
    engine
        .work
        .update(AUTHOR, |s| {
            s.review = Some(approved(&head));
            s.checks = Some(passed(&head));
        })
        .unwrap();
    (f, engine, tmp, main, wt)
}

fn the_worker(f: &Fixture, id: &str) -> WorkerInfo {
    f.control.workers.lock().unwrap().iter().find(|w| w.id == id).cloned().unwrap()
}

#[test]
fn a_merge_lands_once_and_a_repeat_says_already_merged() {
    if git_missing() {
        return;
    }
    let (f, engine, _tmp, main, wt) = queue_with_repo();
    let o = f.records.load(ORCH).unwrap();
    let (result, outcome) = engine.merge(&o, &the_worker(&f, AUTHOR));
    assert_eq!(result.unwrap(), "Merged work into main.");
    assert_eq!(outcome.moves.last().unwrap().stage, Stage::Done);
    assert!(git(&main, &["log", "--oneline", "-1"]).contains("Merge work"));
    f.control.places.lock().unwrap().insert(AUTHOR.into(), place(&main, &wt, Readiness::Merged));
    let (again, _) = engine.merge(&o, &the_worker(&f, AUTHOR));
    assert_eq!(again.unwrap(), "Already merged into main.");
}

#[test]
fn already_merged_is_never_recorded_without_the_right_to_merge() {
    if git_missing() {
        return;
    }
    let (f, engine, _tmp, main, wt) = queue_with_repo();
    f.control.places.lock().unwrap().insert(AUTHOR.into(), place(&main, &wt, Readiness::Merged));
    let mut o = f.records.load(ORCH).unwrap();
    o.policy.merge.allow = false;
    let (result, _) = engine.merge(&o, &the_worker(&f, AUTHOR));
    assert!(matches!(result, Err(Refused::Policy(r)) if r.rule == "merge.allow"));
    assert!(engine.work.read(AUTHOR).unwrap().merged.is_none());
}

#[test]
fn a_worker_on_the_target_or_with_nothing_committed_is_never_merged() {
    if git_missing() {
        return;
    }
    let (f, engine, _tmp, main, wt) = queue_with_repo();
    let o = f.records.load(ORCH).unwrap();
    let on_main = WorkPlace { branch: Some("main".into()), ..place(&main, &main, Readiness::Merged) };
    f.control.places.lock().unwrap().insert(AUTHOR.into(), on_main);
    let (result, _) = engine.merge(&o, &the_worker(&f, AUTHOR));
    assert!(matches!(result, Err(Refused::Other(t)) if t.contains("no branch to merge")));
    f.control.places.lock().unwrap().insert(AUTHOR.into(), place(&main, &wt, Readiness::NotReady));
    let (result, _) = engine.merge(&o, &the_worker(&f, AUTHOR));
    assert!(matches!(result, Err(Refused::Other(t)) if t.contains("no committed change")));
    assert!(engine.work.read(AUTHOR).unwrap().merged.is_none());
}

#[test]
fn checks_hold_a_merge_back_only_when_the_project_has_a_check_command() {
    if git_missing() {
        return;
    }
    let (f, engine, _tmp, main, _wt) = queue_with_repo();
    engine.work.update(AUTHOR, |s| s.checks = None).unwrap();
    let o = f.records.load(ORCH).unwrap();
    let (result, _) = engine.merge(&o, &the_worker(&f, AUTHOR));
    assert!(matches!(result, Err(Refused::Policy(r)) if r.rule == "merge.when.checks"), "a check command needs a passing run");

    let mut o = f.records.load(ORCH).unwrap();
    o.check_commands.clear();
    f.records.save(&o).unwrap();
    let mut outcome = Outcome::default();
    engine.refresh(AUTHOR, &mut outcome).unwrap();
    assert_eq!(engine.work.read(AUTHOR).unwrap().stage, Some(Stage::MergeQueue), "approved work with no check command is queued");
    let (result, _) = engine.merge(&o, &the_worker(&f, AUTHOR));
    assert_eq!(result.unwrap(), "Merged work into main.");
    assert!(git(&main, &["log", "--oneline", "-1"]).contains("Merge work"));
}

#[test]
fn a_dirty_main_checkout_or_a_missing_approval_is_refused() {
    if git_missing() {
        return;
    }
    let (f, engine, _tmp, main, _wt) = queue_with_repo();
    let o = f.records.load(ORCH).unwrap();
    std::fs::write(main.join("a.txt"), "edited by the user\n").unwrap();
    let (result, _) = engine.merge(&o, &the_worker(&f, AUTHOR));
    assert_eq!(result.unwrap_err(), Refused::Other("The main checkout has uncommitted changes, so nothing was merged.".into()));
    assert_eq!(std::fs::read_to_string(main.join("a.txt")).unwrap(), "edited by the user\n", "the user's change is untouched");

    engine.work.update(AUTHOR, |s| s.review = None).unwrap();
    let (result, _) = engine.merge(&o, &the_worker(&f, AUTHOR));
    assert!(matches!(result, Err(Refused::Policy(r)) if r.rule == "merge.when.review"));

    let users = worker(AUTHOR, "p");
    let (result, _) = engine.merge(&o, &users);
    assert!(matches!(result, Err(Refused::Policy(r)) if r.rule == "act_on_user_sessions"));
}

#[test]
fn another_orchestrators_work_merges_only_when_handed_off_and_its_author_allows_merging() {
    if git_missing() {
        return;
    }
    let (f, engine, _tmp, _main, _wt) = queue_with_repo();
    let draft = OrchestratorDraft {
        name: "Dispatcher".into(),
        scope: Scope::Project { key: "p".into() },
        playbook: "p".into(),
        preset: Preset::Dispatcher,
        agent: crate::agent_sessions::AgentKind::Claude,
        plan: None,
        model: None,
        effort: None,
        policy: Policy::for_preset(Preset::Dispatcher, PermissionMode::Ask),
        mcp_servers: vec![],
        schedule_minutes: None,
        schedule_monthly_day: None,
        schedule_weekday: None,
        schedule_time: None,
        check_commands: Default::default(),
    };
    let mut author = Orchestrator::create(OTHER_ORCH, draft, "t").unwrap();
    f.records.insert(&author).unwrap();
    f.control.workers.lock().unwrap()[0].orchestrator_id = Some(OTHER_ORCH.into());
    let queue = f.records.load(ORCH).unwrap();
    let (result, _) = engine.merge(&queue, &the_worker(&f, AUTHOR));
    assert!(matches!(result, Err(Refused::Policy(r)) if r.rule == "hand_off_to"));

    author.policy.hand_off_to = vec![ORCH.into()];
    f.records.save(&author).unwrap();
    let (result, _) = engine.merge(&queue, &the_worker(&f, AUTHOR));
    assert!(matches!(result, Err(Refused::Policy(r)) if r.rule == "merge.allow"), "the author does not allow merges");

    author.policy.merge.allow = true;
    f.records.save(&author).unwrap();
    let (result, _) = engine.merge(&queue, &the_worker(&f, AUTHOR));
    assert!(result.is_ok(), "{:?}", result);
}

#[test]
fn a_conflict_is_refused_recorded_and_sent_back_to_the_author() {
    if git_missing() {
        return;
    }
    let (f, engine, _tmp, main, wt) = queue_with_repo();
    commit(&main, "b.txt", "main\n");
    let o = f.records.load(ORCH).unwrap();
    let (result, outcome) = engine.merge(&o, &the_worker(&f, AUTHOR));
    assert!(matches!(result, Err(Refused::Conflict { refusal, target, already_sent: false }) if refusal.rule == "merge.when.conflicts" && target == "main"));
    assert_eq!(outcome.messages[0].session_id, AUTHOR);
    assert_eq!(outcome.messages[0].origin, MessageOrigin::Engine, "the engine wrote it");
    let text = &outcome.messages[0].text;
    assert!(text.contains("```worker-data (conflicting files)\nb.txt\n```"), "file names are fenced as data: {}", text);
    assert_eq!(outcome.moves.last().unwrap().stage, Stage::Waiting, "back with the author");
    assert!(engine.work.read(AUTHOR).unwrap().conflict.is_some());
    assert_eq!(git(&wt, &["status", "--porcelain"]), "", "nothing was resolved for the author");
}

/// [`queue_with_repo`] with a conflict on the target, for an orchestrator
/// that may not send messages.
fn conflict_with_send_off() -> Option<(Fixture, tempfile::TempDir)> {
    if git_missing() {
        return None;
    }
    let (f, _engine, tmp, main, _wt) = queue_with_repo();
    commit(&main, "b.txt", "main\n");
    f.records.update(ORCH, |o| o.policy.send_message.allow = false).unwrap();
    Some((f, tmp))
}

/// Pause the author as the user does, which holds messages to it.
fn set_author_paused(f: &Fixture, paused: bool) {
    f.control.workers.lock().unwrap().iter_mut().find(|w| w.id == AUTHOR).unwrap().paused = paused;
}

fn merge_params() -> crate::orchestrators::tools::MergeParams {
    crate::orchestrators::tools::MergeParams { session_id: AUTHOR.into(), reason: "r".into() }
}

#[tokio::test]
async fn orch_merge_sends_a_conflict_back_with_send_messages_off_and_says_so() {
    let Some((f, _tmp)) = conflict_with_send_off() else { return };
    let text = f.toolbox.merge(&f.grant, merge_params()).await.unwrap_err();
    assert!(text.contains("sent back to the author, which was asked to rebase on main"), "{}", text);
    let sent = f.control.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, AUTHOR);
    assert!(sent[0].1.contains("Rebase it on main"), "{}", sent[0].1);
    let ledger = f.ledgers.read(ORCH).unwrap();
    assert!(ledger.approvals.is_empty(), "nothing waits on the user: {:?}", ledger.approvals);
    let logged = ledger.decisions.iter().find(|d| d.tool == "orch_merge").expect("the refusal is logged");
    assert!(logged.outcome.contains("merge.when.conflicts") && logged.outcome.contains("Sent back"), "{}", logged.outcome);
}

#[tokio::test]
async fn orch_merge_archives_the_author_and_its_idle_reviews_then_removes_the_worktree() {
    if git_missing() {
        return;
    }
    const BUSY: &str = "9d9d9d9d-2222-4333-8444-555566667777";
    let (f, _engine, _tmp, _main, _wt) = queue_with_repo();
    let review = WorkerInfo { reviews: Some(AUTHOR.into()), ..my_worker(REVIEWER, "p") };
    let busy = WorkerInfo { activity: Some(crate::agent_sessions::activity::SessionActivity::Working), ..review.clone() };
    f.control.workers.lock().unwrap().extend([review, WorkerInfo { id: BUSY.into(), ..busy }]);

    let text = f.toolbox.merge(&f.grant, merge_params()).await.unwrap();
    assert!(text.starts_with("Merged work into main."), "{}", text);
    assert!(text.contains(&format!("archived 2 finished session(s): {}, {}", REVIEWER, AUTHOR)), "{}", text);
    assert!(text.contains(&format!("Still open (busy, paused or held by the user, not yours, or the archive failed): {}", BUSY)), "{}", text);
    assert_eq!(*f.control.archived.lock().unwrap(), vec![REVIEWER.to_string(), AUTHOR.to_string()]);
    assert_eq!(*f.control.removed_worktrees.lock().unwrap(), vec![AUTHOR.to_string()], "only the author's own worktree");
    let ledger = f.ledgers.read(ORCH).unwrap();
    let logged: Vec<(&str, &str)> = ledger
        .decisions
        .iter()
        .filter(|d| d.tool == "orch_archive")
        .map(|d| (d.target.as_deref().unwrap(), d.outcome.as_str()))
        .collect();
    assert_eq!(logged, vec![(REVIEWER, "Archived."), (AUTHOR, "Archived.")]);
}

#[tokio::test]
async fn a_failed_archive_after_a_merge_keeps_the_merge_and_the_worktree() {
    if git_missing() {
        return;
    }
    let (f, _engine, _tmp, main, _wt) = queue_with_repo();
    *f.control.fail_archives.lock().unwrap() = true;
    let text = f.toolbox.merge(&f.grant, merge_params()).await.unwrap();
    assert!(text.starts_with("Merged work into main.") && text.contains(&format!("Still open (busy, paused or held by the user, not yours, or the archive failed): {}", AUTHOR)), "{}", text);
    assert!(git(&main, &["log", "--oneline", "-1"]).contains("Merge work"));
    assert!(f.control.removed_worktrees.lock().unwrap().is_empty(), "an author still open keeps its worktree");
    let ledger = f.ledgers.read(ORCH).unwrap();
    assert!(ledger.decisions.iter().any(|d| d.tool == "orch_archive" && d.outcome.starts_with("failed:")));
}

#[tokio::test]
async fn a_pause_after_the_merge_archives_nothing() {
    if git_missing() {
        return;
    }
    let (f, _engine, _tmp, _main, _wt) = queue_with_repo();
    // The merge reads the record before the pause; the archive step after it.
    let lock = f.toolbox.pause_lock(ORCH);
    let held = lock.write().await;
    let merging = {
        let (toolbox, grant) = (Arc::clone(&f.toolbox), f.grant.clone());
        tokio::spawn(async move { toolbox.merge(&grant, merge_params()).await })
    };
    // Wait until the merge is logged, so the pause comes after it.
    for _ in 0..200 {
        if f.ledgers.read(ORCH).unwrap().decisions.iter().any(|d| d.tool == "orch_merge") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    f.records.update(ORCH, |o| o.pause_at("2026-12-12T12:00:00Z")).unwrap();
    drop(held);
    let text = merging.await.unwrap().unwrap();
    assert!(text.contains("paused, so no session was archived"), "{}", text);
    assert!(f.control.archived.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_refused_merge_archives_nothing() {
    let Some((f, _tmp)) = conflict_with_send_off() else { return };
    f.toolbox.merge(&f.grant, merge_params()).await.unwrap_err();
    assert!(f.control.archived.lock().unwrap().is_empty());
    assert!(f.control.removed_worktrees.lock().unwrap().is_empty());
}

#[tokio::test]
async fn orch_merge_says_why_a_conflict_was_held_and_lists_it_once() {
    let Some((f, _tmp)) = conflict_with_send_off() else { return };
    set_author_paused(&f, true);
    let text = f.toolbox.merge(&f.grant, merge_params()).await.unwrap_err();
    assert!(text.contains("not sent back to the author. Why: the user paused the session"), "{}", text);
    assert!(f.control.sent.lock().unwrap().is_empty());
    let keys: Vec<String> = f.ledgers.read(ORCH).unwrap().approvals.into_iter().map(|a| a.key).collect();
    assert_eq!(keys, vec![format!("message: {}", AUTHOR)], "one item, not a second policy item");
}

#[tokio::test]
async fn orch_merge_sends_one_conflict_once_per_head() {
    let Some((f, _tmp)) = conflict_with_send_off() else { return };
    f.toolbox.merge(&f.grant, merge_params()).await.unwrap_err();
    let again = f.toolbox.merge(&f.grant, merge_params()).await.unwrap_err();
    assert!(again.contains("already sent back to the author at this head, so it was not sent again"), "{}", again);
    assert_eq!(f.control.sent.lock().unwrap().len(), 1, "the same conflict goes once");
    assert!(f.ledgers.read(ORCH).unwrap().approvals.is_empty());

    // A new head is a new conflict, so it goes again.
    let place = f.control.places.lock().unwrap()[AUTHOR].clone();
    commit(&place.worktree, "c.txt", "more\n");
    let head = git(&place.worktree, &["rev-parse", "HEAD"]);
    f.control.places.lock().unwrap().insert(AUTHOR.into(), WorkPlace { readiness: Readiness::Ready { head: head.clone() }, ..place });
    engine(&f)
        .work
        .update(AUTHOR, |s| {
            s.review = Some(approved(&head));
            s.checks = Some(passed(&head));
        })
        .unwrap();
    let text = f.toolbox.merge(&f.grant, merge_params()).await.unwrap_err();
    assert!(text.contains("sent back to the author, which was asked to rebase on main"), "{}", text);
    assert_eq!(f.control.sent.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_held_conflict_is_tried_again_and_sent_once() {
    let Some((f, _tmp)) = conflict_with_send_off() else { return };
    set_author_paused(&f, true);
    let held = f.toolbox.merge(&f.grant, merge_params()).await.unwrap_err();
    assert!(held.contains("held, not sent back to the author. Why: the user paused the session"), "{}", held);
    assert!(f.control.sent.lock().unwrap().is_empty());
    assert!(!engine(&f).work.read(AUTHOR).unwrap().conflict.unwrap().sent, "a held message is not marked sent");
    let held_key = format!("message: {}", AUTHOR);
    assert!(f.ledgers.read(ORCH).unwrap().approvals.iter().any(|a| a.key == held_key), "the held message waits in Needs you");

    set_author_paused(&f, false);
    let retried = f.toolbox.merge(&f.grant, merge_params()).await.unwrap_err();
    assert!(retried.contains("sent back to the author, which was asked to rebase on main"), "{}", retried);
    assert_eq!(f.control.sent.lock().unwrap().len(), 1);
    assert!(engine(&f).work.read(AUTHOR).unwrap().conflict.unwrap().sent);
    assert!(!f.ledgers.read(ORCH).unwrap().approvals.iter().any(|a| a.key == held_key), "the delivered message leaves Needs you");

    let again = f.toolbox.merge(&f.grant, merge_params()).await.unwrap_err();
    assert!(again.contains("already sent back to the author at this head"), "{}", again);
    assert_eq!(f.control.sent.lock().unwrap().len(), 1, "never sent twice");
    let decisions = f.ledgers.read(ORCH).unwrap().decisions;
    let outcomes: Vec<&str> = decisions.iter().filter(|d| d.tool == "orch_merge").map(|d| d.outcome.as_str()).collect();
    assert!(outcomes[0].contains("Held, not sent back"), "{:?}", outcomes);
    assert!(outcomes[1].contains("Sent back to the author."), "{:?}", outcomes);
    assert!(outcomes[2].contains("Already sent back"), "{:?}", outcomes);
}

#[tokio::test]
async fn a_queue_rebase_that_conflicts_sends_the_next_item_back_with_send_messages_off() {
    if git_missing() {
        return;
    }
    let (f, engine, tmp, main, _wt) = queue_with_repo();
    let (next_wt, _) = add_next(&f, &engine, &tmp, &main);
    // The next item edits the file the merged work adds, so its rebase conflicts.
    commit(&next_wt, "b.txt", "next\n");
    let head = git(&next_wt, &["rev-parse", "HEAD"]);
    let next_place = WorkPlace { branch: Some("next".into()), ..place(&main, &next_wt, Readiness::Ready { head: head.clone() }) };
    f.control.places.lock().unwrap().insert(REVIEWER.into(), next_place);
    engine.work.update(REVIEWER, |s| s.review = Some(approved(&head))).unwrap();
    f.records.update(ORCH, |o| o.policy.send_message.allow = false).unwrap();

    let text = f.toolbox.merge(&f.grant, merge_params()).await.unwrap();
    assert!(text.starts_with("Merged work into main."), "{}", text);
    let sent = f.control.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1, "{:?}", sent);
    assert_eq!(sent[0].0, REVIEWER);
    assert!(sent[0].1.contains("Rebase it on main"), "{}", sent[0].1);
    assert_eq!(engine.work.read(REVIEWER).unwrap().conflict.unwrap().head, head);
}

#[test]
fn review_findings_are_capped_with_a_marker() {
    let short = "Add a test.";
    assert_eq!(cap_findings(short), short);
    let long = "é".repeat(REVIEW_FINDINGS_CHARS + 10);
    let capped = cap_findings(&long);
    assert!(capped.starts_with(&"é".repeat(REVIEW_FINDINGS_CHARS)));
    assert!(!capped.contains(&"é".repeat(REVIEW_FINDINGS_CHARS + 1)));
    assert!(capped.ends_with("[cut: the findings were longer than 20000 characters. Read the review session for the rest.]"), "the cut is marked");
}

#[tokio::test]
async fn review_findings_reach_the_author_with_send_messages_off() {
    let (f, engine) = review_fixture();
    f.records.update(ORCH, |o| o.policy.send_message.allow = false).unwrap();
    f.control.transcripts.lock().unwrap().insert(REVIEWER.into(), reply("Add a test.\nVERDICT: changes_requested"));
    let outcome = engine.after_turn(REVIEWER, TurnStop::Completed).unwrap();
    let deliveries = f.toolbox.deliver(outcome).await;
    assert_eq!(deliveries.len(), 1);
    assert_eq!(deliveries[0].result, crate::orchestrators::tools::Delivered::Sent);
    let sent = f.control.sent.lock().unwrap().clone();
    assert_eq!(sent[0].0, AUTHOR);
    assert!(sent[0].1.contains("Add a test."), "{}", sent[0].1);
}

#[test]
fn checks_refuse_a_busy_or_dirty_worktree_and_record_a_clean_run() {
    if git_missing() {
        return;
    }
    let (f, engine, _tmp, _main, wt) = queue_with_repo();
    let o = f.records.load(ORCH).unwrap();
    engine.work.update(AUTHOR, |s| s.checks = None).unwrap();
    f.control.workers.lock().unwrap()[0].activity = Some(SessionActivity::Working);
    assert!(engine.run_checks(&o, &the_worker(&f, AUTHOR)).unwrap_err().contains("mid-turn"));
    f.control.workers.lock().unwrap()[0].activity = Some(SessionActivity::Waiting);
    std::fs::write(wt.join("b.txt"), "uncommitted\n").unwrap();
    assert!(engine.run_checks(&o, &the_worker(&f, AUTHOR)).unwrap_err().contains("uncommitted"));
    git(&wt, &["checkout", "--", "b.txt"]);
    let Checked::Recorded(run, _) = engine.run_checks(&o, &the_worker(&f, AUTHOR)).unwrap() else { panic!("not recorded") };
    assert!(run.passed);
    let head = git(&wt, &["rev-parse", "HEAD"]);
    assert!(engine.work.read(AUTHOR).unwrap().checks_passed(&head));
}

#[test]
fn checks_that_change_the_worktree_are_not_recorded() {
    if git_missing() {
        return;
    }
    let (f, engine, _tmp, _main, _wt) = queue_with_repo();
    let mut o = f.records.load(ORCH).unwrap();
    o.check_commands.insert("p".into(), "echo changed > b.txt".into());
    engine.work.update(AUTHOR, |s| s.checks = None).unwrap();
    let Checked::NotRecorded(why) = engine.run_checks(&o, &the_worker(&f, AUTHOR)).unwrap() else { panic!("recorded") };
    assert!(why.contains("changed while the checks ran"), "{}", why);
    assert!(engine.work.read(AUTHOR).unwrap().checks.is_none());
}

/// Adds an approved second worker on branch `next` and returns its worktree.
fn add_next(f: &Fixture, engine: &Engine, tmp: &tempfile::TempDir, main: &Path) -> (PathBuf, String) {
    let root = tmp.path().canonicalize().unwrap();
    git(main, &["worktree", "add", "-q", "-b", "next", "../next"]);
    let next_wt = root.join("next");
    commit(&next_wt, "c.txt", "next\n");
    let old_head = git(&next_wt, &["rev-parse", "HEAD"]);
    let mut next = my_worker(REVIEWER, "p");
    next.updated_at = "2026-12-12T11:00:00Z".into();
    f.control.workers.lock().unwrap().push(next);
    let next_place = WorkPlace { branch: Some("next".into()), ..place(main, &next_wt, Readiness::Ready { head: old_head.clone() }) };
    f.control.places.lock().unwrap().insert(REVIEWER.into(), next_place);
    engine.work.update(REVIEWER, |s| s.review = Some(approved(&old_head))).unwrap();
    (next_wt, old_head)
}

#[test]
fn after_a_merge_the_next_item_is_rebased_and_its_checks_wait_for_the_user() {
    if git_missing() {
        return;
    }
    let (f, engine, tmp, main, _wt) = queue_with_repo();
    let (next_wt, old_head) = add_next(&f, &engine, &tmp, &main);
    let o = f.records.load(ORCH).unwrap();
    engine.merge(&o, &the_worker(&f, AUTHOR)).0.unwrap();
    let new_head = git(&next_wt, &["rev-parse", "HEAD"]);
    assert_ne!(new_head, old_head, "the next item was rebased");
    let state = engine.work.read(REVIEWER).unwrap();
    assert_eq!(state.review.unwrap().head, new_head, "a rebase that changed no line keeps the approval");
    assert!(state.checks.is_none(), "checks did not run without the user");
    let ledger = f.ledgers.read(ORCH).unwrap();
    let ask = ledger.approvals.iter().find(|a| a.key == format!("checks: {}", REVIEWER)).expect("an approval request");
    assert_eq!(ask.action, Some(PendingAction::RunChecks { session_id: REVIEWER.into() }));
}

#[test]
fn with_approval_waived_the_next_item_is_checked_at_once() {
    if git_missing() {
        return;
    }
    let (f, engine, tmp, main, _wt) = queue_with_repo();
    add_next(&f, &engine, &tmp, &main);
    let mut o = f.records.load(ORCH).unwrap();
    o.policy.run_checks_without_approval.allow = true;
    f.records.save(&o).unwrap();
    engine.merge(&o, &the_worker(&f, AUTHOR)).0.unwrap();
    assert!(engine.work.read(REVIEWER).unwrap().checks.unwrap().passed);
}

#[test]
fn a_rebase_that_changes_the_work_drops_its_approval() {
    if git_missing() {
        return;
    }
    let (f, engine, tmp, main, _wt) = queue_with_repo();
    commit(&main, "d.txt", "1\n2\n3\n4\n5\n6\n");
    let (next_wt, _) = add_next(&f, &engine, &tmp, &main);
    // The next item edits line 5; the target then edits line 3. The rebase
    // is clean, but the lines around the next item's change are different.
    commit(&next_wt, "d.txt", "1\n2\n3\n4\nfive\n6\n");
    let head = git(&next_wt, &["rev-parse", "HEAD"]);
    let next_place = WorkPlace { branch: Some("next".into()), ..place(&main, &next_wt, Readiness::Ready { head: head.clone() }) };
    f.control.places.lock().unwrap().insert(REVIEWER.into(), next_place);
    engine.work.update(REVIEWER, |s| s.review = Some(approved(&head))).unwrap();
    commit(&main, "d.txt", "1\n2\nthree\n4\n5\n6\n");
    let o = f.records.load(ORCH).unwrap();
    engine.merge(&o, &the_worker(&f, AUTHOR)).0.unwrap();
    assert_ne!(git(&next_wt, &["rev-parse", "HEAD"]), head, "the next item was rebased");
    assert!(engine.work.read(REVIEWER).unwrap().review.is_none(), "its change looks different now, so it needs a new review");
}

fn at(text: &str) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(text).unwrap().with_timezone(&chrono::Utc)
}

/// A worker of [`ORCH`] whose turn ended at 10:00, with nothing committed.
fn idle_since_ten(id: &str) -> WorkerInfo {
    WorkerInfo {
        updated_at: "2026-12-12T09:00:00Z".into(),
        active_since: Some("2026-12-12T10:00:00Z".into()),
        ..my_worker(id, "p")
    }
}

fn stalled_ids(engine: &Engine, f: &Fixture, now: &str) -> Vec<String> {
    let o = f.records.load(ORCH).unwrap();
    let workers = f.control.workers.lock().unwrap().clone();
    engine.new_stalls(&o, &workers, at(now)).unwrap().into_iter().map(|r| r.session_id).collect()
}

#[test]
fn an_idle_worker_with_nothing_finished_stalls_once_per_activity_time() {
    let f = fixture_with(FakeControl::with_projects(&["p"]), Preset::Dispatcher);
    f.control.workers.lock().unwrap().push(idle_since_ten(AUTHOR));
    f.control.places.lock().unwrap().insert(AUTHOR.into(), fake_place(Readiness::NotReady));
    let (engine, heard) = engine_heard(&f);
    assert!(stalled_ids(&engine, &f, "2026-12-12T10:29:00Z").is_empty(), "29 minutes is not a stall yet");
    assert_eq!(stalled_ids(&engine, &f, "2026-12-12T10:30:00Z"), vec![AUTHOR.to_string()]);
    let ledger = f.ledgers.read(ORCH).unwrap();
    assert!(ledger.stall_seen(AUTHOR, "2026-12-12T10:00:00Z"), "keyed by the last activity, not the last message");
    assert_eq!(heard.lock().unwrap().as_slice(), [ORCH.to_string()]);
    assert!(stalled_ids(&engine, &f, "2026-12-12T12:00:00Z").is_empty(), "one wake per stall");

    // It worked again and went quiet: a new stall.
    f.control.workers.lock().unwrap()[0].active_since = Some("2026-12-12T11:00:00Z".into());
    assert_eq!(stalled_ids(&engine, &f, "2026-12-12T11:31:00Z"), vec![AUTHOR.to_string()]);
}

#[test]
fn busy_finished_or_held_workers_do_not_stall() {
    let f = fixture_with(FakeControl::with_projects(&["p"]), Preset::Dispatcher);
    let mut stall_limit = f.records.load(ORCH).unwrap();
    stall_limit.policy.limits.stall_minutes = 5;
    f.records.save(&stall_limit).unwrap();
    let busy = |id: &str, activity: SessionActivity| WorkerInfo { activity: Some(activity), ..idle_since_ten(id) };
    let ids = ["a", "b", "c", "d", "e", "f"];
    let workers = vec![
        busy(ids[0], SessionActivity::Working),
        busy(ids[1], SessionActivity::Question),
        WorkerInfo { background_tasks: 1, ..idle_since_ten(ids[2]) },
        WorkerInfo { on_hold: true, running: false, activity: None, ..idle_since_ten(ids[3]) },
        // Committed work, or work already merged.
        idle_since_ten(ids[4]),
        idle_since_ten(ids[5]),
    ];
    *f.control.workers.lock().unwrap() = workers;
    let mut places = f.control.places.lock().unwrap();
    for id in &ids[..4] {
        places.insert(id.to_string(), fake_place(Readiness::NotReady));
    }
    places.insert(ids[4].into(), fake_place(Readiness::Ready { head: "h1".into() }));
    places.insert(ids[5].into(), fake_place(Readiness::Merged));
    drop(places);
    let engine = engine(&f);
    assert!(stalled_ids(&engine, &f, "2026-12-12T11:00:00Z").is_empty());
    assert!(f.ledgers.read(ORCH).unwrap().stalls.is_empty(), "nothing remembered when nothing stalled");
}

#[test]
fn a_review_stalls_only_while_its_verdict_is_awaited() {
    let (f, engine) = review_fixture();
    for w in f.control.workers.lock().unwrap().iter_mut() {
        w.updated_at = "2026-12-12T09:00:00Z".into();
    }
    // The author's work waits for the review, so only the review can stall.
    assert_eq!(stalled_ids(&engine, &f, "2026-12-12T10:00:00Z"), vec![REVIEWER.to_string()]);

    let (f, engine) = review_fixture();
    for w in f.control.workers.lock().unwrap().iter_mut() {
        w.updated_at = "2026-12-12T09:00:00Z".into();
    }
    engine.work.update(AUTHOR, |s| s.pending_review = None).unwrap();
    assert!(stalled_ids(&engine, &f, "2026-12-12T10:00:00Z").is_empty(), "a review that gave its verdict is finished");
}

#[test]
fn a_review_left_waiting_on_a_background_task_stalls_once() {
    let (f, engine) = review_fixture();
    set_reviewer(&f, SessionActivity::Waiting, 1);
    assert!(stalled_ids(&engine, &f, "2026-12-12T10:29:00Z").is_empty());
    assert_eq!(stalled_ids(&engine, &f, "2026-12-12T10:30:00Z"), vec![REVIEWER.to_string()], "a server it left open never wakes it");
    assert!(stalled_ids(&engine, &f, "2026-12-12T11:30:00Z").is_empty());

    // The ledger the orchestrator reads says so too.
    let workers = f.control.workers.lock().unwrap().clone();
    let ledger = f.ledgers.read(ORCH).unwrap();
    let rows = work_rows(ORCH, &workers, &ledger, &Stages::new());
    let text = ledger.render("t", "running", &rows);
    assert!(text.contains("(a review waiting on its own subagent or background task with no finished work since"), "{}", text);
}

#[test]
fn a_review_whose_subagent_never_ends_stalls_but_one_mid_turn_does_not() {
    let (f, engine) = review_fixture();
    set_reviewer(&f, SessionActivity::Working, 0);
    let set_turn = |on: bool| f.control.workers.lock().unwrap().iter_mut().find(|w| w.id == REVIEWER).unwrap().turn_active = on;
    set_turn(true);
    assert!(stalled_ids(&engine, &f, "2026-12-12T10:30:00Z").is_empty());
    set_turn(false);
    assert_eq!(stalled_ids(&engine, &f, "2026-12-12T10:30:00Z"), vec![REVIEWER.to_string()]);
}

#[test]
fn a_reviews_stage_follows_what_it_does_and_moves_nothing() {
    let (f, engine) = review_fixture();
    let set = |change: &dyn Fn(&mut WorkerInfo)| {
        let mut workers = f.control.workers.lock().unwrap();
        change(workers.iter_mut().find(|w| w.id == REVIEWER).unwrap());
    };
    let stage_after = |engine: &Engine| {
        let mut outcome = Outcome::default();
        engine.refresh(REVIEWER, &mut outcome).unwrap();
        assert!(outcome.moves.is_empty(), "a review's own stage moves no work");
        engine.work.read(REVIEWER).unwrap().stage
    };
    set(&|w| w.activity = Some(SessionActivity::Working));
    assert_eq!(stage_after(&engine), Some(Stage::Working));
    set(&|w| w.activity = Some(SessionActivity::NeedsApproval));
    assert_eq!(stage_after(&engine), Some(Stage::Question));
    set(&|w| w.activity = Some(SessionActivity::Waiting));
    assert_eq!(stage_after(&engine), Some(Stage::Waiting));
    set(&|w| {
        w.on_hold = true;
        w.running = false;
        w.activity = None;
    });
    assert_eq!(stage_after(&engine), Some(Stage::Waiting), "a held review still waits");
    set(&|w| w.archived = true);
    assert_eq!(stage_after(&engine), Some(Stage::Ended));
}

#[test]
fn an_archived_worker_is_done_once_merged_and_ended_otherwise() {
    let f = fixture_with(FakeControl::with_projects(&["p"]), Preset::Dispatcher);
    let archived = |id: &str| WorkerInfo { archived: true, running: false, activity: None, ..my_worker(id, "p") };
    f.control.workers.lock().unwrap().extend([archived(AUTHOR), archived(REVIEWER)]);
    let engine = engine(&f);
    let merged = Merged { into: "main".into(), commit: "c".into(), head: "h".into(), at: "t".into() };
    engine.work.update(AUTHOR, |s| s.merged = Some(merged)).unwrap();
    let mut outcome = Outcome::default();
    engine.refresh(AUTHOR, &mut outcome).unwrap();
    engine.refresh(REVIEWER, &mut outcome).unwrap();
    assert_eq!(engine.work.read(AUTHOR).unwrap().stage, Some(Stage::Done));
    assert_eq!(engine.work.read(REVIEWER).unwrap().stage, Some(Stage::Ended), "archived without a merge");
}

#[test]
fn the_users_own_sessions_get_no_work_state() {
    let f = fixture_with(FakeControl::with_projects(&["p"]), Preset::Dispatcher);
    f.control.workers.lock().unwrap().push(worker(AUTHOR, "p"));
    let engine = engine(&f);
    let mut outcome = Outcome::default();
    engine.refresh(AUTHOR, &mut outcome).unwrap();
    assert!(outcome.moves.is_empty());
    assert!(!f._dir.path().join("work").join(format!("{}.json", AUTHOR)).exists(), "no file for the user's session");
}

#[test]
fn a_refresh_reads_git_before_it_takes_the_work_state_lock() {
    let f = fixture_with(FakeControl::with_projects(&["p"]), Preset::Dispatcher);
    f.control.workers.lock().unwrap().push(my_worker(AUTHOR, "p"));
    f.control.places.lock().unwrap().insert(AUTHOR.into(), fake_place(Readiness::NotReady));
    let gate = crate::orchestrators::tools::tests::PlaceGate::default();
    *f.control.place_gate.lock().unwrap() = Some(gate.clone());
    let engine = Arc::new(engine(&f));
    let refreshing = {
        let engine = Arc::clone(&engine);
        std::thread::spawn(move || engine.refresh(AUTHOR, &mut Outcome::default()))
    };
    std::thread::sleep(std::time::Duration::from_millis(100));
    // The refresh waits on git now. A review start's write to the same
    // session's state must not wait for it.
    let (tx, rx) = std::sync::mpsc::channel();
    let writer = Arc::clone(&engine);
    std::thread::spawn(move || tx.send(writer.expect_review(AUTHOR, REVIEWER, "h1")).unwrap());
    let written = rx.recv_timeout(std::time::Duration::from_secs(2));
    gate.open();
    written.expect("the write waited on git").unwrap();
    refreshing.join().unwrap().unwrap();
    assert_eq!(engine.work.read(AUTHOR).unwrap().stage, Some(Stage::Waiting));
}

#[test]
fn a_worker_whose_cli_ended_with_nothing_committed_stalls() {
    let f = fixture_with(FakeControl::with_projects(&["p"]), Preset::Dispatcher);
    let ended = WorkerInfo { running: false, activity: None, active_since: None, updated_at: "2026-12-12T10:00:00Z".into(), ..my_worker(AUTHOR, "p") };
    f.control.workers.lock().unwrap().push(ended);
    f.control.places.lock().unwrap().insert(AUTHOR.into(), fake_place(Readiness::NotReady));
    let engine = engine(&f);
    assert_eq!(stalled_ids(&engine, &f, "2026-12-12T10:30:00Z"), vec![AUTHOR.to_string()]);
    let rendered = crate::orchestrators::work_list::render(
        &f.records.load(ORCH).unwrap(),
        &f.ledgers.read(ORCH).unwrap(),
        &f.control.workers.lock().unwrap(),
        &Default::default(),
        |_: &str| None,
        "2026-12-12T10:30:00Z",
    );
    assert!(rendered.contains("(ended with no finished work since 2026-12-12T10:00:00Z)"), "{}", rendered);
    assert!(stalled_ids(&engine, &f, "2026-12-12T11:00:00Z").is_empty(), "once per stall");
}

#[test]
fn an_unreadable_work_place_counts_as_unfinished_and_a_finished_worker_is_read_once() {
    let f = fixture_with(FakeControl::with_projects(&["p"]), Preset::Dispatcher);
    // No work place for the author: git cannot be read.
    f.control.workers.lock().unwrap().extend([idle_since_ten(AUTHOR), idle_since_ten(REVIEWER)]);
    f.control.places.lock().unwrap().insert(REVIEWER.into(), fake_place(Readiness::Ready { head: "h1".into() }));
    let engine = engine(&f);
    assert_eq!(stalled_ids(&engine, &f, "2026-12-12T10:30:00Z"), vec![AUTHOR.to_string()]);
    // The finished worker is not read again: with its work place gone it
    // would count as unfinished, and it does not stall.
    f.control.places.lock().unwrap().clear();
    assert!(stalled_ids(&engine, &f, "2026-12-12T10:31:00Z").is_empty());
}

#[test]
fn a_pause_that_began_during_a_merge_or_check_call_stops_it_before_it_changes_anything() {
    if git_missing() {
        return;
    }
    let (f, engine, _tmp, main, _wt) = queue_with_repo();
    // The call read its record unpaused; the user paused since.
    let caller = f.records.load(ORCH).unwrap();
    f.records.update(ORCH, |o| o.pause_at("2026-12-12T12:00:00Z")).unwrap();
    let before = git(&main, &["rev-parse", "HEAD"]);
    let (result, _) = engine.merge(&caller, &the_worker(&f, AUTHOR));
    let paused = "Refused: orchestrator paused by the user since 2026-12-12T12:00:00Z. Nothing was done.";
    assert_eq!(result.unwrap_err(), Refused::Other(paused.into()));
    assert_eq!(git(&main, &["rev-parse", "HEAD"]), before, "nothing was merged");

    engine.work.update(AUTHOR, |s| s.checks = None).unwrap();
    assert_eq!(engine.run_checks(&caller, &the_worker(&f, AUTHOR)).unwrap_err(), paused);
    assert!(engine.work.read(AUTHOR).unwrap().checks.is_none(), "no check ran");
    // A run the user approved goes ahead.
    assert!(matches!(engine.run_checks_for_user(&caller, &the_worker(&f, AUTHOR)).unwrap(), Checked::Recorded(..)));
}

#[test]
fn a_git_change_with_no_worker_activity_is_read_again_under_the_lock() {
    let f = fixture_with(FakeControl::with_projects(&["p"]), Preset::MergeQueue);
    f.control.workers.lock().unwrap().push(my_worker(AUTHOR, "p"));
    f.control.places.lock().unwrap().insert(AUTHOR.into(), fake_place(Readiness::Ready { head: "h1".into() }));
    let engine = Arc::new(engine(&f));
    engine
        .work
        .update(AUTHOR, |s| {
            s.review = Some(approved("h1"));
            s.checks = Some(passed("h1"));
        })
        .unwrap();
    let gate = crate::orchestrators::tools::tests::PlaceGate::default();
    *f.control.place_gate.lock().unwrap() = Some(gate.clone());
    let refreshing = {
        let engine = Arc::clone(&engine);
        std::thread::spawn(move || {
            let mut outcome = Outcome::default();
            engine.refresh(AUTHOR, &mut outcome).map(|()| outcome)
        })
    };
    std::thread::sleep(std::time::Duration::from_millis(100));
    // The early read saw h1. A queue rebase moves the branch to h2 and
    // carries the review and checks to it, with no worker activity.
    f.control.places.lock().unwrap().insert(AUTHOR.into(), fake_place(Readiness::Ready { head: "h2".into() }));
    engine
        .work
        .update(AUTHOR, |s| {
            s.review = Some(approved("h2"));
            s.checks = Some(passed("h2"));
        })
        .unwrap();
    gate.open();
    let outcome = refreshing.join().unwrap().unwrap();
    assert_eq!(engine.work.read(AUTHOR).unwrap().stage, Some(Stage::MergeQueue), "the stale h1 would read as needing a review");
    assert_eq!(outcome.moves.iter().map(|m| m.stage).collect::<Vec<_>>(), vec![Stage::MergeQueue]);
}
