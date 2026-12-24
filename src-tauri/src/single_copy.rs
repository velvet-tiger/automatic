//! One running copy of the app per user and data folder.
//!
//! The running copy owns the agent sessions, orchestrators and merge queues
//! saved in the Automatic data folder. A second copy would drive them too,
//! so [`run_as_owner`] starts the app only in the copy that holds an
//! exclusive OS lock on a file in the data folder. The OS releases the lock
//! when the process ends, crashes included.
//!
//! A copy that does not get the lock leaves its arguments in a request file,
//! `<id>.json`. The owner shows its window, takes any link in the arguments,
//! then renames the file to `<id>.shown`. Only that name tells the other
//! copy it may exit. A new owner clears the folder, and a copy whose request
//! vanished without an answer asks again.
//!
//! Files, not a socket or `tauri-plugin-single-instance`: that plugin's
//! macOS socket has a fixed path in `/tmp`, where another account can hold
//! it, and on Linux it needs D-Bus. The data folder belongs to the user on
//! every system, and a debug build has its own. Only the user can open the
//! lock's folder: any account that could read the lock file could lock it.
//!
//! Only the desktop app calls this. The CLI, `mcp-serve` and `mcp-proxy` run
//! beside it.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The folder in the data folder that holds the lock and the requests.
/// Erasing the app's data leaves it in place: a new lock file would let a
/// second copy in while this one runs.
pub const FOLDER: &str = "running-copy";

const LOCK: &str = "lock";

/// How long a copy waits for the one that is open. A restart starts the new
/// process before the old one has ended, so the lock is not free at once.
const WAIT: Duration = Duration::from_secs(10);

/// How often a waiting copy looks again.
const RETRY: Duration = Duration::from_millis(50);

/// How often the owner looks for requests.
const POLL: Duration = Duration::from_millis(300);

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

/// How [`run_as_owner`] ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// This was the running copy, and the app has ended.
    Ran,
    /// The copy that is already open has shown its window.
    HandedOver,
    /// Neither. The sentence is for the user, who must see it.
    Failed(String),
}

/// Run `app` if this process becomes the one running copy for `data_dir`,
/// holding the lock until `app` returns or the process ends. Otherwise hand
/// `args`, this process's argv, to the copy that is open. Blocks for up to
/// [`WAIT`] before it does either.
///
/// `app` gets the other copies' requests, which it must answer once its
/// window can show.
pub fn run_as_owner(data_dir: &Path, args: &[String], app: impl FnOnce(OtherCopies)) -> Outcome {
    match claim(data_dir, args) {
        Ok(Claim::Owner(_lock)) => {
            app(OtherCopies { data_dir: data_dir.to_path_buf() });
            Outcome::Ran
        }
        Ok(Claim::HandedOver) => Outcome::HandedOver,
        Err(message) => Outcome::Failed(message),
    }
}

/// Become the one running copy for `data_dir`, or hand `args` to the copy
/// that is. Blocks for up to [`WAIT`].
///
/// An error is a sentence for the user: the open copy did not answer, or the
/// lock could not be used.
pub fn claim(data_dir: &Path, args: &[String]) -> Result<Claim, String> {
    claim_within(data_dir, args, WAIT)
}

fn claim_within(data_dir: &Path, args: &[String], wait: Duration) -> Result<Claim, String> {
    let folder = data_dir.join(FOLDER);
    let path = folder.join(LOCK);
    let unusable = |e: std::io::Error| format!("Automatic could not check whether it is already open, using {}: {}", path.display(), e);
    fs::create_dir_all(data_dir).map_err(unusable)?;
    private::folder(&folder).map_err(unusable)?;
    let file = private::file(&path).map_err(unusable)?;
    let deadline = Instant::now() + wait;
    let mut request: Option<Request> = None;
    loop {
        match file.try_lock() {
            Ok(()) => {
                drop(request);
                clear_requests(&folder);
                return Ok(Claim::Owner(OwnerLock(file)));
            }
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(e)) => return Err(unusable(e)),
        }
        match &request {
            Some(left) if left.shown().exists() => return Ok(Claim::HandedOver),
            Some(left) if left.path.exists() => {}
            // Not asked yet, or a new owner cleared the folder.
            _ => request = Some(Request::leave(&folder, args)?),
        }
        if Instant::now() >= deadline {
            return Err("Automatic is already open, but it did not respond. Quit it, then open Automatic again.".into());
        }
        std::thread::sleep(RETRY);
    }
}

/// Delete everything in `folder` but the lock: what copies that were stopped
/// while they waited left behind. One that still waits asks again.
fn clear_requests(folder: &Path) {
    let Ok(files) = fs::read_dir(folder) else { return };
    for file in files.flatten().filter(|file| file.file_name() != LOCK) {
        // What stays is answered as if it were new, which shows the window.
        let _ = fs::remove_file(file.path());
    }
}

/// Opens the lock's folder and files so that only the user can use them.
/// Refuses a symlink, which could lead to a folder others can use.
#[cfg(unix)]
mod private {
    use super::*;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

    pub fn folder(path: &Path) -> std::io::Result<()> {
        match fs::DirBuilder::new().mode(0o700).create(path) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        // Set through the open folder, so a swapped path changes nothing.
        let opened = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY).open(path)?;
        opened.set_permissions(fs::Permissions::from_mode(0o700))
    }

    pub fn file(path: &Path) -> std::io::Result<File> {
        let file = OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(path)?;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        Ok(file)
    }
}

/// Windows keeps the user's profile folder closed to other accounts.
#[cfg(not(unix))]
mod private {
    use super::*;

    pub fn folder(path: &Path) -> std::io::Result<()> {
        fs::create_dir_all(path)
    }

