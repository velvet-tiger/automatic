//! Runs the built binary to check which command lines reach the desktop app,
//! and that a second copy of the app hands over to the open one.
//!
//! The test holds the app's lock in the child's temporary home, so a child
//! that reaches the app leaves a request and waits for the lock, with no
//! window. The test only ever stops the child it started.
#![cfg(unix)]

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use automatic_lib::single_copy::{claim, pending_requests, Claim};

const LIMIT: Duration = Duration::from_secs(60);

/// A temporary home whose app data folder this test holds the lock of.
struct Home {
    dir: tempfile::TempDir,
    data: PathBuf,
    _owner: Claim,
}

fn home() -> Home {
    let dir = tempfile::tempdir().expect("temp dir");
    // `get_automatic_dir` for the profile the binary was built with.
    let data = dir.path().join(if cfg!(debug_assertions) { ".automatic-dev" } else { ".automatic" });
    let owner = claim(&data, &[]).expect("a new folder can be locked");
    assert!(matches!(owner, Claim::Owner(_)));
    Home { dir, data, _owner: owner }
}

/// Run `automatic args` in `home`. Returns its exit code and the arguments
/// it handed to the open copy, which this test answers for.
fn run(home: &Home, args: &[&str]) -> (i32, Option<Vec<String>>) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_automatic"))
        .args(args)
        .env("HOME", home.dir.path())
        .current_dir(home.dir.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the binary starts");
    let started = Instant::now();
    let mut handed_over = None;
    loop {
        if let Some(status) = child.try_wait().expect("the child can be waited for") {
            return (status.code().expect("the child exits by itself"), handed_over);
        }
        for request in pending_requests(&home.data) {
            handed_over = Some(request.args[1..].to_vec());
            request.answer();
        }
        if started.elapsed() > LIMIT {
            child.kill().expect("the child can be stopped");
            child.wait().expect("the child can be waited for");
            panic!("{:?} did not finish", args);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_command_line_for_the_cli_never_opens_the_app() {
    let home = home();
    for (args, expected) in [
        (&["--json", "memory", "--help"][..], 0),
        (&["nonsense"][..], 2),
        (&["mcp-proxy"][..], 2),
    ] {
        assert_eq!(run(&home, args), (expected, None), "{:?}", args);
    }
}

#[test]
fn a_second_copy_of_the_app_hands_its_arguments_over_and_exits() {
    let home = home();
    for args in [&[][..], &["automatic://install?repo=acme/toolkit"][..]] {
        let handed_over = args.iter().map(|arg| arg.to_string()).collect();
        assert_eq!(run(&home, args), (0, Some(handed_over)));
    }
}
