use super::*;
use std::path::PathBuf;
use std::process::Command;

use crate::agent_sessions::transcript::SessionRepository;
use crate::agent_sessions::AgentKind;
use crate::core::git_guard::git_available;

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

/// [`git`], with what it writes dated `at`.
fn git_at(dir: &Path, at: DateTime<Utc>, args: &[&str]) {
    let status = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
        .args(args)
        .env("GIT_COMMITTER_DATE", at.to_rfc3339())
        .current_dir(dir)
        .status()
        .expect("git");
    assert!(status.success(), "git {args:?}");
}

/// A time in whole seconds, as git keeps it.
fn seconds_from_now(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(Utc::now().timestamp() + seconds, 0).unwrap()
}

/// A repository on `main` in `root`, with one commit.
fn init(root: &Path) {
    std::fs::create_dir_all(root).unwrap();
    git(root, &["init", "-q", "-b", "main"]);
    std::fs::write(root.join(".gitignore"), ".automatic/\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "init"]);
}

/// A project with a session in a worktree on `session/one`.
struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    wt: PathBuf,
    record: SessionRecord,
    project: Project,
}

const BRANCH: &str = "session/one";

impl Fixture {
    fn new() -> Option<Self> {
        if !git_available() {
            return None;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap().join("app");
        init(&root);
        let wt = root.join(".automatic/worktrees/session-one");
        git(&root, &["worktree", "add", "-q", "-b", BRANCH, &wt.to_string_lossy()]);
        // As in the app, the worktree is made first.
        let record = SessionRecord { worktree_branch: Some(BRANCH.into()), started_at: seconds_from_now(0).to_rfc3339(), ..record(&wt) };
        let project = Project { name: "demo".into(), directory: root.to_string_lossy().into_owned(), ..Default::default() };
        Some(Self { _dir: dir, root, wt, record, project })
    }

    fn commit(&self, name: &str) {
        commit(&self.wt, name);
    }

    fn merge(&self, args: &[&str]) {
        git(&self.root, &[&["merge", "-q"][..], args].concat());
    }

    /// Remove the worktree and its branch, merged or not.
    fn clean_up(&self) {
        git(&self.root, &["worktree", "remove", "--force", &self.wt.to_string_lossy()]);
        git(&self.root, &["branch", "-q", "-D", BRANCH]);
    }

    /// Make the worktree and its branch again from `main`, as a resume does.
    fn restore(&self, at: DateTime<Utc>) {
        git_at(&self.root, at, &["worktree", "add", "-q", "-b", BRANCH, &self.wt.to_string_lossy(), "main"]);
    }

    fn merge_at(&self, at: DateTime<Utc>) {
        git_at(&self.root, at, &["merge", "-q", "--no-ff", "--no-edit", BRANCH]);
    }

    fn work(&self, events: &[SessionEvent]) -> SessionWork {
        session_work(&self.record, &self.project, || Ok(events.to_vec()))
    }

    fn state(&self) -> WorkState {
        self.work(&[]).state
    }
}

fn record(folder: &Path) -> SessionRecord {
    let choice = Default::default();
    SessionRecord::new("s1", AgentKind::Claude, "demo", &folder.to_string_lossy(), &choice, Default::default(), "2026-01-01T00:00:00Z")
}

fn commit(dir: &Path, name: &str) {
    std::fs::write(dir.join(name), name).unwrap();
    git(dir, &["add", name]);
    git(dir, &["commit", "-q", "-m", name]);
}

fn just_now(at: Option<DateTime<Utc>>) -> bool {
    at.is_some_and(|at| (Utc::now() - at).num_seconds().abs() < 300)
}

fn state(state: NextStepState) -> SessionEvent {
    SessionEvent::WorkStateChanged { state }
}

fn acted(action: SessionGitAction, branch: &str, commit: &str) -> SessionEvent {
    SessionEvent::GitActed { action, branch: Some(branch.into()), into: Some("main".into()), commit: Some(commit.into()), note: None }
}

/// A session over new repositories `names` in `holder`, each with a worktree
/// on [`BRANCH`], and its project.
fn session_set(holder: &Path, names: &[&str]) -> (SessionRecord, Project) {
    let set = holder.join(".automatic/worktrees/.sets/one");
    let mut record = record(&set);
    for name in names {
        init(&holder.join(name));
        let wt = set.join(name);
        git(&holder.join(name), &["worktree", "add", "-q", "-b", BRANCH, &wt.to_string_lossy()]);
        record.repositories.push(SessionRepository {
            name: name.to_string(),
            folder: wt.to_string_lossy().into_owned(),
            branch: Some(BRANCH.into()),
            start_branch: None,
            other_branch: None,
            head_at_start: None,
            dirty_at_start: None,
        });
    }
    record.started_at = seconds_from_now(0).to_rfc3339();
    let project = Project { name: "demo".into(), directory: holder.to_string_lossy().into_owned(), ..Default::default() };
    (record, project)
}

fn restored() -> SessionEvent {
    SessionEvent::WorktreeRestored { branch: BRANCH.into(), branch_recreated: true, warnings: Vec::new() }
}

/// The commit `main` is at.
fn main_head(f: &Fixture) -> String {
    git(&f.root, &["rev-parse", "main"])
}

/// A session whose unmerged work was thrown away with its branch, and that
/// was then resumed on a new one.
fn resumed_after_loss() -> Option<Fixture> {
    let f = Fixture::new()?;
    f.commit("a");
    f.clean_up();
    f.restore(seconds_from_now(60));
    Some(f)
}

/// [`resumed_after_loss`], with new work that is merged, and that merge as
/// the session records it.
fn resumed_and_merged() -> Option<(Fixture, SessionEvent)> {
    let f = resumed_after_loss()?;
    f.commit("b");
    f.merge_at(seconds_from_now(120));
    let merge = acted(SessionGitAction::Merge, BRANCH, &main_head(&f));
    Some((f, merge))
}

#[test]
fn lost_work_is_unknown_after_a_resume_with_nothing_new() {
    let Some(f) = resumed_after_loss() else { return };
    // A resume that stopped for a trust review left no event.
    for events in [vec![restored()], vec![]] {
        assert_eq!(f.work(&events).state, WorkState::Unknown, "{events:?}");
    }
}

#[test]
fn lost_work_is_unknown_while_the_new_branch_is_merged() {
    let Some((f, merge)) = resumed_and_merged() else { return };
    for events in [vec![restored()], vec![restored(), merge.clone()], vec![], vec![merge]] {
        assert_eq!(f.work(&events).state, WorkState::Unknown, "{events:?}");
    }
}

#[test]
fn lost_work_is_unknown_once_the_merged_new_branch_is_cleaned_up() {
    let Some((f, merge)) = resumed_and_merged() else { return };
    f.clean_up();
    for events in [vec![restored()], vec![restored(), merge]] {
        assert_eq!(f.work(&events).state, WorkState::Unknown, "{events:?}");
    }
}

#[test]
fn lost_work_is_unknown_when_the_new_branch_is_renamed() {
    let Some((f, _)) = resumed_and_merged() else { return };
    git(&f.wt, &["branch", "-m", "feature/z"]);
    assert_eq!(f.work(&[restored()]).state, WorkState::Unknown);
}

#[test]
fn lost_work_is_unknown_when_the_new_branch_is_gone_and_another_is_checked_out() {
    let Some((f, merge)) = resumed_and_merged() else { return };
    git(&f.wt, &["checkout", "-q", "-b", "feature/y"]);
    git(&f.root, &["branch", "-q", "-D", BRANCH]);
    assert_eq!(f.work(&[restored(), merge]).state, WorkState::Unknown);
}

#[test]
fn work_merged_before_a_resume_stays_merged() {
    let Some(f) = Fixture::new() else { return };
    let (first, second) = (seconds_from_now(10), seconds_from_now(120));
    f.commit("a");
    f.merge_at(first);
    let merge = || acted(SessionGitAction::Merge, BRANCH, &main_head(&f));
    let mut events = vec![merge()];
    f.clean_up();
    f.restore(seconds_from_now(60));
    events.push(restored());
    f.commit("b");
    assert_eq!(f.work(&events).state, WorkState::Unmerged);
    f.merge_at(second);
    for events in [&events[..], &[restored()], &[]] {
        assert_eq!(f.work(events), merged_at(Some(second)), "{events:?}");
    }
    events.push(merge());
    f.clean_up();
    assert_eq!(f.work(&events), merged_at(Some(second)));
}

#[test]
fn a_resume_with_no_new_work_keeps_the_earlier_merge() {
    let Some(f) = Fixture::new() else { return };
    let first = seconds_from_now(10);
    f.commit("a");
    f.merge_at(first);
    f.clean_up();
    f.restore(seconds_from_now(60));
    assert_eq!(f.work(&[restored()]), merged_at(Some(first)));
}

#[test]
fn one_proof_never_covers_two_versions_of_a_branch() {
    let Some(f) = Fixture::new() else { return };
    f.commit("a");
    f.merge_at(seconds_from_now(10));
    let recorded = acted(SessionGitAction::Merge, BRANCH, &main_head(&f));
    f.clean_up();
    f.restore(seconds_from_now(60));
    f.commit("b");
    f.clean_up();
    assert_eq!(f.work(&[recorded.clone(), restored()]).state, WorkState::Unknown, "the second version is lost");
    f.restore(seconds_from_now(120));
    for events in [vec![restored(), restored()], vec![recorded, restored(), restored()]] {
        assert_eq!(f.work(&events).state, WorkState::Unknown, "a third one is there: {events:?}");
    }
}

#[test]
fn a_repository_added_later_is_not_taken_for_a_resumed_one() {
    if !git_available() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let holder = std::fs::canonicalize(dir.path()).unwrap();
    let (mut record, project) = session_set(&holder, &["api"]);
    let state = |record: &SessionRecord, events: &[SessionEvent]| session_work(record, &project, || Ok(events.to_vec())).state;
    let again = |name: &str| restored().in_repository(Some(name));
    assert_eq!(state(&record, &[]), WorkState::NoWork);
    record.started_at = seconds_from_now(-60).to_rfc3339();
    let added = SessionEvent::RepositoriesAdded { repositories: record.repositories.clone() };
    assert_eq!(state(&record, &[]), WorkState::Unknown, "its branch is newer than the session");
    assert_eq!(state(&record, &[added.clone()]), WorkState::NoWork);
    assert_eq!(state(&record, &[added.clone(), again("web")]), WorkState::NoWork, "another repository's");
    assert_eq!(state(&record, &[added, again("api")]), WorkState::Unknown);
}

#[test]
fn catching_up_with_main_after_the_merge_keeps_its_time() {
    for catch_up in [&["merge", "-q", "--ff-only", "main"][..], &["reset", "-q", "--hard", "main"]] {
        let Some(f) = Fixture::new() else { return };
        let merged = seconds_from_now(10);
        f.commit("a");
        f.merge_at(merged);
        git_at(&f.root, seconds_from_now(60), &["commit", "-q", "--allow-empty", "-m", "other"]);
        git(&f.wt, catch_up);
        assert_eq!(git(&f.wt, &["rev-parse", "HEAD"]), main_head(&f));
        assert_eq!(f.work(&[]), merged_at(Some(merged)), "{catch_up:?}");
    }
}

#[test]
fn a_merge_time_that_cannot_be_known_is_left_empty() {
    let Some(f) = Fixture::new() else { return };
    f.commit("a");
    f.merge_at(seconds_from_now(10));
    // Whose commit this is, the reflog does not say.
    git(&f.wt, &["merge", "-q", "--ff-only", &main_head(&f)]);
    assert_eq!(f.work(&[]), merged_at(None));
}

const OLD: &str = "feature/old";

/// A session that starts in an hour, in a worktree that has [`OLD`] checked
/// out, with one commit from now.
fn on_an_older_branch() -> Option<Fixture> {
    let mut f = Fixture::new()?;
    git(&f.wt, &["checkout", "-q", "-b", OLD]);
    f.commit("old");
    f.record.started_at = seconds_from_now(3600).to_rfc3339();
    Some(f)
}

fn merge_old(f: &Fixture, at: DateTime<Utc>) {
    git_at(&f.root, at, &["merge", "-q", "--no-ff", "--no-edit", OLD]);
}

fn commit_at(dir: &Path, name: &str, at: DateTime<Utc>) {
    std::fs::write(dir.join(name), name).unwrap();
    git(dir, &["add", name]);
    git_at(dir, at, &["commit", "-q", "-m", name]);
}

#[test]
fn a_branch_merged_before_the_session_is_not_its_work() {
    let Some(f) = on_an_older_branch() else { return };
    merge_old(&f, seconds_from_now(60));
    assert_eq!(f.work(&[]), SessionWork::of(WorkState::NoWork));
}

#[test]
fn older_merged_work_is_not_the_sessions_when_its_merge_is_amended() {
    let Some(f) = on_an_older_branch() else { return };
    merge_old(&f, seconds_from_now(60));
    git_at(&f.root, seconds_from_now(3700), &["commit", "-q", "--amend", "-m", "amended"]);
    assert_eq!(f.work(&[]), SessionWork::of(WorkState::NoWork));
}

#[test]
fn older_merged_work_is_not_the_sessions_when_it_is_merged_again() {
    let Some(f) = on_an_older_branch() else { return };
    merge_old(&f, seconds_from_now(60));
    git_at(&f.root, seconds_from_now(3700), &["reset", "-q", "--hard", "HEAD~1"]);
    merge_old(&f, seconds_from_now(3800));
    assert_eq!(f.work(&[]), SessionWork::of(WorkState::NoWork));
}

#[test]
fn older_work_is_unknown_when_the_commit_main_was_at_is_gone() {
    let Some(f) = on_an_older_branch() else { return };
    merge_old(&f, seconds_from_now(60));
    let merge = main_head(&f);
    git_at(&f.root, seconds_from_now(3700), &["commit", "-q", "--amend", "-m", "amended"]);
    std::fs::remove_file(f.root.join(".git/objects").join(&merge[..2]).join(&merge[2..])).unwrap();
    assert_eq!(f.state(), WorkState::Unknown);
}

#[test]
fn older_work_merged_during_the_session_is_merged() {
    let Some(f) = on_an_older_branch() else { return };
    let merged = seconds_from_now(3700);
    merge_old(&f, merged);
    assert_eq!(f.work(&[]), merged_at(Some(merged)));
}

#[test]
fn new_unmerged_work_on_an_older_merged_branch_is_unmerged() {
    let Some(f) = on_an_older_branch() else { return };
    merge_old(&f, seconds_from_now(60));
    commit_at(&f.wt, "new", seconds_from_now(3700));
    assert_eq!(f.state(), WorkState::Unmerged);
}

#[test]
fn new_merged_work_on_an_older_merged_branch_has_its_own_time() {
    let Some(f) = on_an_older_branch() else { return };
    merge_old(&f, seconds_from_now(60));
    commit_at(&f.wt, "new", seconds_from_now(3700));
    let merged = seconds_from_now(3800);
    merge_old(&f, merged);
    assert_eq!(f.work(&[]), merged_at(Some(merged)));
}

#[test]
fn older_work_is_unknown_when_git_does_not_say_when_main_got_it() {
    let Some(f) = on_an_older_branch() else { return };
    merge_old(&f, seconds_from_now(60));
    git(&f.root, &["reflog", "expire", "--expire=now", "refs/heads/main"]);
    assert_eq!(f.state(), WorkState::Unknown);
}

#[test]
fn older_work_is_unknown_when_a_later_move_may_have_added_more() {
    let Some(f) = on_an_older_branch() else { return };
    merge_old(&f, seconds_from_now(60));
    git(&f.wt, &["merge", "-q", "--ff-only", &main_head(&f)]);
    assert_eq!(f.state(), WorkState::Unknown);
}

#[test]
fn a_commit_in_the_second_the_session_started_is_its_work() {
    let Some(mut f) = Fixture::new() else { return };
    let second = seconds_from_now(3600);
    f.record.started_at = (second + chrono::Duration::milliseconds(900)).to_rfc3339();
    commit_at(&f.wt, "a", second);
    f.merge_at(second);
    assert_eq!(f.work(&[]), merged_at(Some(second)));
}

#[test]
fn a_merge_made_again_after_a_reset_has_the_second_time() {
    let Some(f) = Fixture::new() else { return };
    let second = seconds_from_now(30);
    f.commit("a");
    // Fast-forwards, so both merges leave main at the same commit.
    git_at(&f.root, seconds_from_now(10), &["merge", "-q", "--ff-only", BRANCH]);
    git_at(&f.root, seconds_from_now(20), &["reset", "-q", "--hard", "HEAD~1"]);
    git_at(&f.root, second, &["merge", "-q", "--ff-only", BRANCH]);
    assert_eq!(f.work(&[]), merged_at(Some(second)));
}

#[test]
fn the_merge_time_is_empty_when_main_had_the_work_as_far_back_as_git_knows() {
    let Some(f) = Fixture::new() else { return };
    f.commit("a");
    f.merge_at(seconds_from_now(10));
    git(&f.root, &["reflog", "expire", "--expire=now", "refs/heads/main"]);
    git(&f.root, &["commit", "-q", "--allow-empty", "-m", "later"]);
    assert_eq!(f.work(&[]), merged_at(None));
}

#[test]
fn work_in_a_worktree_is_read_as_it_goes() {
    let Some(f) = Fixture::new() else { return };
    assert_eq!(f.state(), WorkState::NoWork);
    std::fs::write(f.wt.join("a"), "a").unwrap();
    assert_eq!(f.state(), WorkState::Unmerged, "not committed");
    f.commit("a");
    assert_eq!(f.state(), WorkState::Unmerged, "not merged");
    commit(&f.root, "other");
    f.merge(&["--no-edit", BRANCH]);
    let work = f.work(&[]);
    assert_eq!(work.state, WorkState::Merged);
    assert!(just_now(work.merged_at));
    f.commit("b");
    assert_eq!(f.state(), WorkState::Unmerged, "more work after the merge");
}

#[test]
fn the_merge_time_is_when_main_first_had_the_work() {
    let Some(f) = Fixture::new() else { return };
    f.commit("a");
    let merge = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "merge", "-q", "--ff-only", BRANCH])
        .env("GIT_COMMITTER_DATE", "2026-06-01T10:00:00Z")
        .current_dir(&f.root)
        .status()
        .unwrap();
    assert!(merge.success());
    commit(&f.root, "later");
    assert_eq!(f.work(&[]).merged_at.unwrap().to_rfc3339(), "2026-06-01T10:00:00+00:00");
}

