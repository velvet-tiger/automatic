//! Merging sessions over several real repositories in temporary folders.

use super::*;
use crate::agent_sessions::queued_merge::tests::git;
use crate::agent_sessions::transcript::SessionRepository;
use crate::agent_sessions::trust::settings_fingerprint;
use crate::agent_sessions::AgentKind;
use crate::sync::session_sets::tests::{commit, SetProject};

/// A session in a set of a project's repositories, whose main checkouts are
/// trusted for git actions.
struct SetSession {
    f: SetProject,
    store: TrustStore,
    record: SessionRecord,
}

impl SetSession {
    fn new(name: &str, repositories: &[&str]) -> Self {
        let f = SetProject::new(name);
        let set = f.create(repositories, "session/one").expect("create");
        let store = TrustStore::default_location().unwrap();
        for repository in repositories {
            trust(&store, &f.root.join(repository));
        }
        let mut record =
            SessionRecord::new(&uuid::Uuid::new_v4().to_string(), AgentKind::Claude, name, &set.folder, &Default::default(), Default::default(), "t0");
        record.repositories = set
            .repositories
            .into_iter()
            .map(|made| SessionRepository {
                name: made.name,
                folder: made.folder,
                branch: Some("session/one".into()),
                start_branch: made.start_branch,
                other_branch: None,
                head_at_start: None,
                dirty_at_start: None,
            })
            .collect();
        Self { f, store, record }
    }

    /// Commit `text` as `file` in the session's worktree of `repository`.
    fn work(&self, repository: &str, file: &str, text: &str) {
        let folder = Path::new(&self.record.folder).join(repository);
        std::fs::write(folder.join(file), text).unwrap();
        commit(&folder, "work");
    }

    fn wanted(&self) -> Vec<RepositoryWork> {
        set_work(&self.record, &self.f.project(), &self.f.root).expect("work")
    }

    fn preview(&self) -> Vec<RepositoryMerge> {
        preview_set(&self.store, &self.record, &self.f.project(), &self.f.root).expect("preview")
    }

    fn merge(&self, wanted: &[RepositoryWork]) -> SetMerge {
        self.merge_with(wanted, |w| Ok(w)).expect("merge")
    }

    fn merge_with(
        &self,
        wanted: &[RepositoryWork],
        prepare: impl for<'a> Fn(WriteRepo<'a>) -> Result<WriteRepo<'a>, String>,
    ) -> Result<SetMerge, String> {
        merge_set(&self.store, &self.record, &self.f.project(), &self.f.root, wanted, CancelFlag::default(), prepare, || true)
            .map(|merged| merged.expect("claimed"))
    }

    fn heads(&self) -> Vec<String> {
        ["crm", "web", "api"].iter().map(|name| git(&self.f.root.join(name), &["rev-parse", "main"])).collect()
    }

    fn has(&self, repository: &str, file: &str) -> bool {
        self.f.root.join(repository).join(file).exists()
    }
}

fn trust(store: &TrustStore, folder: &Path) {
    let print = GitRepo::open(folder).unwrap().unwrap().trust_scan().unwrap().fingerprint;
    store.trust_git(folder, Some(&settings_fingerprint(folder)), &print).unwrap();
}

fn states(repositories: &[RepositoryMerge]) -> Vec<(&str, &RepositoryMergeState)> {
    repositories.iter().map(|r| (r.name.as_str(), &r.state)).collect()
}

/// The repositories the chat events are about.
fn told(merge: &SetMerge) -> Vec<&str> {
    merge
        .events
        .iter()
        .map(|event| match event {
            SessionEvent::InRepository { repository, .. } => repository.as_str(),
            other => panic!("no repository named: {other:?}"),
        })
        .collect()
}

#[test]
fn every_repository_with_work_merges_and_the_rest_are_passed_over() {
    let s = SetSession::new("merge-all", &["crm", "web", "api"]);
    s.work("crm", "crm.txt", "new\n");
    s.work("api", "api.txt", "new\n");
    use RepositoryMergeState::{Merged, NothingToMerge, Ready};
    assert_eq!(states(&s.preview()), [("crm", &Ready { commits: 1 }), ("web", &NothingToMerge), ("api", &Ready { commits: 1 })]);

    let wanted = s.wanted();
    assert_eq!(wanted.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(), ["crm", "api"]);
    let merge = s.merge(&wanted);
    assert_eq!(states(&merge.repositories), [("crm", &Merged), ("web", &NothingToMerge), ("api", &Merged)]);
    assert!(merge.all_merged && merge.wait.is_none());
    assert_eq!(told(&merge), ["crm", "api"]);
    assert!(s.has("crm", "crm.txt") && s.has("api", "api.txt"));

    // A repeat changes nothing.
    let heads = s.heads();
    let again = s.merge(&wanted);
    assert!(again.all_merged);
    assert_eq!(s.heads(), heads);
    assert!(set_work(&s.record, &s.f.project(), &s.f.root).unwrap_err().contains("No repository"));
}

