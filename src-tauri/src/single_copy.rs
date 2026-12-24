//! One running copy of the app per user and data folder.
//!
//! The running copy owns the agent sessions, orchestrators and merge queues
//! saved in the Automatic data folder. A second copy would drive them too,
//! so [`claim`] runs before any of that work and only one copy gets past it.
//!
//! Ownership is an exclusive OS lock on a file in the data folder. The OS
//! releases it when the process ends, crashes included. A copy that does not
//! get the lock leaves its arguments in a request file. The owner shows its
//! window, opens any link in the arguments, then deletes the file, which
//! tells the other copy it may exit.
//!
//! Files, not a socket or `tauri-plugin-single-instance`: that plugin's
//! macOS socket has a fixed path in `/tmp`, where another account can hold
//! it, and on Linux it needs D-Bus. The data folder belongs to the user on
//! every system, and a debug build has its own.
//!
//! Only the desktop app calls this. The CLI, `mcp-serve` and `mcp-proxy` run
//! beside it.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// The folder in the data folder that holds the lock and the requests.
/// Erasing the app's data leaves it in place: a new lock file would let a
/// second copy in while this one runs.
pub const FOLDER: &str = "running-copy";

/// How long a copy waits for the one that is open. A restart starts the new
/// process before the old one has ended, so the lock is not free at once.
const WAIT: Duration = Duration::from_secs(10);

/// How often a waiting copy looks again.
const RETRY: Duration = Duration::from_millis(50);

/// How often the owner looks for requests.
const POLL: Duration = Duration::from_millis(300);

/// A request older than this has nobody waiting for it any more. Longer than
/// [`WAIT`].
const STALE: Duration = Duration::from_secs(30);

/// What [`claim`] decided.
#[derive(Debug)]
pub enum Claim {
    /// This process owns the data folder's sessions while it holds the lock.
    Owner(OwnerLock),
    /// The copy that is already open has shown its window. Exit.
    HandedOver,
}

/// Holds the lock until it is dropped or the process ends.
#[derive(Debug)]
pub struct OwnerLock(#[allow(dead_code)] File);

/// Become the one running copy for `data_dir`, or hand `args`, this
/// process's argv, to the copy that is. Blocks for up to [`WAIT`].
///
/// An error is a sentence for the user: the open copy did not answer, or the
/// lock could not be used. The caller must show it and not start the app.
pub fn claim(data_dir: &Path, args: &[String]) -> Result<Claim, String> {
    claim_within(data_dir, args, WAIT)
}

fn claim_within(data_dir: &Path, args: &[String], wait: Duration) -> Result<Claim, String> {
    let folder = data_dir.join(FOLDER);
    fs::create_dir_all(&folder).map_err(|e| format!("Automatic could not create {}: {}", folder.display(), e))?;
    let path = folder.join("lock");
    let unusable = |e: std::io::Error| format!("Automatic could not check whether it is already open, using {}: {}", path.display(), e);
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(&path).map_err(unusable)?;
    let deadline = Instant::now() + wait;
    let mut request: Option<Request> = None;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Claim::Owner(OwnerLock(file))),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(e)) => return Err(unusable(e)),
        }
        match &request {
            None => request = Some(Request::leave(&folder, args)?),
            Some(request) if !request.0.exists() => return Ok(Claim::HandedOver),
            Some(_) => {}
        }
        if Instant::now() >= deadline {
            return Err("Automatic is already open, but it did not respond. Quit it, then open Automatic again.".into());
        }
        std::thread::sleep(RETRY);
    }
}

/// This process's request file. Dropping it withdraws the request.
struct Request(PathBuf);

impl Request {
    fn leave(folder: &Path, args: &[String]) -> Result<Self, String> {
        let path = folder.join(format!("{}.json", uuid::Uuid::new_v4().simple()));
        let text = serde_json::to_string(args).map_err(|e| format!("Automatic could not pass on its arguments: {}", e))?;
        crate::core::replace_via_temp(&path, &text)?;
        Ok(Self(path))
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        // Already gone when the owner answered it.
        let _ = fs::remove_file(&self.0);
    }
}

/// A request from another copy that waits for the owner's answer.
pub struct PendingRequest {
    /// The other copy's argv.
    pub args: Vec<String>,
    path: PathBuf,
}

impl PendingRequest {
    /// Tell the other copy that the window is up, so it exits.
    pub fn answer(self) {
        if let Err(e) = fs::remove_file(&self.path) {
            // The other copy gave up and withdrew it, or shows a message.
            eprintln!("[automatic] could not answer another copy of the app: {}", e);
        }
    }
}