#[test]
fn a_branch_that_only_caught_up_with_main_has_no_work() {
    let Some(f) = Fixture::new() else { return };
    commit(&f.root, "other");
    git(&f.wt, &["merge", "-q", "--ff-only", "main"]);
    assert_eq!(f.state(), WorkState::NoWork);
}

#[test]
fn commits_a_reset_took_off_the_branch_are_unknown() {
    for keep in [true, false] {
        let Some(f) = Fixture::new() else { return };
        f.commit("a");
        if keep {
            git(&f.wt, &["branch", "feature/y"]);
        }
        git(&f.wt, &["reset", "-q", "--hard", "main"]);
        assert_eq!(f.state(), WorkState::Unknown, "on another branch: {keep}");
        // Later work that is merged does not hide them.
        f.commit("b");
        f.merge(&["--ff-only", BRANCH]);
        assert_eq!(f.state(), WorkState::Unknown, "on another branch: {keep}");
    }
}

#[test]
fn work_discarded_by_a_reset_is_unknown_after_clean_up_too() {
    let Some(f) = Fixture::new() else { return };
    f.commit("a");
    git(&f.wt, &["reset", "-q", "--hard", "main"]);
    f.clean_up();
    let events = [state(NextStepState::Unmerged), state(NextStepState::Merged), state(NextStepState::Finished)];
    assert_eq!(f.work(&events).state, WorkState::Unknown);
}

