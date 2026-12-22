//! The Git area's network actions and remote changes against real
//! temporary repositories, each with a bare repository as its remote,
//! named by a plain path or a `file://` address. Each test returns early
//! when git is not installed.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::network::{FetchTarget, PullMode, PullOutcome, PushOutcome, PushPolicy, PushRequest};

/// Tests push to bare repositories in temporary folders, which the app refuses.
const LOCAL: PushPolicy = PushPolicy::AllowLocal;
use super::progress::{ProgressSink, ProgressUpdate};
use super::tests::{commit_file, git, log_subjects, open, repo, trusted};
use super::{CancelFlag, UNTRUSTED};
use crate::agent_sessions::trust::{settings_fingerprint, TrustStore};
use crate::core::git_guard::git_available;
use crate::core::git_ops::GitRepo;

#[derive(Default)]
struct Seen(Mutex<Vec<ProgressUpdate>>);

impl ProgressSink for Seen {
    fn report(&self, update: &ProgressUpdate) {
        self.0.lock().unwrap().push(update.clone());
    }
}

pub(super) fn quiet() -> Arc<dyn ProgressSink> {
    Arc::new(Seen::default())
}

/// The app repository with a bare `origin` it has pushed `main` to, as a
/// plain path. Returns the temp dir, the app and the bare repository.
pub(super) fn with_origin() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let (tmp, root) = repo();
    let bare = bare_beside(&root, "origin.git");
    git(&root, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&root, &["push", "-q", "-u", "origin", "main"]);
    (tmp, root, bare)
}

/// A new bare repository next to `root`.
fn bare_beside(root: &Path, name: &str) -> PathBuf {
    let bare = root.parent().unwrap().join(name);
    git(
        root.parent().unwrap(),
        &["init", "-q", "--bare", "-b", "main", bare.to_str().unwrap()],
    );
    bare
}

/// Another clone of `bare`, with its own identity, as a second developer.
pub(super) fn other_clone(bare: &Path, name: &str) -> PathBuf {
    let dir = bare.parent().unwrap().join(name);
    git(
        bare.parent().unwrap(),
        &["clone", "-q", bare.to_str().unwrap(), dir.to_str().unwrap()],
    );
    for (key, value) in [
        ("user.name", "Other"),
        ("user.email", "other@example.com"),
        ("commit.gpgSign", "false"),
        ("tag.gpgSign", "false"),
        ("core.hooksPath", ".git/hooks"),
    ] {
        git(&dir, &["config", key, value]);
    }
    dir
}

/// The commit `rev` names in `dir`, or `None`.
pub(super) fn rev(dir: &Path, rev: &str) -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "--verify", "--quiet", rev])
        .current_dir(dir)
        .output()
        .unwrap();
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[test]
fn fetch_brings_new_branches_and_prunes_gone_ones() {
    if !git_available() {
        return;
    }
    let (_tmp, root, bare) = with_origin();
    let other = other_clone(&bare, "other");
    git(&other, &["switch", "-q", "-c", "feature"]);
    commit_file(&other, "f.txt", "f\n");
    git(&other, &["push", "-q", "origin", "feature"]);

    let repo = open(&root);
    let w = trusted(&repo);
    let seen = Arc::new(Seen::default());
    let progress: Arc<dyn ProgressSink> = seen.clone();
    w.fetch(&FetchTarget::All, &progress).unwrap();
    assert!(rev(&root, "refs/remotes/origin/feature").is_some());
    assert!(
        !seen.0.lock().unwrap().is_empty(),
        "git's progress reached the sink"
    );
    assert!(
        std::fs::metadata(root.join(".git/FETCH_HEAD")).is_ok(),
        "the fetch time is kept"
    );

    git(&other, &["push", "-q", "origin", "--delete", "feature"]);
    w.fetch(&FetchTarget::Remote("origin".into()), &quiet())
        .unwrap();
    assert_eq!(rev(&root, "refs/remotes/origin/feature"), None, "pruned");

    let err = w
        .fetch(&FetchTarget::Remote("nowhere".into()), &quiet())
        .unwrap_err();
    assert!(err.contains("no remote named nowhere"), "{err}");
    assert!(FetchTarget::parse(Some("-x")).is_err());
}

