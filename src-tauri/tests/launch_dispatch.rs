//! Runs the built binary to check that a CLI command line never opens the
//! desktop app.
//!
//! The test holds the app's lock in the child's temporary home. If a command
//! line reached the app by mistake, the child would leave a request and wait
//! for the lock, with no window. The test sees the request, stops the child
//! it started, and fails.
#![cfg(unix)]

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use automatic_lib::single_copy::{claim, pending_requests, Claim};

const LIMIT: Duration = Duration::from_secs(60);

/// The exit code of `automatic args` with its home in `home`, whose app data
/// is in `data`.
fn exit_code(home: &Path, data: &Path, args: &[&str]) -> i32 {
    let mut child = Command::new(env!("CARGO_BIN_EXE_automatic"))
        .args(args)
        .env("HOME", home)
        .current_dir(home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the binary starts");
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("the child can be waited for") {
            return status.code().expect("the child exits by itself");
        }
        let opened_app = !pending_requests(data).is_empty();
        if opened_app || started.elapsed() > LIMIT {
            child.kill().expect("the child can be stopped");
            child.wait().expect("the child can be waited for");
            panic!("{:?} {}", args, if opened_app { "opened the app" } else { "did not finish" });
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_command_line_for_the_cli_never_opens_the_app() {
    let home = tempfile::tempdir().expect("temp dir");
    // `get_automatic_dir` for the profile the binary was built with.
    let data = home.path().join(if cfg!(debug_assertions) { ".automatic-dev" } else { ".automatic" });
    let owner = claim(&data, &[]).expect("a new folder can be locked");
    assert!(matches!(owner, Claim::Owner(_)));
    for (args, expected) in [
        (&["--json", "memory", "--help"][..], 0),
        (&["nonsense"][..], 2),
        (&["mcp-proxy"][..], 2),
    ] {
        assert_eq!(exit_code(home.path(), &data, args), expected, "{:?}", args);
    }
}