#[test]
fn rewritten_work_is_unknown_even_when_main_has_it() {
    for rewrite in [&["commit", "-q", "--amend", "-m", "a2"][..], &["rebase", "-q", "main"]] {
        let Some(f) = Fixture::new() else { return };
        f.commit("a");
        commit(&f.root, "other");
        git(&f.wt, rewrite);
        assert_eq!(f.state(), WorkState::Unmerged, "{rewrite:?}");
        f.merge(&["--no-edit", BRANCH]);
        assert_eq!(f.state(), WorkState::Unknown, "{rewrite:?}");
    }
}

#[test]
fn a_branch_with_no_reflog_is_unknown() {
    let Some(f) = Fixture::new() else { return };
    f.commit("a");
    f.merge(&["--ff-only", BRANCH]);
    git(&f.wt, &["checkout", "-q", "-b", "feature/z"]);
    git(&f.root, &["reflog", "expire", "--expire=now", &format!("refs/heads/{BRANCH}")]);
    assert_eq!(f.state(), WorkState::Unknown);
}

#[test]
fn edits_discarded_before_any_commit_never_read_as_merged() {
    let Some(f) = Fixture::new() else { return };
    std::fs::write(f.wt.join("a"), "a").unwrap();
    assert_eq!(f.state(), WorkState::Unmerged);
    std::fs::remove_file(f.wt.join("a")).unwrap();
    commit(&f.root, "other");
    git(&f.wt, &["merge", "-q", "--ff-only", "main"]);
    assert_eq!(f.state(), WorkState::NoWork);
    f.clean_up();
    let events = [state(NextStepState::Uncommitted), state(NextStepState::Merged), state(NextStepState::Finished)];
    assert_eq!(f.work(&events).state, WorkState::Unknown);
}