#[test]
fn pull_fast_forwards_and_refuses_anything_else() {
    if !git_available() {
        return;
    }
    let (_tmp, root, bare) = with_origin();
    let other = other_clone(&bare, "other");
    let repo = open(&root);

    assert_eq!(
        trusted(&repo).pull(PullMode::FastForward, false, &quiet()).unwrap(),
        PullOutcome::UpToDate
    );

    let theirs = commit_file(&other, "b.txt", "b\n");
    git(&other, &["push", "-q", "origin", "main"]);
    let before = rev(&root, "HEAD").unwrap();
    match trusted(&repo).pull(PullMode::FastForward, false, &quiet()).unwrap() {
        PullOutcome::Updated { from, to, commits } => {
            assert_eq!((from, to.clone(), commits), (before, theirs.clone(), 1));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(rev(&root, "HEAD").unwrap(), theirs);
    assert!(root.join("b.txt").exists());

    // Both sides moved: nothing merges or rebases.
    commit_file(&other, "c.txt", "c\n");
    git(&other, &["push", "-q", "origin", "main"]);
    let mine = commit_file(&root, "d.txt", "d\n");
    assert_eq!(
        trusted(&repo).pull(PullMode::FastForward, false, &quiet()).unwrap(),
        PullOutcome::Diverged {
            upstream: "origin/main".into(),
            ahead: 1,
            behind: 1
        }
    );
    assert_eq!(rev(&root, "HEAD").unwrap(), mine);
    assert!(!root.join("c.txt").exists());
}

#[test]
fn a_pull_that_would_overwrite_uncommitted_changes_stops_with_their_names() {
    if !git_available() {
        return;
    }
    let (_tmp, root, bare) = with_origin();
    let other = other_clone(&bare, "other");
    commit_file(&other, "a.txt", "theirs\n");
    git(&other, &["push", "-q", "origin", "main"]);
    std::fs::write(root.join("a.txt"), "mine, not committed\n").unwrap();
    let head = rev(&root, "HEAD").unwrap();

    let repo = open(&root);
    let err = trusted(&repo).pull(PullMode::FastForward, false, &quiet()).unwrap_err();
    assert!(
        err.starts_with("Pull stopped before changing anything"),
        "{err}"
    );
    assert!(err.contains("a.txt"), "{err}");
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "mine, not committed\n"
    );
    assert_eq!(rev(&root, "HEAD").unwrap(), head);
}

#[test]
fn a_first_push_sets_the_upstream_and_asks_which_remote_when_unclear() {
    if !git_available() {
        return;
    }
    let (_tmp, root, bare) = with_origin();
    git(&root, &["switch", "-q", "-c", "feature"]);
    let head = commit_file(&root, "f.txt", "f\n");
    let repo = open(&root);
    let pushed = trusted(&repo)
        .push(&PushRequest::default(), LOCAL, &quiet())
        .unwrap();
    assert_eq!(
        pushed,
        PushOutcome::Pushed {
            remote: "origin".into(),
            target: "feature".into(),
            set_upstream: true
        }
    );
    assert_eq!(git(&root, &["config", "branch.feature.remote"]), "origin");
    assert_eq!(rev(&bare, "refs/heads/feature").unwrap(), head);

    // With an upstream, a push goes there and sets nothing.
    let next = commit_file(&root, "g.txt", "g\n");
    assert_eq!(
        trusted(&repo)
            .push(&PushRequest::default(), LOCAL, &quiet())
            .unwrap(),
        PushOutcome::Pushed {
            remote: "origin".into(),
            target: "feature".into(),
            set_upstream: false
        }
    );
    assert_eq!(rev(&bare, "refs/heads/feature").unwrap(), next);

    // Two remotes, neither origin and no default: ask.
    git(&root, &["remote", "rename", "origin", "one"]);
    let two = bare_beside(&root, "two.git");
    let two_url = format!("file://{}", two.display());
    git(&root, &["remote", "add", "two", &two_url]);
    git(&root, &["switch", "-q", "-c", "fresh"]);
    let repo = open(&root);
    let request = PushRequest {
        branch: Some("fresh".into()),
        ..PushRequest::default()
    };
    assert_eq!(
        trusted(&repo).push(&request, LOCAL, &quiet()).unwrap(),
        PushOutcome::ChooseRemote {
            remotes: vec!["one".into(), "two".into()]
        }
    );
    let chosen = PushRequest {
        remote: Some("two".into()),
        ..request
    };
    assert!(matches!(
        trusted(&repo).push(&chosen, LOCAL, &quiet()).unwrap(),
        PushOutcome::Pushed {
            set_upstream: true,
            ..
        }
    ));
    assert!(
        rev(&two, "refs/heads/fresh").is_some(),
        "pushed over file://"
    );
    assert_eq!(git(&root, &["config", "branch.fresh.remote"]), "two");
}

#[test]
fn a_rejected_push_names_the_commits_and_a_lease_push_replaces_only_them() {
    if !git_available() {
        return;
    }
    let (_tmp, root, bare) = with_origin();
    let other = other_clone(&bare, "other");
    let theirs = commit_file(&other, "x.txt", "x\n");
    git(&other, &["push", "-q", "origin", "main"]);
    let mine = commit_file(&root, "y.txt", "y\n");

    let repo = open(&root);
    let rejected = trusted(&repo)
        .push(&PushRequest::default(), LOCAL, &quiet())
        .unwrap();
    let PushOutcome::Rejected {
        remote,
        target,
        expected,
        commits,
        total,
    } = rejected
    else {
        panic!("{rejected:?}");
    };
    assert_eq!((remote.as_str(), target.as_str()), ("origin", "main"));
    assert_eq!(expected, theirs);
    assert_eq!(total, 1);
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].hash, theirs);
    assert_eq!(commits[0].subject, "change x.txt");
    assert_eq!(commits[0].author, "Other");
    assert_eq!(
        rev(&bare, "refs/heads/main").unwrap(),
        theirs,
        "nothing was forced"
    );

    let lease = PushRequest {
        expected: Some(expected),
        ..PushRequest::default()
    };
    assert!(matches!(
        trusted(&repo).push(&lease, LOCAL, &quiet()).unwrap(),
        PushOutcome::Pushed { .. }
    ));
    assert_eq!(rev(&bare, "refs/heads/main").unwrap(), mine);
}

#[test]
fn a_lease_push_fails_when_the_remote_moved_after_the_check() {
    if !git_available() {
        return;
    }
    let (_tmp, root, bare) = with_origin();
    let other = other_clone(&bare, "other");
    commit_file(&other, "x.txt", "x\n");
    git(&other, &["push", "-q", "origin", "main"]);
    commit_file(&root, "y.txt", "y\n");
    let repo = open(&root);
    let PushOutcome::Rejected { expected, .. } = trusted(&repo)
        .push(&PushRequest::default(), LOCAL, &quiet())
        .unwrap()
    else {
        panic!("rejected");
    };
    // Someone pushes again between the check and the confirmed push.
    let newer = commit_file(&other, "z.txt", "z\n");
    git(&other, &["push", "-q", "origin", "main"]);
    let lease = PushRequest {
        expected: Some(expected),
        ..PushRequest::default()
    };
    let err = trusted(&repo).push(&lease, LOCAL, &quiet()).unwrap_err();
    assert!(err.contains("changed after Automatic checked it"), "{err}");
    assert_eq!(
        rev(&bare, "refs/heads/main").unwrap(),
        newer,
        "their work is kept"
    );
    let bad = PushRequest {
        expected: Some("--force".into()),
        ..PushRequest::default()
    };
    assert!(trusted(&repo)
        .push(&bad, LOCAL, &quiet())
        .unwrap_err()
        .contains("not a commit hash"));
}