#[test]
fn one_conflict_stops_every_merge_before_it_starts() {
    let s = SetSession::new("merge-conflict", &["crm", "web"]);
    s.work("crm", "crm.txt", "new\n");
    s.work("web", "a.txt", "ours\n");
    std::fs::write(s.f.root.join("web/a.txt"), "theirs\n").unwrap();
    commit(&s.f.root.join("web"), "theirs");
    let heads = s.heads();
    let conflicts = RepositoryMergeState::Conflicts { files: vec!["a.txt".into()] };
    assert_eq!(states(&s.preview())[1], ("web", &conflicts));

    let merge = s.merge(&s.wanted());
    assert_eq!(states(&merge.repositories), [("crm", &RepositoryMergeState::NotTried), ("web", &conflicts)]);
    assert!(!merge.all_merged);
    assert_eq!(told(&merge), ["web"]);
    assert_eq!(conflict_files(&merge), ["web/a.txt"]);
    assert_eq!(s.heads(), heads);
    assert!(!s.has("crm", "crm.txt"));
}

#[test]
fn a_repository_that_waits_holds_up_all_of_them_without_a_word_in_the_chat() {
    let s = SetSession::new("merge-wait", &["crm", "web"]);
    s.work("crm", "crm.txt", "new\n");
    s.work("web", "a.txt", "ours\n");
    std::fs::write(s.f.root.join("web/a.txt"), "not committed\n").unwrap();
    let heads = s.heads();

    let merge = s.merge(&s.wanted());
    assert_eq!(merge.wait, Some(("web".into(), MergeWait::Uncommitted { into: "main".into() })));
    assert!(merge.events.is_empty(), "{:?}", merge.events);
    assert_eq!(s.heads(), heads);
    assert!(!merge.all_merged);
}

#[test]
fn trust_in_one_repository_does_not_cover_another() {
    let s = SetSession::new("merge-trust", &["crm", "web"]);
    s.work("crm", "crm.txt", "new\n");
    s.work("web", "web.txt", "new\n");
    s.store.forget(&s.f.root.join("web")).unwrap();
    let heads = s.heads();
    assert!(matches!(states(&s.preview())[..], [("crm", RepositoryMergeState::Ready { .. }), ("web", RepositoryMergeState::Blocked { .. })]));

    let merge = s.merge(&s.wanted());
    assert!(matches!(&merge.repositories[1].state, RepositoryMergeState::Blocked { reason } if reason.contains("trust")), "{merge:?}");
    assert_eq!(merge.repositories[0].state, RepositoryMergeState::NotTried);
    assert_eq!(s.heads(), heads);
}

#[test]
fn a_failure_part_way_keeps_what_merged_and_a_retry_finishes_the_rest() {
    let s = SetSession::new("merge-partial", &["crm", "web", "api"]);
    for name in ["crm", "web", "api"] {
        s.work(name, "new.txt", "new\n");
    }
    let wanted = s.wanted();
    let tries = std::cell::Cell::new(0);
    let merge = s
        .merge_with(&wanted, |writer| {
            tries.set(tries.get() + 1);
            if tries.get() == 2 { Err("The disk is full.".into()) } else { Ok(writer) }
        })
        .expect("a partial merge is a result, not an error");
    assert_eq!(merge.repositories[0].state, RepositoryMergeState::Merged);
    assert!(matches!(&merge.repositories[1].state, RepositoryMergeState::Failed { reason } if reason.contains("disk is full")), "{merge:?}");
    assert_eq!(merge.repositories[2].state, RepositoryMergeState::NotTried);
    assert_eq!(told(&merge), ["crm", "web", "api"], "the chat says what became of each");
    assert!(!merge.all_merged);
    assert_eq!(["crm", "web", "api"].map(|name| s.has(name, "new.txt")), [true, false, false]);

    let crm = s.heads()[0].clone();
    let retry = s.merge(&s.wanted());
    assert!(retry.all_merged, "{retry:?}");
    assert_eq!(told(&retry), ["web", "api"], "the finished one is passed over");
    assert_eq!(s.heads()[0], crm);
    assert!(s.has("web", "new.txt") && s.has("api", "new.txt"));
}