#[test]
fn the_first_branch_counts_while_another_is_checked_out() {
    let Some(f) = Fixture::new() else { return };
    f.commit("a");
    git(&f.wt, &["checkout", "-q", "-b", "feature/z", "main"]);
    assert_eq!(f.state(), WorkState::Unmerged, "feature/z has no work, and the first branch has");
    commit(&f.wt, "z");
    f.merge(&["--ff-only", "feature/z"]);
    assert_eq!(f.state(), WorkState::Unmerged, "only feature/z is merged");
    f.merge(&["--no-edit", BRANCH]);
    assert_eq!(f.state(), WorkState::Merged);
    git(&f.root, &["branch", "-q", "-D", BRANCH]);
    assert_eq!(f.state(), WorkState::Merged, "the reflog of main proves it");
}

#[test]
fn a_first_branch_that_was_thrown_away_is_unknown_and_a_renamed_one_is_the_same() {
    let Some(f) = Fixture::new() else { return };
    f.commit("a");
    git(&f.wt, &["checkout", "-q", "-b", "feature/z", "main"]);
    git(&f.root, &["branch", "-q", "-D", BRANCH]);
    commit(&f.wt, "z");
    f.merge(&["--ff-only", "feature/z"]);
    assert_eq!(f.state(), WorkState::Unknown);

    let Some(f) = Fixture::new() else { return };
    f.commit("a");
    git(&f.wt, &["branch", "-m", "feature/z"]);
    f.merge(&["--ff-only", "feature/z"]);
    assert_eq!(f.state(), WorkState::Merged);
}