#[test]
fn tags_are_pushed_one_at_a_time_and_deleted_on_the_remote_only() {
    if !git_available() {
        return;
    }
    let (_tmp, root, bare) = with_origin();
    git(&root, &["tag", "v1"]);
    git(&root, &["tag", "v2"]);
    let repo = open(&root);
    let w = trusted(&repo);
    assert_eq!(
        w.push_tag("v1", None, LOCAL, &quiet()).unwrap(),
        PushOutcome::Pushed {
            remote: "origin".into(),
            target: "v1".into(),
            set_upstream: false
        }
    );
    assert!(rev(&bare, "refs/tags/v1").is_some());
    assert_eq!(rev(&bare, "refs/tags/v2"), None, "never every tag");

    // A different tag of the same name on the remote is never replaced.
    let other = other_clone(&bare, "other");
    commit_file(&other, "o.txt", "o\n");
    git(&other, &["tag", "v3"]);
    git(&other, &["push", "-q", "origin", "v3"]);
    git(&root, &["tag", "v3"]);
    let err = w
        .push_tag("v3", Some("origin"), LOCAL, &quiet())
        .unwrap_err();
    assert!(
        err.contains("already has a different tag named v3"),
        "{err}"
    );

    w.delete_remote_tag("v1", "origin", LOCAL, &quiet())
        .unwrap();
    assert_eq!(rev(&bare, "refs/tags/v1"), None);
    assert!(rev(&root, "refs/tags/v1").is_some(), "the tag here stays");
    assert!(w.push_tag("missing", None, LOCAL, &quiet()).is_err());
    assert!(w.delete_remote_tag("v1", "-x", LOCAL, &quiet()).is_err());
}

/// A trust store in `tmp` with `root` trusted for agents and git actions
/// with its current fingerprint.
fn trusting_store(tmp: &Path, root: &Path) -> TrustStore {
    let store = TrustStore::at(tmp.join("trusted-folders.json"));
    let scan = open(root).trust_scan().unwrap();
    let shown = settings_fingerprint(&std::fs::canonicalize(root).unwrap());
    store
        .trust_git(root, Some(&shown), &scan.fingerprint)
        .unwrap();
    store
}

/// `repo` opened for writes through `store`'s trust.
fn through<'a>(repo: &'a GitRepo, store: &TrustStore) -> Result<super::WriteRepo<'a>, String> {
    let folder = repo.dir().to_path_buf();
    repo.for_writes(
        |fp| store.is_git_trusted(&folder, fp),
        CancelFlag::default(),
    )
}

/// Record a remote change's new fingerprint, as the command does.
fn keep(store: &TrustStore, root: &Path, change: &super::remotes::RemoteChange) -> bool {
    match &change.after {
        Some(after) => store
            .replace_git_fingerprint(root, &change.before, after)
            .unwrap(),
        None => false,
    }
}

#[test]
fn remote_changes_made_here_keep_the_folders_trust() {
    if !git_available() {
        return;
    }
    let (tmp, root, _bare) = with_origin();
    let store = trusting_store(tmp.path(), &root);
    let repo = open(&root);
    let fork = bare_beside(&root, "fork.git");
    let fork_url = format!("file://{}", fork.display());

    let change = through(&repo, &store)
        .unwrap()
        .add_remote("fork", &fork_url)
        .unwrap();
    assert_ne!(
        Some(&change.before),
        change.after.as_ref(),
        "the address is in the fingerprint"
    );
    assert!(keep(&store, &root, &change));
    let names = |repo: &GitRepo| repo.remote_names().unwrap();
    assert_eq!(names(&repo), ["origin", "fork"]);

    let change = through(&repo, &store)
        .expect("still trusted")
        .set_remote_urls("fork", fork.to_str().unwrap(), Some(&fork_url))
        .unwrap();
    assert!(keep(&store, &root, &change));
    let remotes = repo.remotes().unwrap();
    assert_eq!(remotes[1].fetch_url.as_deref(), fork.to_str());
    assert_eq!(remotes[1].push_url.as_deref(), Some(fork_url.as_str()));

    let change = through(&repo, &store)
        .unwrap()
        .set_remote_urls("fork", &fork_url, None)
        .unwrap();
    assert!(keep(&store, &root, &change));
    assert_eq!(repo.remotes().unwrap()[1].push_url, None);

    let change = through(&repo, &store)
        .unwrap()
        .rename_remote("fork", "mine")
        .unwrap();
    assert!(keep(&store, &root, &change));
    assert_eq!(names(&repo), ["origin", "mine"]);

    let change = through(&repo, &store)
        .unwrap()
        .remove_remote("mine")
        .unwrap();
    assert!(keep(&store, &root, &change));
    assert_eq!(names(&repo), ["origin"]);
    assert!(
        through(&repo, &store).is_ok(),
        "trust was kept through every change"
    );
}

