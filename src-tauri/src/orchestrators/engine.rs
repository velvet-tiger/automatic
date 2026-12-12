//! The steps that need no judgement, done by the engine with no run.
//!
//! - A worker's turn ends with its branch ready: the work moves to review.
//! - A review worker ends with a verdict: it is recorded on the work it
//!   reviewed. Requested changes go back to the author.
//! - Approved work with passing checks moves to the merge queue.
//! - A merge succeeds: the work is done, and the next approved item is
//!   rebased onto the target and checked again. A conflict goes back to its
//!   author; Automatic never resolves one.
//!
//! The methods block on git and files; callers run them off the async
//! runtime. Messages to workers are returned, not sent, so the async
//! caller sends them and the logic stays testable.

use std::sync::Arc;

use super::checks::{run_check, CheckRun, CHECK_LIMIT};
use super::control::{SessionControl, WorkerInfo};
use super::ledger::{LedgerStore, Stage};
use super::policy::{self, MergeFacts, Refusal};
use super::record::{Orchestrator, OrchestratorStore};
use super::repo::{Rebased, Repo};
use super::work::{last_reply, parse_verdict, stage_for, Checks, Conflict, Merged, Readiness, Review, Verdict, WorkStore};

/// A worker's work moved to a new stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageMove {
    pub session_id: String,
    /// The worker's project key.
    pub project: String,
    pub started_by: Option<String>,
    pub stage: Stage,
}

/// A message the engine wants sent to a worker, as orchestrator `from`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub session_id: String,
    pub text: String,
    /// The orchestrator's id, for its ledger if the message cannot go.
    pub orchestrator_id: String,
    /// The orchestrator's name, for the "Sent by" notice.
    pub from: String,
}

/// Why the engine did not do what a tool asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// A policy rule refused. The tool logs it and puts it in Needs you.
    Policy(Refusal),
    /// Anything else, such as a dirty main checkout.
    Other(String),
}

/// What an engine step did: its answer, messages to send, and stage moves.
#[derive(Debug, Default)]
pub struct Outcome {
    pub messages: Vec<Message>,
    pub moves: Vec<StageMove>,
}

pub struct Engine {
    control: Arc<dyn SessionControl>,
    records: OrchestratorStore,
    ledgers: LedgerStore,
    work: WorkStore,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

impl Engine {
    pub fn new(control: Arc<dyn SessionControl>, records: OrchestratorStore, ledgers: LedgerStore, work: WorkStore) -> Self {
        Self { control, records, ledgers, work }
    }

    pub fn work(&self) -> &WorkStore {
        &self.work
    }

    fn worker(&self, session_id: &str) -> Result<WorkerInfo, String> {
        self.control
            .workers()?
            .into_iter()
            .find(|w| w.id == session_id)
            .ok_or_else(|| format!("No session '{}'", session_id))
    }

    /// The name of orchestrator `id`, or a plain word when it is gone.
    fn name_of(&self, id: Option<&str>) -> String {
        id.and_then(|id| self.records.load(id).ok()).map_or_else(|| "an orchestrator".to_string(), |o| o.name)
    }

    /// Work out worker `session_id`'s stage and record it where it changed:
    /// its work state and every ledger that tracks it. The user's own
    /// sessions have no stage.
    pub fn refresh(&self, session_id: &str, outcome: &mut Outcome) -> Result<(), String> {
        let worker = self.worker(session_id)?;
        if worker.orchestrator_id.is_none() || worker.reviews.is_some() {
            return Ok(());
        }
        let place = self.control.work_place(session_id)?;
        let running = worker.activity == Some(crate::agent_sessions::activity::SessionActivity::Working);
        let state = self.work.read(session_id)?;
        let stage = stage_for(&place.readiness, running, &state);
        let changed = self.work.update(session_id, |s| {
            let changed = s.stage != Some(stage);
            s.stage = Some(stage);
            changed
        })?;
        if !changed {
            return Ok(());
        }
        let at = now();
        for orchestrator in self.records.list()? {
            let tracks = self.ledgers.read(&orchestrator.id)?.work.iter().any(|w| w.session_id == session_id);
            if tracks {
                self.ledgers.update(&orchestrator.id, |l| Ok(l.set_stage(session_id, stage, &at)))?;
            }
        }
        outcome.moves.push(StageMove {
            session_id: session_id.to_string(),
            project: worker.project,
            started_by: worker.orchestrator_id,
            stage,
        });
        Ok(())
    }