#[test]
fn a_removed_branch_that_was_merged_is_proved_by_the_reflog() {
    let message = format!("Merge branch '{BRANCH}' into main");
    let by_orchestrator = format!("Merge {BRANCH} (by orchestrator Builder)");
    for how in ["branch", "fast-forward", "commit", "orchestrator"] {
        let Some(f) = Fixture::new() else { return };
        f.commit("a");
        let head = git(&f.wt, &["rev-parse", "HEAD"]);
        match how {
            "branch" => f.merge(&["--no-ff", "--no-edit", BRANCH]),
            "fast-forward" => f.merge(&["--ff-only", BRANCH]),
            "commit" => f.merge(&["--no-ff", "-m", &message, &head]),
            _ => f.merge(&["--no-ff", "-m", &by_orchestrator, &head]),
        }
        f.clean_up();
        let work = f.work(&[]);
        assert_eq!(work.state, WorkState::Merged, "{how}");
        assert!(just_now(work.merged_at), "{how}");
    }
}

#[test]
fn a_branch_deleted_without_a_merge_is_unknown_and_never_merged() {
    let Some(f) = Fixture::new() else { return };
    f.commit("a");
    // Another session's merge, whose branch name starts the same way.
    git(&f.root, &["branch", "session/one-more", BRANCH]);
    git(&f.root, &["commit", "-q", "--allow-empty", "-m", &format!("Merge branch '{BRANCH}'")]);
    f.merge(&["--no-ff", "--no-edit", "session/one-more"]);
    git(&f.root, &["reset", "-q", "--hard", "HEAD~2"]);
    f.clean_up();
    assert_eq!(f.state(), WorkState::Unknown);
    // What the session recorded before does not prove a merge either.
    for events in [
        vec![state(NextStepState::Unmerged), state(NextStepState::Finished)],
        vec![state(NextStepState::Merged)],
        vec![state(NextStepState::Uncommitted), state(NextStepState::Merged)],
        vec![state(NextStepState::Unmerged), state(NextStepState::Merged), state(NextStepState::Finished)],
        vec![acted(SessionGitAction::Merge, "session/two", "c1")],
        vec![acted(SessionGitAction::Push, BRANCH, "c1")],
    ] {
        assert_eq!(f.work(&events), SessionWork::of(WorkState::Unknown), "{events:?}");
    }
}