    pub fn file(path: &Path) -> std::io::Result<File> {
        OpenOptions::new().create(true).truncate(false).write(true).open(path)
    }
}

/// This process's request. Dropping it takes its files away.
struct Request {
    path: PathBuf,
}

impl Request {
    fn leave(folder: &Path, args: &[String]) -> Result<Self, String> {
        use std::io::Write;
        let failed = |e: std::io::Error| format!("Automatic is already open, but could not be told to show its window: {}", e);
        let id = uuid::Uuid::new_v4().simple().to_string();
        let part = folder.join(format!("{}.part", id));
        let request = Self { path: folder.join(format!("{}.json", id)) };
        private::file(&part).and_then(|mut file| file.write_all(serde_json::json!(args).to_string().as_bytes())).map_err(failed)?;
        fs::rename(&part, &request.path).map_err(failed)?;
        Ok(request)
    }

    /// The name the file gets once the window is up.
    fn shown(&self) -> PathBuf {
        self.path.with_extension("shown")
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        // At most one of the two exists.
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_file(self.shown());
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
        if let Err(e) = fs::rename(&self.path, self.path.with_extension("shown")) {
            // The other copy gave up and withdrew it, or shows a message.
            eprintln!("[automatic] could not answer another copy of the app: {}", e);
        }
    }
}

/// The requests waiting in `data_dir`.
pub fn pending_requests(data_dir: &Path) -> Vec<PendingRequest> {
    // No folder is no requests. A folder that cannot be read leaves the
    // other copy to time out with its message.
    let Ok(files) = fs::read_dir(data_dir.join(FOLDER)) else { return Vec::new() };
    files
        .flatten()
        .map(|file| file.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        // A file that vanishes here was withdrawn.
        .filter_map(|path| Some(PendingRequest { args: serde_json::from_str(&fs::read_to_string(&path).ok()?).ok()?, path }))
        .collect()
}

/// The other copies of the app the user starts while this one runs.
#[must_use = "without answers, another copy waits and then shows an error"]
pub struct OtherCopies {
    data_dir: PathBuf,
}

impl OtherCopies {
    /// Give each request to `handle` once, on a thread of its own, for as
    /// long as the process runs. `handle` must call
    /// [`PendingRequest::answer`] once the window is up.
    pub fn answer_with(self, handle: impl Fn(PendingRequest) + Send + 'static) {
        std::thread::spawn(move || {
            let mut given = HashSet::new();
            loop {
                let pending = pending_requests(&self.data_dir);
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
    fn the_app_runs_with_the_lock_held_and_other_copies_answered() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let outcome = run_as_owner(dir.path(), &args(), |others| {
            assert!(claim_within(dir.path(), &args(), SHORT).unwrap_err().contains("already open"), "the lock is held");
            others.answer_with(move |request| {
                tx.send(request.args.clone()).unwrap();
                request.answer();
            });
            let second = run_as_owner(dir.path(), &args(), |_| panic!("a second copy must not run"));
            assert_eq!(second, Outcome::HandedOver);
        });
        assert_eq!(outcome, Outcome::Ran);
        assert_eq!(rx.recv_timeout(LONG).unwrap(), args());
        let left: Vec<_> = fs::read_dir(dir.path().join(FOLDER)).unwrap().flatten().map(|file| file.file_name()).collect();
        assert_eq!(left, [LOCK], "the answered request is gone");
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
    fn a_request_that_vanished_is_not_an_answer() {
        let dir = tempfile::tempdir().unwrap();
        let _owner = owner(dir.path());
        let path = dir.path().to_path_buf();
        let second = std::thread::spawn(move || claim_within(&path, &args(), LONG));
        let next = |not: Option<&Path>| loop {
            if let Some(request) = pending_requests(dir.path()).into_iter().find(|request| Some(request.path.as_path()) != not) {
                return request;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let first = next(None);
        fs::remove_file(&first.path).unwrap();
        next(Some(&first.path)).answer();
        assert!(matches!(second.join().unwrap().unwrap(), Claim::HandedOver), "it asked again and was answered");
    }

    #[test]
    fn a_new_owner_clears_what_stopped_copies_left() {
        let dir = tempfile::tempdir().unwrap();
        drop(owner(dir.path()));
        let folder = dir.path().join(FOLDER);
        for name in ["a.json", "b.shown", "c.part"] {
            fs::write(folder.join(name), "[]").unwrap();
        }
        let _owner = owner(dir.path());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "only the lock");
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_reach_the_lock() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(FOLDER);
        // As an earlier build left them.
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join(LOCK), "").unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(folder.join(LOCK), fs::Permissions::from_mode(0o644)).unwrap();
        let _owner = owner(dir.path());
        let request = Request::leave(&folder, &args()).unwrap();
        assert_eq!((mode(&folder), mode(&folder.join(LOCK)), mode(&request.path)), (0o700, 0o600, 0o600));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_in_place_of_the_folder_or_lock_is_refused() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let other = tempfile::tempdir().unwrap();
        fs::set_permissions(other.path(), fs::Permissions::from_mode(0o755)).unwrap();
        let dir = tempfile::tempdir().unwrap();
        symlink(other.path(), dir.path().join(FOLDER)).unwrap();
        assert!(claim_within(dir.path(), &args(), SHORT).unwrap_err().contains("could not check"));
        assert_eq!(fs::metadata(other.path()).unwrap().permissions().mode() & 0o777, 0o755, "the target is untouched");
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(FOLDER)).unwrap();
        fs::write(other.path().join("x"), "").unwrap();
        symlink(other.path().join("x"), dir.path().join(FOLDER).join(LOCK)).unwrap();
        assert!(claim_within(dir.path(), &args(), SHORT).unwrap_err().contains("could not check"));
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