    /// After worker `session_id`'s turn ended. A review worker's verdict is
    /// recorded on the work it reviewed, and requested changes go back to
    /// the author. Then stages are refreshed.
    pub fn after_turn(&self, session_id: &str) -> Result<Outcome, String> {
        let mut outcome = Outcome::default();
        let worker = self.worker(session_id)?;
        if let Some(author) = worker.reviews.clone() {
            self.record_verdict(&worker, &author, &mut outcome)?;
            self.refresh(&author, &mut outcome)?;
        }
        self.refresh(session_id, &mut outcome)?;
        Ok(outcome)
    }

    fn record_verdict(&self, reviewer: &WorkerInfo, author: &str, outcome: &mut Outcome) -> Result<(), String> {
        let reply = last_reply(&self.control.transcript(&reviewer.id)?);
        let Some(verdict) = parse_verdict(&reply) else {
            if let Some(id) = &reviewer.orchestrator_id {
                let key = format!("review: {}", reviewer.id);
                let at = now();
                self.ledgers.update(id, |l| {
                    Ok(l.upsert_approval(&key, "A review ended without a verdict line", None, Some(&reviewer.id), &at))
                })?;
            }
            return Ok(());
        };
        let Readiness::Ready { head } = self.control.work_place(author)?.readiness else {
            return Ok(());
        };
        let review = Review { verdict, head, reviewer: reviewer.id.clone(), at: now() };
        self.work.update(author, |s| s.review = Some(review))?;
        if verdict == Verdict::ChangesRequested {
            outcome.messages.push(Message {
                session_id: author.to_string(),
                text: format!("A review asked for changes. Its findings:\n\n{}", reply.trim()),
                orchestrator_id: reviewer.orchestrator_id.clone().unwrap_or_default(),
                from: self.name_of(reviewer.orchestrator_id.as_deref()),
            });
        }
        Ok(())
    }

    /// Run `orchestrator`'s check command for `worker`'s project in its
    /// worktree, and record the result against its current head.
    pub fn run_checks(&self, orchestrator: &Orchestrator, worker: &WorkerInfo) -> Result<(CheckRun, Outcome), String> {
        let command = orchestrator.check_commands.get(&worker.project).ok_or(
            "No check command is set for this project. Ask the user to set one in the orchestrator's settings.",
        )?;
        let place = self.control.work_place(&worker.id)?;
        let head = Repo::open(&place.worktree)?.head()?;
        let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S");
        let log = self.records.folder(&orchestrator.id)?.join("checks").join(format!("{}-{}.log", worker.id, stamp));
        let run = run_check(command, &place.worktree, &log, CHECK_LIMIT)?;
        let checks = Checks { passed: run.passed, head, summary: run.summary.clone(), at: now() };
        self.work.update(&worker.id, |s| s.checks = Some(checks))?;
        let mut outcome = Outcome::default();
        self.refresh(&worker.id, &mut outcome)?;
        Ok((run, outcome))
    }

    /// Merge `worker`'s branch into its target in the main checkout, if
    /// the policy and the engine's own checks allow. "Already merged" is a
    /// success. A conflict is recorded and sent back to the author.
    pub fn merge(&self, orchestrator: &Orchestrator, worker: &WorkerInfo) -> (Result<String, Refused>, Outcome) {
        let mut outcome = Outcome::default();
        let result = self.try_merge(orchestrator, worker, &mut outcome);
        (result, outcome)
    }