#[test]
fn a_merge_that_was_undone_proves_nothing() {
    let Some(f) = Fixture::new() else { return };
    f.commit("a");
    let head = git(&f.wt, &["rev-parse", "HEAD"]);
    f.merge(&["--ff-only", BRANCH]);
    git(&f.root, &["reset", "-q", "--hard", "HEAD~1"]);
    f.clean_up();
    let states = || vec![state(NextStepState::Unmerged), state(NextStepState::Merged)];
    for events in [vec![acted(SessionGitAction::Merge, BRANCH, &head)], states(), [states(), vec![acted(SessionGitAction::Merge, BRANCH, &head)]].concat()] {
        assert_eq!(f.work(&events), SessionWork::of(WorkState::Unknown), "{events:?}");
    }
}

#[test]
fn a_merge_before_the_session_started_proves_nothing() {
    let Some(mut f) = Fixture::new() else { return };
    f.commit("a");
    f.merge(&["--ff-only", BRANCH]);
    f.clean_up();
    f.record.started_at = (Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
    assert_eq!(f.state(), WorkState::Unknown);
}

#[test]
fn a_squash_merge_leaves_no_proof() {
    let Some(f) = Fixture::new() else { return };
    f.commit("a");
    f.merge(&["--squash", BRANCH]);
    git(&f.root, &["commit", "-q", "-m", "squashed"]);
    assert_eq!(f.state(), WorkState::Unmerged, "while the branch is there");
    f.clean_up();
    assert_eq!(f.state(), WorkState::Unknown);
}

#[test]
fn the_sessions_own_record_proves_a_merge_the_reflog_no_longer_has() {
    let Some(mut f) = Fixture::new() else { return };
    f.commit("a");
    let head = git(&f.wt, &["rev-parse", "HEAD"]);
    f.merge(&["--ff-only", BRANCH]);
    f.clean_up();
    git(&f.root, &["reflog", "expire", "--expire=now", "--all"]);
    assert_eq!(f.state(), WorkState::Unknown, "nothing else proves it");
    assert_eq!(f.work(&[acted(SessionGitAction::Merge, BRANCH, &head)]), SessionWork::of(WorkState::Merged), "no time");
    f.record.work_state = Some(NextStepState::Merged);
    assert_eq!(f.work(&[state(NextStepState::Unmerged), state(NextStepState::Merged)]).state, WorkState::Unknown, "a state alone is no proof");
}

#[test]
fn a_record_that_cannot_be_read_is_unknown() {
    let Some(f) = Fixture::new() else { return };
    f.clean_up();
    assert_eq!(session_work(&f.record, &f.project, || Err("damaged".into())).state, WorkState::Unknown);
    std::fs::write(f.root.join(".git/config"), "[broken").unwrap();
    assert_eq!(f.state(), WorkState::Unknown);
}

#[test]
fn another_branch_of_the_session_needs_its_own_proof() {
    let Some(mut f) = Fixture::new() else { return };
    f.commit("a");
    f.merge(&["--ff-only", BRANCH]);
    git(&f.root, &["branch", "feature/y", BRANCH]);
    f.clean_up();
    f.record.worktree_other_branch = Some("feature/y".into());
    assert_eq!(f.state(), WorkState::Merged, "it is there, and main has it");
    git(&f.root, &["branch", "-q", "-D", "feature/y"]);
    assert_eq!(f.state(), WorkState::Unknown);
}

#[test]
fn work_after_a_recorded_merge_takes_its_proof_away() {
    let merge = || acted(SessionGitAction::Merge, BRANCH, "c1");
    let found = |events: &[SessionEvent]| recorded_merge(BRANCH, events, None).is_some();
    assert!(found(&[merge(), state(NextStepState::Finished)]));
    for later in [
        state(NextStepState::Uncommitted),
        state(NextStepState::Unmerged),
        acted(SessionGitAction::Commit, BRANCH, "c2"),
        acted(SessionGitAction::Amend, BRANCH, "c2"),
        SessionEvent::ProjectMoved { project: "p".into(), project_name: "P".into(), folder: "/p".into(), running: false },
    ] {
        assert!(!found(&[merge(), later.clone()]), "{later:?}");
        assert!(found(&[merge(), later, merge()]));
    }
}

#[test]
fn each_repository_of_a_session_needs_its_own_proof() {
    if !git_available() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let holder = std::fs::canonicalize(dir.path()).unwrap();
    let (record, project) = session_set(&holder, &["api", "web"]);
    let set = PathBuf::from(&record.folder);
    for name in ["api", "web"] {
        commit(&set.join(name), "a");
    }
    let work = |events: &[SessionEvent]| session_work(&record, &project, || Ok(events.to_vec())).state;
    let clean_up = |name: &str| {
        git(&holder.join(name), &["worktree", "remove", "--force", &set.join(name).to_string_lossy()]);
        git(&holder.join(name), &["branch", "-q", "-D", BRANCH]);
    };
    git(&holder.join("api"), &["merge", "-q", "--ff-only", BRANCH]);
    assert_eq!(work(&[]), WorkState::Unmerged, "web is not merged");
    clean_up("web");
    assert_eq!(work(&[]), WorkState::Unknown, "web was thrown away");
    clean_up("api");
    assert_eq!(work(&[]), WorkState::Unknown, "both are gone, and only api has proof");
    let main = git(&holder.join("web"), &["rev-parse", "main"]);
    let merge_in = |name: &str| acted(SessionGitAction::Merge, BRANCH, &main).in_repository(Some(name));
    assert_eq!(work(&[merge_in("api")]), WorkState::Unknown);
    assert_eq!(work(&[merge_in("web")]), WorkState::Merged);
}

#[test]
fn only_a_merge_of_the_branch_itself_counts() {
    let entry = |subject: &str, commit_subject: &str| ReflogEntry {
        commit: "c".into(),
        at: Utc::now(),
        subject: subject.into(),
        commit_subject: commit_subject.into(),
    };
    let proves = |subject: &str, commit_subject: &str| merges(&entry(subject, commit_subject), "s/1");
    assert!(proves("merge s/1: Fast-forward", "a"));
    assert!(proves("commit (merge): Merge branch 's/1'", "Merge branch 's/1'"), "finished after conflicts");
    for (subject, commit_subject) in [
        ("merge s/10: Fast-forward", "a"),
        ("merge x/s/1: Fast-forward", "a"),
        ("merge abc: Merge made by the 'ort' strategy.", "Merge branch 's/10'"),
        ("merge abc: Merge made by the 'ort' strategy.", "Merge s/1 notes"),
        ("merge abc: Fast-forward", "Merge branch 's/1'"),
        ("commit: Merge branch 's/1'", "Merge branch 's/1'"),
        ("reset: moving to s/1", "a"),
    ] {
        assert!(!proves(subject, commit_subject), "{subject} / {commit_subject}");
    }
}