#[test]
fn work_that_changed_since_it_was_shown_stops_the_merge() {
    let s = SetSession::new("merge-moved", &["crm", "web"]);
    s.work("crm", "crm.txt", "new\n");
    let wanted = s.wanted();
    // A repository that had nothing to merge has now.
    s.work("web", "web.txt", "new\n");
    let heads = s.heads();
    let merge = s.merge(&wanted);
    assert!(matches!(&merge.repositories[1].state, RepositoryMergeState::Blocked { reason } if reason.contains("gained commits")), "{merge:?}");
    assert_eq!(s.heads(), heads);

    // One the session does not have is refused.
    let mut unknown = wanted.clone();
    unknown[0].name = "../crm".into();
    assert!(s.merge_with(&unknown, |w| Ok(w)).is_err());
    assert_eq!(s.heads(), heads);
}

#[test]
fn a_claim_that_refuses_merges_nothing() {
    let s = SetSession::new("merge-claim", &["crm", "web"]);
    s.work("crm", "crm.txt", "new\n");
    let heads = s.heads();
    let merged =
        merge_set(&s.store, &s.record, &s.f.project(), &s.f.root, &s.wanted(), CancelFlag::default(), |w| Ok(w), || false).unwrap();
    assert_eq!(merged, None);
    assert_eq!(s.heads(), heads);
}

#[test]
fn only_a_session_in_a_set_merges_this_way() {
    let mut s = SetSession::new("merge-own", &["crm"]);
    for repository in &mut s.record.repositories {
        repository.branch = None;
    }
    assert!(set_work(&s.record, &s.f.project(), &s.f.root).unwrap_err().contains("no worktrees of its own"));
}

#[test]
fn results_and_work_keep_the_shape_the_window_reads() {
    let work = QueuedBranch { branch: "session/one".into(), head: "h".into(), into: "main".into() };
    let sent = serde_json::json!({ "name": "crm", "branch": "session/one", "head": "h", "into": "main" });
    let named = RepositoryWork { name: "crm".into(), work: work.clone() };
    assert_eq!(serde_json::to_value(&named).unwrap(), sent);
    assert_eq!(serde_json::from_value::<RepositoryWork>(sent).unwrap(), named);
    let shape = |state| serde_json::to_value(result_of("crm", Some(&work), state)).unwrap();
    for (state, name) in [
        (RepositoryMergeState::Ready { commits: 2 }, "ready"),
        (RepositoryMergeState::Merged, "merged"),
        (RepositoryMergeState::NothingToMerge, "nothingToMerge"),
        (RepositoryMergeState::Blocked { reason: "r".into() }, "blocked"),
        (RepositoryMergeState::Conflicts { files: vec!["a".into()] }, "conflicts"),
        (RepositoryMergeState::Failed { reason: "r".into() }, "failed"),
        (RepositoryMergeState::NotTried, "notTried"),
    ] {
        let value = shape(state);
        assert_eq!((value["name"].as_str(), value["state"].as_str()), (Some("crm"), Some(name)));
    }
    assert_eq!(shape(RepositoryMergeState::Ready { commits: 2 })["commits"], 2);
}

#[test]
fn a_file_git_does_not_track_stops_every_merge_before_it_starts() {
    let s = SetSession::new("merge-untracked", &["crm", "web"]);
    s.work("crm", "crm.txt", "new\n");
    let web = Path::new(&s.record.folder).join("web");
    std::fs::create_dir(web.join("docs")).unwrap();
    s.work("web", "docs/plan.md", "the session's\n");
    let heads = s.heads();
    // The file itself, and a file where the merge needs a folder.
    for (folder, file) in [(Some("docs"), "docs/plan.md"), (None, "docs")] {
        let main = s.f.root.join("web");
        if let Some(folder) = folder {
            std::fs::create_dir(main.join(folder)).unwrap();
        }
        std::fs::write(main.join(file), "the user's own\n").unwrap();
        assert!(matches!(&s.preview()[1].state, RepositoryMergeState::Blocked { reason } if reason.contains(file)), "{:?}", s.preview());
        let merge = s.merge(&s.wanted());
        assert_eq!(merge.repositories[0].state, RepositoryMergeState::NotTried);
        assert_eq!(s.heads(), heads);
        assert_eq!(std::fs::read_to_string(main.join(file)).unwrap(), "the user's own\n");
        std::fs::remove_file(main.join(file)).unwrap();
        if let Some(folder) = folder {
            std::fs::remove_dir(main.join(folder)).unwrap();
        }
    }
    // One that is not in the way does not matter.
    std::fs::write(s.f.root.join("web/notes.txt"), "mine\n").unwrap();
    assert!(s.merge(&s.wanted()).all_merged);
}