    fn try_merge(&self, orchestrator: &Orchestrator, worker: &WorkerInfo, outcome: &mut Outcome) -> Result<String, Refused> {
        let other = Refused::Other;
        let place = self.control.work_place(&worker.id).map_err(other)?;
        let branch = place.branch.clone().ok_or_else(|| other("The worker is not on a branch, so there is nothing to merge.".into()))?;
        let target = place.target.clone().ok_or_else(|| other("The project has no main branch to merge into.".into()))?;
        let main = Repo::open(&place.main_checkout).map_err(other)?;
        let head = main.branch_head(&branch).map_err(other)?;
        if main.contains(&target, &head).map_err(other)? {
            let merged = Merged { into: target.clone(), commit: head, at: now() };
            self.work.update(&worker.id, |s| s.merged = Some(merged)).map_err(other)?;
            self.refresh(&worker.id, outcome).map_err(other)?;
            return Ok(format!("Already merged into {}.", target));
        }
        let state = self.work.read(&worker.id).map_err(other)?;
        let conflicts = main.conflicts(&target, &branch).map_err(other)?;
        let facts = MergeFacts {
            started_by_an_orchestrator: worker.orchestrator_id.is_some(),
            mode: worker.permission_mode,
            target: target.clone(),
            approved: state.approved(&head),
            checks_passed: state.checks_passed(&head),
            conflicts: conflicts.clone(),
        };
        if let Err(refusal) = policy::check_merge(&orchestrator.policy, &facts) {
            if refusal.rule == "merge.when.conflicts" {
                self.send_back_conflict(orchestrator, worker, &head, &target, conflicts, outcome).map_err(other)?;
            }
            return Err(Refused::Policy(refusal));
        }
        if worker.activity == Some(crate::agent_sessions::activity::SessionActivity::Working) {
            return Err(other("The worker is mid-turn. Merge once its turn ends.".into()));
        }
        match main.current_branch().map_err(other)? {
            Some(checked_out) if checked_out == target => {}
            Some(checked_out) => {
                return Err(other(format!("The main checkout is on {}, not {}, so nothing was merged.", checked_out, target)))
            }
            None => return Err(other("The main checkout is not on a branch, so nothing was merged.".into())),
        }
        if main.tracked_changes().map_err(other)? > 0 {
            return Err(other("The main checkout has uncommitted changes, so nothing was merged.".into()));
        }
        let message = format!("Merge {} (by orchestrator {})", branch, orchestrator.name);
        let commit = main.merge(&branch, &message).map_err(other)?;
        let merged = Merged { into: target.clone(), commit: commit.clone(), at: now() };
        self.work.update(&worker.id, |s| s.merged = Some(merged)).map_err(other)?;
        self.refresh(&worker.id, outcome).map_err(other)?;
        if let Err(e) = self.advance_queue(orchestrator, worker, &target, outcome) {
            eprintln!("[automatic] could not move the merge queue on after {}: {}", worker.id, e);
        }
        Ok(format!("Merged {} into {} as {}.", branch, target, &commit[..commit.len().min(8)]))
    }

    fn send_back_conflict(
        &self,
        orchestrator: &Orchestrator,
        worker: &WorkerInfo,
        head: &str,
        target: &str,
        files: Vec<String>,
        outcome: &mut Outcome,
    ) -> Result<(), String> {
        let text = format!(
            "Your branch conflicts with {}{}. Rebase it on {} and resolve the conflicts, then commit.",
            target,
            if files.is_empty() { String::new() } else { format!(" in: {}", files.join(", ")) },
            target
        );
        let conflict = Conflict { head: head.to_string(), target: target.to_string(), files, at: now() };
        self.work.update(&worker.id, |s| s.conflict = Some(conflict))?;
        outcome.messages.push(Message {
            session_id: worker.id.clone(),
            text,
            orchestrator_id: orchestrator.id.clone(),
            from: orchestrator.name.clone(),
        });
        self.refresh(&worker.id, outcome)
    }