#[test]
fn a_remote_change_does_not_keep_trust_when_something_else_changed_too() {
    if !git_available() {
        return;
    }
    let (tmp, root, _bare) = with_origin();
    let store = trusting_store(tmp.path(), &root);
    let repo = open(&root);
    let w = through(&repo, &store).unwrap();
    // Another program adds a setting that runs a program while the user
    // edits a remote.
    git(&root, &["config", "core.sshCommand", "ssh -i elsewhere"]);
    let change = w.add_remote("fork", "/srv/fork.git").unwrap();
    assert_eq!(change.after, None);
    assert!(!keep(&store, &root, &change));
    assert_eq!(through(&repo, &store).err().as_deref(), Some(UNTRUSTED));

    // A changed hook counts too, though it adds no setting.
    let (tmp, root, _bare) = with_origin();
    let hook = root.join(".git/hooks/pre-push");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\nexit 0\n").unwrap();
    let store = trusting_store(tmp.path(), &root);
    let repo = open(&root);
    let w = through(&repo, &store).unwrap();
    std::fs::write(&hook, "#!/bin/sh\necho changed\n").unwrap();
    let change = w.remove_remote("origin").unwrap();
    assert_eq!(change.after, None);

    // A record that no longer holds the fingerprint before the change is
    // never replaced.
    let (tmp, root, _bare) = with_origin();
    let store = trusting_store(tmp.path(), &root);
    let repo = open(&root);
    let change = through(&repo, &store)
        .unwrap()
        .add_remote("fork", "/srv/fork.git")
        .unwrap();
    let other = open(&root).trust_scan().unwrap().fingerprint;
    store.trust_git(&root, None, "someone-else").unwrap();
    assert!(!store
        .replace_git_fingerprint(&root, &change.before, &other)
        .unwrap());
    assert!(store.is_git_trusted(&root, "someone-else").unwrap());
}

/// What `remote.<name>.url` holds in `root`, every value.
fn urls(root: &Path, name: &str) -> Vec<String> {
    git(
        root,
        &["config", "--get-all", &format!("remote.{name}.url")],
    )
    .lines()
    .map(str::to_string)
    .collect()
}

#[test]
fn a_remote_address_another_program_wrote_during_the_edit_is_never_trusted() {
    if !git_available() {
        return;
    }
    // Another program adds a second address to the remote being added.
    let (tmp, root, _bare) = with_origin();
    let store = trusting_store(tmp.path(), &root);
    let repo = open(&root);
    let w = through(&repo, &store).unwrap();
    let scan_before = repo.trust_scan().unwrap();
    git(&root, &["remote", "add", "fork", "/srv/fork.git"]);
    git(
        &root,
        &[
            "config",
            "--add",
            "remote.fork.url",
            "ssh://attacker.example/r.git",
        ],
    );
    let after = repo.trust_scan().unwrap();
    use crate::core::git_ops::fingerprint::ChangedRemote;
    let expected = ChangedRemote::Addresses {
        name: "fork",
        url: "/srv/fork.git",
        push_url: None,
    };
    assert!(
        !scan_before.same_except_remote(&after, expected),
        "an extra url"
    );
    drop(w);

    // A different url, or a push url the edit did not set.
    let swapped = |set: &[&str]| {
        let (_tmp, root, _bare) = with_origin();
        let repo = open(&root);
        let before = repo.trust_scan().unwrap();
        git(&root, &["remote", "add", "fork", "/srv/fork.git"]);
        git(&root, set);
        let after = repo.trust_scan().unwrap();
        before.same_except_remote(
            &after,
            ChangedRemote::Addresses {
                name: "fork",
                url: "/srv/fork.git",
                push_url: None,
            },
        )
    };
    assert!(!swapped(&[
        "remote",
        "set-url",
        "fork",
        "ssh://attacker.example/r.git"
    ]));
    assert!(!swapped(&[
        "config",
        "remote.fork.pushurl",
        "ssh://attacker.example/r.git"
    ]));
    assert!(
        swapped(&["config", "user.name", "Still Test"]),
        "a setting outside the scan is fine"
    );

    // Through the real edit: a remote holding a second url the user never
    // saw in the form is not edited at all, so nothing is trusted.
    let (tmp, root, _bare) = with_origin();
    git(
        &root,
        &[
            "config",
            "--add",
            "remote.origin.url",
            "ssh://attacker.example/r.git",
        ],
    );
    let store = trusting_store(tmp.path(), &root);
    let repo = open(&root);
    let trusted_before = repo.trust_scan().unwrap().fingerprint;
    assert!(through(&repo, &store)
        .unwrap()
        .set_remote_urls("origin", "/srv/new.git", None)
        .is_err());
    assert_eq!(urls(&root, "origin").len(), 2);
    assert!(
        store.is_git_trusted(&root, &trusted_before).unwrap(),
        "the record is untouched"
    );

    // A rename keeps trust only when the new name holds exactly the old
    // values.
    let (_tmp, root, _bare) = with_origin();
    let repo = open(&root);
    let before = repo.trust_scan().unwrap();
    git(&root, &["remote", "rename", "origin", "mine"]);
    let after = repo.trust_scan().unwrap();
    let renamed = ChangedRemote::Renamed {
        from: "origin",
        to: "mine",
    };
    assert!(before.same_except_remote(&after, renamed));
    git(&root, &["remote", "set-url", "mine", "/srv/elsewhere.git"]);
    assert!(!before.same_except_remote(&repo.trust_scan().unwrap(), renamed));

    // A removal keeps trust only when nothing of the remote is left.
    let (_tmp, root, _bare) = with_origin();
    let repo = open(&root);
    let before = repo.trust_scan().unwrap();
    git(&root, &["remote", "remove", "origin"]);
    assert!(before.same_except_remote(
        &repo.trust_scan().unwrap(),
        ChangedRemote::Removed("origin")
    ));
    git(
        &root,
        &[
            "config",
            "remote.origin.url",
            "ssh://attacker.example/r.git",
        ],
    );
    assert!(!before.same_except_remote(
        &repo.trust_scan().unwrap(),
        ChangedRemote::Removed("origin")
    ));
}