/// The requests waiting in `data_dir`. Deletes those nobody waits for.
pub fn pending_requests(data_dir: &Path) -> Vec<PendingRequest> {
    // No folder is no requests. A folder that cannot be read leaves the
    // other copy to time out with its message.
    let Ok(files) = fs::read_dir(data_dir.join(FOLDER)) else { return Vec::new() };
    let mut pending = Vec::new();
    for path in files.flatten().map(|file| file.path()).filter(|path| path.extension().is_some_and(|ext| ext == "json")) {
        // A file that vanishes here was withdrawn.
        let Ok(text) = fs::read_to_string(&path) else { continue };
        let written = fs::metadata(&path).and_then(|meta| meta.modified());
        let stale = written.is_ok_and(|at| SystemTime::now().duration_since(at).is_ok_and(|age| age > STALE));
        match serde_json::from_str(&text) {
            Ok(args) if !stale => pending.push(PendingRequest { args, path }),
            _ => {
                // Nobody waits for it, so a failed delete only repeats this.
                let _ = fs::remove_file(&path);
            }
        }
    }
    pending
}

/// Give each request in `data_dir` to `handle` once, on a thread of its own,
/// for as long as the process runs. `handle` must call
/// [`PendingRequest::answer`] once the window is up.
pub fn watch_requests(data_dir: PathBuf, handle: impl Fn(PendingRequest) + Send + 'static) {
    std::thread::spawn(move || {
        let mut given = HashSet::new();
        loop {
            let pending = pending_requests(&data_dir);
            given.retain(|path| pending.iter().any(|request| &request.path == path));
            for request in pending {
                if given.insert(request.path.clone()) {
                    handle(request);
                }
            }
            std::thread::sleep(POLL);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Duration = Duration::from_millis(300);
    const LONG: Duration = Duration::from_secs(20);

    fn args() -> Vec<String> {
        vec!["automatic".into(), "automatic://install?x=1".into()]
    }

    fn owner(dir: &Path) -> OwnerLock {
        match claim_within(dir, &args(), SHORT).unwrap() {
            Claim::Owner(lock) => lock,
            Claim::HandedOver => panic!("nobody else is open"),
        }
    }

    #[test]
    fn a_second_copy_hands_its_arguments_over_and_leaves() {
        let dir = tempfile::tempdir().unwrap();
        let _owner = owner(dir.path());
        let (tx, rx) = std::sync::mpsc::channel();
        watch_requests(dir.path().to_path_buf(), move |request| {
            tx.send(request.args.clone()).unwrap();
            request.answer();
        });
        assert!(matches!(claim_within(dir.path(), &args(), LONG).unwrap(), Claim::HandedOver));
        assert_eq!(rx.recv_timeout(LONG).unwrap(), args());
        assert!(pending_requests(dir.path()).is_empty());
    }

    #[test]
    fn a_copy_nobody_answers_reports_it_and_withdraws_its_request() {
        let dir = tempfile::tempdir().unwrap();
        let _owner = owner(dir.path());
        assert!(claim_within(dir.path(), &args(), SHORT).unwrap_err().contains("already open"));
        assert!(pending_requests(dir.path()).is_empty());
    }

    #[test]
    fn a_restarted_copy_waits_for_the_old_one_to_end() {
        let dir = tempfile::tempdir().unwrap();
        let old = owner(dir.path());
        let path = dir.path().to_path_buf();
        let new = std::thread::spawn(move || claim_within(&path, &args(), LONG));
        while pending_requests(dir.path()).is_empty() {
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(old);
        assert!(matches!(new.join().unwrap().unwrap(), Claim::Owner(_)));
        assert!(pending_requests(dir.path()).is_empty(), "it does not ask itself");
    }

    #[test]
    fn a_lock_that_cannot_be_used_is_an_error_not_ownership() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(FOLDER).join("lock")).unwrap();
        assert!(claim_within(dir.path(), &args(), SHORT).unwrap_err().contains("could not check"));
    }

    #[test]
    fn requests_nobody_waits_for_are_deleted_unanswered() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(FOLDER);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("broken.json"), "{").unwrap();
        fs::write(folder.join("old.json"), "[]").unwrap();
        let old = SystemTime::now() - STALE * 2;
        File::options().write(true).open(folder.join("old.json")).unwrap().set_modified(old).unwrap();
        assert!(pending_requests(dir.path()).is_empty());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    }

    #[test]
    fn erasing_the_apps_data_keeps_the_lock() {
        let home = tempfile::tempdir().unwrap();
        crate::core::with_test_home(home.path().to_path_buf(), || {
            let dir = crate::core::get_automatic_dir().unwrap();
            let _owner = owner(&dir);
            fs::write(dir.join("other.json"), "{}").unwrap();
            crate::core::erase_app_data().unwrap();
            assert!(!dir.join("other.json").exists());
            assert!(claim_within(&dir, &args(), SHORT).is_err(), "this copy still owns the folder");
        });
    }
}