    /// After a merge into `target`: rebase the next approved item of the
    /// same project onto it and check it again. Only an item that is not
    /// mid-turn and has a clean worktree is touched.
    fn advance_queue(&self, orchestrator: &Orchestrator, merged: &WorkerInfo, target: &str, outcome: &mut Outcome) -> Result<(), String> {
        let mut candidates: Vec<WorkerInfo> = self
            .control
            .workers()?
            .into_iter()
            .filter(|w| w.id != merged.id && w.project == merged.project && w.orchestrator_id.is_some() && w.reviews.is_none())
            .filter(|w| w.activity != Some(crate::agent_sessions::activity::SessionActivity::Working))
            .collect();
        candidates.sort_by(|a, b| a.updated_at.cmp(&b.updated_at));
        for next in candidates {
            let state = self.work.read(&next.id)?;
            let approved = state.review.as_ref().is_some_and(|r| r.verdict == Verdict::Approved);
            if !approved || state.merged.is_some() {
                continue;
            }
            let place = self.control.work_place(&next.id)?;
            if !matches!(place.readiness, Readiness::Ready { .. }) || place.target.as_deref() != Some(target) {
                continue;
            }
            let worktree = Repo::open(&place.worktree)?;
            if worktree.tracked_changes()? > 0 {
                continue;
            }
            let old_head = worktree.head()?;
            match worktree.rebase(target)? {
                Rebased::Conflict => self.send_back_conflict(orchestrator, &next, &old_head, target, Vec::new(), outcome)?,
                Rebased::Done { head } => {
                    // A clean rebase changes no line of the work, so the
                    // approval carries to the new head. Checks run again.
                    self.work.update(&next.id, |s| {
                        if let Some(review) = s.review.as_mut().filter(|r| r.head == old_head) {
                            review.head = head.clone();
                        }
                    })?;
                    if orchestrator.check_commands.contains_key(&next.project) {
                        let (_, checked) = self.run_checks(orchestrator, &next)?;
                        outcome.moves.extend(checked.moves);
                    } else {
                        self.refresh(&next.id, outcome)?;
                    }
                }
            }
            return Ok(());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_sessions::events::SessionEvent;
    use crate::orchestrators::control::WorkPlace;
    use crate::orchestrators::record::Preset;
    use crate::orchestrators::repo::tests::{commit, git, repo_with_worktree};
    use crate::orchestrators::tools::tests::{fixture_with, my_worker, FakeControl, Fixture, ORCH};

    const AUTHOR: &str = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";
    const REVIEWER: &str = "7b1c0f2e-9a4d-4c3e-8f21-5d6e7a8b9c0d";

    fn engine(f: &Fixture) -> Engine {
        Engine::new(f.control.clone(), f.records.clone(), f.ledgers.clone(), WorkStore::at(f._dir.path().join("work")))
    }

    fn place(main: &std::path::Path, wt: &std::path::Path, readiness: Readiness) -> WorkPlace {
        WorkPlace {
            worktree: wt.to_path_buf(),
            branch: Some("work".into()),
            main_checkout: main.to_path_buf(),
            target: Some("main".into()),
            readiness,
        }
    }

    fn merge_queue(f: &Fixture) -> Orchestrator {
        let mut o = f.records.load(ORCH).unwrap();
        o.check_commands.insert("p".into(), "true".into());
        f.records.save(&o).unwrap();
        o
    }

    #[test]
    fn a_review_verdict_moves_work_and_requested_changes_go_back_to_the_author() {
        let f = fixture_with(FakeControl::with_projects(&["p"]), Preset::Reviewer);
        f.control.workers.lock().unwrap().push(my_worker(AUTHOR, "p"));
        let mut reviewer = my_worker(REVIEWER, "p");
        reviewer.reviews = Some(AUTHOR.into());
        f.control.workers.lock().unwrap().push(reviewer);
        let ready = Readiness::Ready { head: "h1".into() };
        f.control.places.lock().unwrap().insert(AUTHOR.into(), place(std::path::Path::new("/m"), std::path::Path::new("/w"), ready));
        let engine = engine(&f);

        let moved = engine.after_turn(AUTHOR).unwrap();
        assert_eq!(moved.moves[0].stage, Stage::Review, "a turn ended with the branch ready");
        assert!(engine.after_turn(AUTHOR).unwrap().moves.is_empty(), "no move when nothing changed");

        f.control.transcripts.lock().unwrap().insert(
            REVIEWER.into(),
            vec![SessionEvent::TurnStarted, SessionEvent::MessageChunk { text: "Add a test.\nVERDICT: changes_requested".into() }],
        );
        let outcome = engine.after_turn(REVIEWER).unwrap();
        assert_eq!(outcome.moves[0].stage, Stage::Waiting);
        assert_eq!(outcome.messages[0].session_id, AUTHOR);
        assert!(outcome.messages[0].text.contains("Add a test."));

        f.control.transcripts.lock().unwrap().insert(
            REVIEWER.into(),
            vec![SessionEvent::TurnStarted, SessionEvent::MessageChunk { text: "Good.\nVERDICT: approved".into() }],
        );
        let outcome = engine.after_turn(REVIEWER).unwrap();
        assert_eq!(outcome.moves[0].stage, Stage::Review, "approved, but checks have not passed");
        assert!(outcome.messages.is_empty());
        engine.work.update(AUTHOR, |s| s.checks = Some(Checks { passed: true, head: "h1".into(), summary: "".into(), at: "t".into() })).unwrap();
        let mut outcome = Outcome::default();
        engine.refresh(AUTHOR, &mut outcome).unwrap();
        assert_eq!(outcome.moves[0].stage, Stage::MergeQueue);
    }

    /// A merge queue fixture over a real repository: the author worker is
    /// on branch `work` in a worktree beside the main checkout.
    fn queue_with_repo() -> (Fixture, Engine, tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let f = fixture_with(FakeControl::with_projects(&["p"]), Preset::MergeQueue);
        let (tmp, main, wt) = repo_with_worktree();
        commit(&wt, "b.txt", "work\n");
        let head = git(&wt, &["rev-parse", "HEAD"]);
        f.control.workers.lock().unwrap().push(my_worker(AUTHOR, "p"));
        f.control.places.lock().unwrap().insert(AUTHOR.into(), place(&main, &wt, Readiness::Ready { head: head.clone() }));
        let engine = engine(&f);
        engine
            .work
            .update(AUTHOR, |s| {
                s.review = Some(Review { verdict: Verdict::Approved, head: head.clone(), reviewer: REVIEWER.into(), at: "t".into() });
                s.checks = Some(Checks { passed: true, head: head.clone(), summary: "".into(), at: "t".into() });
            })
            .unwrap();
        (f, engine, tmp, main, wt)
    }

    #[test]
    fn a_merge_lands_once_and_a_repeat_says_already_merged() {
        if crate::core::git_guard::git_install().is_none() {
            return;
        }
        let (f, engine, _tmp, main, _wt) = queue_with_repo();
        let o = merge_queue(&f);
        let worker = f.control.workers.lock().unwrap()[0].clone();
        let (result, outcome) = engine.merge(&o, &worker);
        assert!(result.unwrap().starts_with("Merged work into main"));
        assert_eq!(outcome.moves.last().unwrap().stage, Stage::Done);
        assert!(git(&main, &["log", "--oneline", "-1"]).contains("Merge work"));
        let (again, _) = engine.merge(&o, &worker);
        assert_eq!(again.unwrap(), "Already merged into main.");
    }

    #[test]
    fn a_dirty_main_checkout_or_a_missing_approval_is_refused() {
        if crate::core::git_guard::git_install().is_none() {
            return;
        }
        let (f, engine, _tmp, main, _wt) = queue_with_repo();
        let o = merge_queue(&f);
        let worker = f.control.workers.lock().unwrap()[0].clone();
        std::fs::write(main.join("a.txt"), "edited by the user\n").unwrap();
        let (result, _) = engine.merge(&o, &worker);
        assert_eq!(result.unwrap_err(), Refused::Other("The main checkout has uncommitted changes, so nothing was merged.".into()));
        assert_eq!(std::fs::read_to_string(main.join("a.txt")).unwrap(), "edited by the user\n", "the user's change is untouched");

        engine.work.update(AUTHOR, |s| s.review = None).unwrap();
        let (result, _) = engine.merge(&o, &worker);
        assert!(matches!(result, Err(Refused::Policy(r)) if r.rule == "merge.when.review"));

        let user_session = crate::orchestrators::tools::tests::worker(AUTHOR, "p");
        let (result, _) = engine.merge(&o, &user_session);
        assert!(matches!(result, Err(Refused::Policy(r)) if r.rule == "act_on_user_sessions"));
    }

    #[test]
    fn a_conflict_is_refused_recorded_and_sent_back_to_the_author() {
        if crate::core::git_guard::git_install().is_none() {
            return;
        }
        let (f, engine, _tmp, main, wt) = queue_with_repo();
        commit(&main, "b.txt", "main\n");
        let o = merge_queue(&f);
        let worker = f.control.workers.lock().unwrap()[0].clone();
        let (result, outcome) = engine.merge(&o, &worker);
        assert!(matches!(result, Err(Refused::Policy(r)) if r.rule == "merge.when.conflicts"));
        assert_eq!(outcome.messages[0].session_id, AUTHOR);
        assert!(outcome.messages[0].text.contains("b.txt"), "{}", outcome.messages[0].text);
        assert_eq!(outcome.moves.last().unwrap().stage, Stage::Waiting, "back with the author");
        assert!(engine.work.read(AUTHOR).unwrap().conflict.is_some());
        assert_eq!(git(&wt, &["status", "--porcelain"]), "", "nothing was resolved for the author");
    }

    #[test]
    fn after_a_merge_the_next_approved_item_is_rebased_and_checked() {
        if crate::core::git_guard::git_install().is_none() {
            return;
        }
        let (f, engine, tmp, main, _wt) = queue_with_repo();
        let o = merge_queue(&f);
        // A second worker on branch `next`, approved on its old head.
        let root = tmp.path().canonicalize().unwrap();
        git(&main, &["worktree", "add", "-q", "-b", "next", "../next"]);
        let next_wt = root.join("next");
        commit(&next_wt, "c.txt", "next\n");
        let old_head = git(&next_wt, &["rev-parse", "HEAD"]);
        let mut next = my_worker(REVIEWER, "p");
        next.updated_at = "2026-12-12T11:00:00Z".into();
        f.control.workers.lock().unwrap().push(next);
        let next_place = WorkPlace { branch: Some("next".into()), ..place(&main, &next_wt, Readiness::Ready { head: old_head.clone() }) };
        f.control.places.lock().unwrap().insert(REVIEWER.into(), next_place);
        engine
            .work
            .update(REVIEWER, |s| s.review = Some(Review { verdict: Verdict::Approved, head: old_head.clone(), reviewer: "r".into(), at: "t".into() }))
            .unwrap();

        let worker = f.control.workers.lock().unwrap()[0].clone();
        engine.merge(&o, &worker).0.unwrap();
        let new_head = git(&next_wt, &["rev-parse", "HEAD"]);
        assert_ne!(new_head, old_head, "the next item was rebased");
        let state = engine.work.read(REVIEWER).unwrap();
        assert_eq!(state.review.unwrap().head, new_head, "the approval carries over a clean rebase");
        assert!(state.checks.unwrap().passed, "checks ran again on the new head");
    }
}