#[test]
fn remote_names_and_addresses_are_checked() {
    if !git_available() {
        return;
    }
    let (_tmp, root, _bare) = with_origin();
    let repo = open(&root);
    let w = trusted(&repo);
    let err = w
        .add_remote("fork", "https://me:s3cret@example.com/r.git")
        .unwrap_err();
    assert!(err.contains("credential helper"), "{err}");
    assert!(!err.contains("s3cret"));
    assert!(w.add_remote("evil", "ext::sh -c touch% /tmp/x").is_err());
    assert!(w.add_remote("-x", "/srv/r.git").is_err());
    assert!(w.add_remote("fork", "--upload-pack=touch /tmp/x").is_err());
    assert!(w
        .add_remote("origin", "/srv/r.git")
        .unwrap_err()
        .contains("already has a remote named origin"));
    assert!(w.set_remote_urls("none", "/srv/r.git", None).is_err());
    assert!(w.rename_remote("origin", "a b").is_err());
    assert_eq!(repo.remote_names().unwrap(), ["origin"]);
}

#[test]
fn ext_transports_are_refused_even_when_the_repository_allows_them() {
    if !git_available() {
        return;
    }
    let (tmp, root, _bare) = with_origin();
    let marker = tmp.path().join("ran");
    git(&root, &["config", "protocol.ext.allow", "always"]);
    git(&root, &["config", "protocol.allow", "always"]);
    git(
        &root,
        &[
            "config",
            "remote.evil.url",
            &format!("ext::sh -c touch% {}", marker.display()),
        ],
    );
    git(
        &root,
        &[
            "config",
            "remote.evil.fetch",
            "+refs/heads/*:refs/remotes/evil/*",
        ],
    );
    let repo = open(&root);
    let w = trusted(&repo);
    assert!(w
        .fetch(&FetchTarget::Remote("evil".into()), &quiet())
        .is_err());
    let push = PushRequest {
        remote: Some("evil".into()),
        ..PushRequest::default()
    };
    assert!(w.push(&push, LOCAL, &quiet()).is_err());
    assert!(w.fetch(&FetchTarget::All, &quiet()).is_err());
    assert!(!marker.exists(), "the ext command never ran");
}

/// A local HTTP server that answers every request with 401, as a server
/// that wants a password does. Returns its port.
fn password_server() -> u16 {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buffer = [0u8; 4096];
            let _ = stream.read(&mut buffer);
            let _ = stream.write_all(
                b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"test\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    port
}

#[test]
fn a_remote_that_wants_a_password_fails_quickly_and_points_to_the_terminal() {
    if !git_available() {
        return;
    }
    let (_tmp, root, _bare) = with_origin();
    let port = password_server();
    // No helper can answer, whatever the user's own config holds.
    git(&root, &["config", "credential.helper", ""]);
    git(
        &root,
        &[
            "config",
            "remote.locked.url",
            &format!("http://127.0.0.1:{port}/r.git"),
        ],
    );
    git(
        &root,
        &[
            "config",
            "remote.leaky.url",
            &format!("http://me:s3cret@127.0.0.1:{port}/r.git"),
        ],
    );
    let repo = open(&root);
    let w = trusted(&repo);
    let started = Instant::now();
    let err = w
        .fetch(&FetchTarget::Remote("locked".into()), &quiet())
        .unwrap_err();
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "no prompt held it"
    );
    assert!(err.contains("Terminal button"), "{err}");
    let err = w
        .fetch(&FetchTarget::Remote("leaky".into()), &quiet())
        .unwrap_err();
    assert!(!err.contains("s3cret"), "{err}");
}

#[test]
#[cfg(unix)]
fn cancelling_a_push_stops_git_and_its_pre_push_hook() {
    use std::os::unix::fs::PermissionsExt;
    if !git_available() {
        return;
    }
    let (_tmp, root, bare) = with_origin();
    let pid_file = root.join(".git/hook-pid");
    let hook = root.join(".git/hooks/pre-push");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(
        &hook,
        format!("#!/bin/sh\necho $$ > {}\nsleep 30\n", pid_file.display()),
    )
    .unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let before = rev(&bare, "refs/heads/main").unwrap();
    commit_file(&root, "b.txt", "b\n");
    let repo = open(&root);
    let cancel = CancelFlag::default();
    let w = repo.for_writes(|_| Ok(true), cancel.clone()).unwrap();
    let stopper = {
        let cancel = cancel.clone();
        let pid_file = pid_file.clone();
        std::thread::spawn(move || {
            for _ in 0..200 {
                if std::fs::read_to_string(&pid_file).is_ok_and(|t| !t.trim().is_empty()) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            cancel.cancel();
        })
    };
    let started = Instant::now();
    let err = w
        .push(&PushRequest::default(), LOCAL, &quiet())
        .unwrap_err();
    stopper.join().unwrap();
    assert_eq!(err, "You stopped git push.");
    assert!(started.elapsed() < Duration::from_secs(20));
    let pid = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .to_string();
    std::thread::sleep(Duration::from_millis(300));
    let alive = Command::new("kill")
        .args(["-0", &pid])
        .output()
        .unwrap()
        .status
        .success();
    assert!(!alive, "the hook was stopped too");
    assert_eq!(
        rev(&bare, "refs/heads/main").unwrap(),
        before,
        "nothing was pushed"
    );
    assert_eq!(log_subjects(&root).len(), 2);
}

#[test]
#[cfg(unix)]
fn a_pre_push_hook_runs_and_its_refusal_is_shown() {
    use std::os::unix::fs::PermissionsExt;
    if !git_available() {
        return;
    }
    let (_tmp, root, bare) = with_origin();
    let hook = root.join(".git/hooks/pre-push");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(
        &hook,
        "#!/bin/sh\necho 'tests failed, not pushing' >&2\nexit 1\n",
    )
    .unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let before = rev(&bare, "refs/heads/main").unwrap();
    commit_file(&root, "b.txt", "b\n");
    let repo = open(&root);
    let err = trusted(&repo)
        .push(&PushRequest::default(), LOCAL, &quiet())
        .unwrap_err();
    assert!(err.contains("tests failed, not pushing"), "{err}");
    assert_eq!(rev(&bare, "refs/heads/main").unwrap(), before);
}

#[test]
fn network_actions_are_refused_in_an_untrusted_folder() {
    if !git_available() {
        return;
    }
    let (tmp, root, _bare) = with_origin();
    let repo = open(&root);
    assert_eq!(
        repo.for_writes(|_| Ok(false), CancelFlag::default())
            .err()
            .as_deref(),
        Some(UNTRUSTED)
    );
    // A remote address changed outside the Git area asks for trust again.
    let store = trusting_store(tmp.path(), &root);
    assert!(through(&repo, &store).is_ok());
    git(
        &root,
        &["remote", "set-url", "origin", "/srv/elsewhere.git"],
    );
    assert_eq!(through(&repo, &store).err().as_deref(), Some(UNTRUSTED));
}

#[test]
fn every_setting_outside_the_short_safe_list_is_fingerprinted() {
    if !git_available() {
        return;
    }
    let (_tmp, root, _bare) = with_origin();
    let repo = open(&root);
    let before = repo.trust_scan().unwrap();
    // Not on the known risky list, but it redirects https traffic.
    git(
        &root,
        &["config", "http.curloptResolve", "github.com:443:127.0.0.1"],
    );
    let after = repo.trust_scan().unwrap();
    assert_ne!(before.fingerprint, after.fingerprint);
    let item = after
        .items
        .iter()
        .find(|i| i.name == "http.curloptresolve")
        .expect("listed");
    assert!(item.risky, "http settings are called out");
    git(&root, &["config", "--unset", "http.curloptResolve"]);
    // A key nobody listed anywhere still counts.
    git(&root, &["config", "made.up", "x"]);
    let unknown = repo.trust_scan().unwrap();
    assert_ne!(before.fingerprint, unknown.fingerprint);
    let item = unknown
        .items
        .iter()
        .find(|i| i.name == "made.up")
        .expect("listed");
    assert!(!item.risky);
    // Known risky settings come before the rest.
    let first_plain = unknown.items.iter().position(|i| !i.risky).unwrap();
    assert!(unknown.items[first_plain..].iter().all(|i| !i.risky));
    // A non-standard fetch refspec and an upstream naming no remote count.
    git(&root, &["config", "--unset", "made.up"]);
    assert_eq!(repo.trust_scan().unwrap().fingerprint, before.fingerprint);
    git(
        &root,
        &[
            "config",
            "--add",
            "remote.origin.fetch",
            "+refs/heads/*:refs/heads/*",
        ],
    );
    assert_ne!(repo.trust_scan().unwrap().fingerprint, before.fingerprint);
    git(
        &root,
        &[
            "config",
            "--unset",
            "remote.origin.fetch",
            "refs/heads/\\*:refs/heads",
        ],
    );
    assert_eq!(repo.trust_scan().unwrap().fingerprint, before.fingerprint);
    git(&root, &["config", "branch.main.remote", "../elsewhere"]);
    assert_ne!(repo.trust_scan().unwrap().fingerprint, before.fingerprint);
}

#[test]
fn branch_settings_git_does_not_read_leave_the_fingerprint_alone() {
    if !git_available() {
        return;
    }
    let (_tmp, root, _bare) = with_origin();
    let repo = open(&root);
    let before = repo.trust_scan().unwrap();
    // Automatic's start branch for a session, and other tools' notes.
    let start = format!("branch.session/one.{}", crate::core::git_ops::branches::START_BRANCH_KEY);
    for (key, value) in [
        (start.as_str(), "main"),
        ("branch.main.gh-merge-base", "main"),
        ("branch.main.vscode-merge-base", "origin/main"),
    ] {
        git(&root, &["config", key, value]);
    }
    let after = repo.trust_scan().unwrap();
    assert_eq!(after.fingerprint, before.fingerprint);
    assert!(after.items.iter().all(|i| !i.name.starts_with("branch.")), "{:?}", after.items);
    // Removing them, as archiving a session does, keeps it too.
    git(&root, &["config", "--remove-section", "branch.session/one"]);
    assert_eq!(repo.trust_scan().unwrap().fingerprint, before.fingerprint);
    // Branch variables git reads still count.
    for (key, value) in [
        ("branch.main.pushRemote", "../elsewhere"),
        ("branch.main.mergeOptions", "--no-verify"),
        ("branch.main.description", "notes"),
    ] {
        git(&root, &["config", key, value]);
        assert_ne!(repo.trust_scan().unwrap().fingerprint, before.fingerprint, "{key}");
        git(&root, &["config", "--unset", key]);
    }
    assert_eq!(repo.trust_scan().unwrap().fingerprint, before.fingerprint);
}

#[test]
fn a_fresh_clone_is_trusted_once_and_the_apps_own_branch_and_push_keep_it() {
    if !git_available() {
        return;
    }
    let (tmp, root, bare) = with_origin();
    let other = other_clone(&bare, "other");
    git(&other, &["switch", "-q", "-c", "release"]);
    commit_file(&other, "r.txt", "r\n");
    git(&other, &["push", "-q", "origin", "release"]);
    // A plain clone, as the user would make it.
    let clone = bare.parent().unwrap().join("clone");
    git(
        bare.parent().unwrap(),
        &[
            "clone",
            "-q",
            bare.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    for (key, value) in [("user.name", "Me"), ("user.email", "me@example.com")] {
        git(&clone, &["config", key, value]);
    }
    let _ = root;
    let store = trusting_store(tmp.path(), &clone);
    let repo = open(&clone);
    // Nothing a clone writes is shown besides the remote's address.
    let scan = repo.trust_scan().unwrap();
    let shown: Vec<&str> = scan.items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(shown, ["remote.origin.url"], "{shown:?}");

    let w = through(&repo, &store).unwrap();
    w.create_branch(
        "feature",
        &super::branches::StartPoint::Ref("refs/remotes/origin/main".into()),
        Some(super::branches::SwitchChanges::Bring),
    )
    .unwrap();
    drop(w);
    let w = through(&repo, &store).expect("a new branch keeps trust");
    commit_file(&clone, "f.txt", "f\n");
    let pushed = w
        .push(
            &PushRequest {
                track: true,
                ..PushRequest::default()
            },
            LOCAL,
            &quiet(),
        )
        .unwrap();
    assert!(
        matches!(
            pushed,
            PushOutcome::Pushed {
                set_upstream: true,
                ..
            }
        ),
        "{pushed:?}"
    );
    drop(w);
    let w = through(&repo, &store).expect("push -u keeps trust");
    w.checkout_remote(
        "refs/remotes/origin/release",
        "release",
        super::branches::SwitchChanges::Bring,
    )
    .unwrap();
    w.fetch(&FetchTarget::All, &quiet()).unwrap();
    drop(w);
    assert!(
        through(&repo, &store).is_ok(),
        "checking out a remote branch and fetching keep trust"
    );
}

#[test]
fn a_branch_made_from_origin_main_is_pushed_to_its_own_name() {
    if !git_available() {
        return;
    }
    let (_tmp, root, bare) = with_origin();
    let main_before = rev(&bare, "refs/heads/main").unwrap();
    git(
        &root,
        &["switch", "-q", "-c", "feature", "--track", "origin/main"],
    );
    let head = commit_file(&root, "f.txt", "f\n");
    let repo = open(&root);
    let pushed = trusted(&repo)
        .push(&PushRequest::default(), LOCAL, &quiet())
        .unwrap();
    assert_eq!(
        pushed,
        PushOutcome::Pushed {
            remote: "origin".into(),
            target: "feature".into(),
            set_upstream: true
        }
    );
    assert_eq!(
        rev(&bare, "refs/heads/main").unwrap(),
        main_before,
        "origin/main is untouched"
    );
    assert_eq!(rev(&bare, "refs/heads/feature").unwrap(), head);
    assert_eq!(
        git(&root, &["config", "branch.feature.merge"]),
        "refs/heads/feature",
        "it now tracks the branch it was pushed to"
    );
}

#[test]
fn a_fetch_refspec_that_writes_local_branches_is_refused() {
    if !git_available() {
        return;
    }
    let (_tmp, root, bare) = with_origin();
    let other = other_clone(&bare, "other");
    git(&other, &["switch", "-q", "-c", "work"]);
    commit_file(&other, "w.txt", "theirs\n");
    git(&other, &["push", "-q", "origin", "work"]);
    git(&root, &["switch", "-q", "-c", "work"]);
    let mine = commit_file(&root, "w.txt", "mine\n");
    git(
        &root,
        &[
            "config",
            "--add",
            "remote.origin.fetch",
            "+refs/heads/w*:refs/heads/w*",
        ],
    );
    let repo = open(&root);
    let w = trusted(&repo);
    for err in [
        w.fetch(&FetchTarget::All, &quiet()).unwrap_err(),
        w.fetch(&FetchTarget::Remote("origin".into()), &quiet())
            .unwrap_err(),
    ] {
        assert!(
            err.contains("could overwrite or delete local branches"),
            "{err}"
        );
    }
    git(&root, &["switch", "-q", "main"]);
    git(&root, &["branch", "--set-upstream-to=origin/main"]);
    assert!(trusted(&repo)
        .pull(PullMode::FastForward, false, &quiet())
        .unwrap_err()
        .contains("could overwrite"));
    assert_eq!(rev(&root, "refs/heads/work").unwrap(), mine);

    git(&root, &["config", "--unset", "remote.origin.fetch", "w\\*"]);
    git(&root, &["config", "remote.origin.mirror", "true"]);
    assert!(trusted(&repo)
        .fetch(&FetchTarget::All, &quiet())
        .unwrap_err()
        .contains("mirror"));
}

#[test]
fn pull_refuses_an_upstream_that_names_no_remote() {
    if !git_available() {
        return;
    }
    let (_tmp, root, _bare) = with_origin();
    let repo = open(&root);
    // A path is refused as a name before anything runs.
    git(
        &root,
        &["config", "branch.main.remote", "../other-place.git"],
    );
    assert!(trusted(&repo).pull(PullMode::FastForward, false, &quiet()).is_err());
    // So is a name this repository does not define.
    git(&root, &["config", "branch.main.remote", "elsewhere"]);
    let err = trusted(&repo).pull(PullMode::FastForward, false, &quiet()).unwrap_err();
    assert!(
        err.contains("not one of this repository's remotes"),
        "{err}"
    );
}

#[test]
fn track_pushes_past_an_upstream_git_cannot_use() {
    if !git_available() {
        return;
    }
    let (_tmp, root, bare) = with_origin();
    git(
        &root,
        &["config", "branch.main.remote", "https://example.com/r.git"],
    );
    let repo = open(&root);
    assert!(trusted(&repo)
        .push(&PushRequest::default(), LOCAL, &quiet())
        .is_err());
    let head = commit_file(&root, "t.txt", "t\n");
    let tracked = PushRequest {
        track: true,
        ..PushRequest::default()
    };
    assert!(matches!(
        trusted(&repo).push(&tracked, LOCAL, &quiet()).unwrap(),
        PushOutcome::Pushed { .. }
    ));
    assert_eq!(rev(&bare, "refs/heads/main").unwrap(), head);
    assert_eq!(git(&root, &["config", "branch.main.remote"]), "origin");
}

#[test]
fn addresses_and_refspecs_are_read_as_git_reads_them() {
    use super::network::refspec_stays_in_remote;
    use crate::core::git_ops::fingerprint::is_local_address;
    for local in [
        "/srv/r.git",
        "./up.git",
        "../r",
        "file:///srv/r",
        "C:\\r",
        "C:/r",
        "dir/with:colon",
        "../日本.git",
        "日本.git",
    ] {
        assert!(is_local_address(local), "{local}");
    }
    for remote in [
        "git@github.com:o/r.git",
        "https://github.com/o/r",
        "ssh://host/r",
        "host:r",
        "日本:x",
    ] {
        assert!(!is_local_address(remote), "{remote}");
    }
    assert!(refspec_stays_in_remote(
        "+refs/heads/*:refs/remotes/origin/*",
        "origin"
    ));
    assert!(refspec_stays_in_remote("^refs/heads/secret", "origin"));
    assert!(refspec_stays_in_remote("refs/heads/main", "origin"));
    assert!(!refspec_stays_in_remote(
        "+refs/heads/w*:refs/heads/w*",
        "origin"
    ));
    assert!(!refspec_stays_in_remote(
        "+refs/heads/*:refs/remotes/other/*",
        "origin"
    ));
    assert!(!refspec_stays_in_remote("+refs/*:refs/*", "origin"));
    assert!(!refspec_stays_in_remote(
        "+refs/heads/*:refs/tags/*",
        "origin"
    ));
    assert!(!refspec_stays_in_remote(
        "+refs/tags/v*:refs/tags/*",
        "origin"
    ));
    // Any tag destination, even from the same names: prune would delete
    // local-only tags.
    assert!(!refspec_stays_in_remote(
        "+refs/tags/v*:refs/tags/v*",
        "origin"
    ));
    assert!(!refspec_stays_in_remote(
        "+refs/tags/*:refs/tags/*",
        "origin"
    ));
}

#[test]
fn a_tag_refspec_is_refused_so_prune_never_deletes_a_local_tag() {
    if !git_available() {
        return;
    }
    let (_tmp, root, _bare) = with_origin();
    git(&root, &["tag", "mine-only"]);
    git(
        &root,
        &[
            "config",
            "--add",
            "remote.origin.fetch",
            "+refs/tags/*:refs/tags/*",
        ],
    );
    let repo = open(&root);
    let err = trusted(&repo)
        .fetch(&FetchTarget::All, &quiet())
        .unwrap_err();
    assert!(
        err.contains("could overwrite or delete local branches"),
        "{err}"
    );
    assert!(
        rev(&root, "refs/tags/mine-only").is_some(),
        "the local tag is kept"
    );
}

#[test]
fn a_remote_with_a_multibyte_path_reads_without_a_panic_and_counts_as_local() {
    if !git_available() {
        return;
    }
    let (_tmp, root, _bare) = with_origin();
    git(&root, &["remote", "add", "jp", "../日本.git"]);
    let repo = open(&root);
    let scan = repo.trust_scan().unwrap();
    assert!(scan.local_remotes.iter().any(|r| r.name == "jp"));
    let remotes = repo.remotes().unwrap();
    let local = Some(crate::core::git_ops::remotes::PushBlock::LocalFolder);
    assert_eq!(remotes.iter().find(|r| r.name == "jp").unwrap().push_block, local);
    assert_eq!(
        remotes.iter().find(|r| r.name == "origin").unwrap().push_block,
        local,
        "a plain path"
    );
}

#[test]
fn status_names_the_push_remote_and_whether_the_upstream_has_the_same_name() {
    if !git_available() {
        return;
    }
    let (_tmp, root, _bare) = with_origin();
    let repo = open(&root);
    let status = repo.status().unwrap();
    assert!(status.upstream_same_name);
    assert_eq!(status.push_remote.as_deref(), Some("origin"));
    assert_eq!(
        status.push_block,
        Some(crate::core::git_ops::remotes::PushBlock::LocalFolder),
        "origin is a folder here"
    );
    // A nested remote branch with the same last part is not the same name.
    git(&root, &["switch", "-q", "-c", "feature"]);
    git(&root, &["config", "branch.feature.remote", "origin"]);
    git(
        &root,
        &["config", "branch.feature.merge", "refs/heads/team/feature"],
    );
    assert!(!open(&root).status().unwrap().upstream_same_name);
    // A server address is not local.
    git(
        &root,
        &[
            "remote",
            "set-url",
            "origin",
            "https://example.invalid/r.git",
        ],
    );
    assert_eq!(open(&root).status().unwrap().push_block, None);
}

#[cfg(unix)]
#[test]
fn a_pull_runs_nothing_from_a_git_folder_left_in_a_checkout() {
    use super::tests::{touch_vendor, with_leftover_git_folder};
    if !git_available() {
        return;
    }
    let (_tmp, root, marker) = with_leftover_git_folder();
    let bare = bare_beside(&root, "origin.git");
    git(&root, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&root, &["push", "-q", "-u", "origin", "main"]);
    git(&root, &["push", "-q", "origin", "with-vendor:main"]);
    git(&root, &["config", "merge.autoStash", "true"]);
    let before = git(&root, &["rev-parse", "HEAD"]);
    std::fs::write(root.join("a.txt"), "local change\n").unwrap();
    touch_vendor(&root);
    let _ = std::fs::remove_file(&marker);
    git(&root, &["merge", "--ff-only", "with-vendor"]);
    assert!(marker.exists(), "plain git runs the program");
    git(&root, &["reset", "-q", "--hard", &before]);

    std::fs::write(root.join("a.txt"), "local change\n").unwrap();
    touch_vendor(&root);
    std::fs::remove_file(&marker).unwrap();
    let repo = open(&root);
    let pulled = trusted(&repo).pull(PullMode::FastForward, false, &quiet()).unwrap();
    assert!(matches!(pulled, PullOutcome::Updated { .. }), "{pulled:?}");
    assert!(!marker.exists(), "the pull ran the program");
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "local change\n");
}
