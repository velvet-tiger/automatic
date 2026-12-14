use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::registry::{pty_size, TerminalEvents, TerminalExit, TerminalRegistry};
use super::shell::{self, ShellCommand};
use super::utf8::Utf8Stream;

// ── Pure parts ───────────────────────────────────────────────────────────────

#[test]
fn utf8_stream_holds_a_character_split_across_reads() {
    let mut stream = Utf8Stream::default();
    let bytes = "héllo €".as_bytes();
    // 'é' is two bytes and '€' three. Split inside each of them.
    let first = stream.push(&bytes[..2]);
    let second = stream.push(&bytes[2..8]);
    let third = stream.push(&bytes[8..]);
    assert_eq!(first, "h");
    assert_eq!(second, "éllo ");
    assert_eq!(third, "€");
    assert_eq!(stream.finish(), "");
}

#[test]
fn utf8_stream_replaces_invalid_bytes_and_a_dangling_start() {
    let mut stream = Utf8Stream::default();
    assert_eq!(stream.push(&[b'a', 0xff, b'b']), "a\u{fffd}b");
    assert_eq!(stream.push(&[0xe2, 0x82]), "");
    assert_eq!(stream.finish(), "\u{fffd}");
}

#[test]
fn starting_folder_refuses_a_missing_folder() {
    let missing = std::env::temp_dir().join(format!("no-such-folder-{}", uuid::Uuid::new_v4()));
    let err = shell::starting_folder(Some(&missing), None).unwrap_err();
    assert!(err.contains("Cannot start a terminal in"), "{}", err);
}

#[test]
fn starting_folder_refuses_a_file_and_a_relative_path() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("file.txt");
    std::fs::write(&file, "x").unwrap();
    assert!(shell::starting_folder(Some(&file), None)
        .unwrap_err()
        .contains("not a folder"));
    assert!(shell::starting_folder(Some(Path::new("relative")), None)
        .unwrap_err()
        .contains("absolute"));
}

#[test]
fn starting_folder_uses_home_only_when_no_folder_is_given() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().to_path_buf();
    assert_eq!(
        shell::starting_folder(None, Some(home.clone())).unwrap(),
        home
    );
    assert!(shell::starting_folder(None, None)
        .unwrap_err()
        .contains("home folder"));
}

#[test]
fn shells_start_as_login_shells_and_windows_falls_back_to_powershell() {
    assert_eq!(
        shell::login_shell("/bin/zsh".to_string()),
        ShellCommand {
            program: "/bin/zsh".to_string(),
            args: vec!["-l".to_string()]
        }
    );
    assert_eq!(
        shell::windows_shell(Some("C:\\cmd.exe".to_string())).program,
        "C:\\cmd.exe"
    );
    assert_eq!(
        shell::windows_shell(Some("  ".to_string())).program,
        "powershell.exe"
    );
    assert_eq!(shell::windows_shell(None).program, "powershell.exe");
}

#[test]
fn pty_size_refuses_an_empty_window() {
    assert!(pty_size(0, 24).is_err());
    assert!(pty_size(80, 0).is_err());
    assert_eq!(pty_size(80, 24).unwrap().cols, 80);
}

#[test]
fn open_refuses_a_folder_that_does_not_exist() {
    let registry = TerminalRegistry::default();
    let missing = std::env::temp_dir().join(format!("no-such-folder-{}", uuid::Uuid::new_v4()));
    let err = registry
        .open(Some(&missing), 80, 24, Arc::new(Collected::default()))
        .unwrap_err();
    assert!(err.contains("Cannot start a terminal in"), "{}", err);
    assert!(registry.list().is_empty());
    assert_eq!(registry.running_threads(), 0);
}

// ── A real shell ─────────────────────────────────────────────────────────────

/// Collects every event, and wakes a waiting test on each one.
#[derive(Default)]
struct Collected {
    state: Mutex<(String, Option<TerminalExit>)>,
    changed: Condvar,
}

impl TerminalEvents for Collected {
    fn output(&self, _id: &str, data: String) {
        self.state.lock().unwrap().0.push_str(&data);
        self.changed.notify_all();
    }

    fn exited(&self, _id: &str, exit: TerminalExit) {
        self.state.lock().unwrap().1 = Some(exit);
        self.changed.notify_all();
    }
}

impl Collected {
    /// Wait up to `limit` for `done` to hold. Panics with the output so far.
    fn wait_for(
        &self,
        limit: Duration,
        what: &str,
        done: impl Fn(&(String, Option<TerminalExit>)) -> bool,
    ) {
        let deadline = Instant::now() + limit;
        let mut state = self.state.lock().unwrap();
        while !done(&state) {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(
                !left.is_zero(),
                "timed out waiting for {}; output so far: {:?}",
                what,
                state.0
            );
            state = self.changed.wait_timeout(state, left).unwrap().0;
        }
    }
}

fn wait_until(limit: Duration, what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + limit;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {}", what);
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Whether a process with `pid` still exists (a zombie counts).
#[cfg(unix)]
fn process_exists(pid: u32) -> bool {
    // Safety: signal 0 only checks that the process exists.
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

/// `/bin/sh` with no profile, so the test does not depend on the user's
/// shell setup or on how long it takes to load.
#[cfg(unix)]
fn plain_sh() -> ShellCommand {
    ShellCommand {
        program: "/bin/sh".to_string(),
        args: Vec::new(),
    }
}

#[cfg(unix)]
#[test]
fn a_shell_echoes_resizes_and_is_gone_after_close() {
    let registry = TerminalRegistry::default();
    let dir = tempfile::tempdir().unwrap();
    let events = Arc::new(Collected::default());
    let id = registry
        .open_with(
            &plain_sh(),
            dir.path(),
            pty_size(80, 24).unwrap(),
            events.clone(),
        )
        .unwrap();

    let listed = registry.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, id);
    let pid = listed[0].pid.expect("the shell has a pid");

    // The marker is split in the command so the echoed input cannot match it.
    registry.write(&id, "echo hel\"\"lo-from-pty\n").unwrap();
    events.wait_for(Duration::from_secs(10), "echo output", |s| {
        s.0.contains("hello-from-pty")
    });

    registry.resize(&id, 120, 40).unwrap();
    registry.write(&id, "stty size\n").unwrap();
    events.wait_for(Duration::from_secs(10), "the new size", |s| {
        s.0.contains("40 120")
    });

    registry.close(&id).unwrap();
    assert!(registry.list().is_empty());
    assert!(registry.write(&id, "echo late\n").is_err());

    wait_until(
        Duration::from_secs(10),
        "the reader, writer and waiter to stop",
        || registry.running_threads() == 0,
    );
    wait_until(Duration::from_secs(10), "the shell to be gone", || {
        !process_exists(pid)
    });
    events.wait_for(Duration::from_secs(1), "the exit event", |s| s.1.is_some());
}

#[cfg(unix)]
#[test]
fn a_shell_that_exits_reports_its_status() {
    let registry = TerminalRegistry::default();
    let dir = tempfile::tempdir().unwrap();
    let events = Arc::new(Collected::default());
    let id = registry
        .open_with(
            &plain_sh(),
            dir.path(),
            pty_size(80, 24).unwrap(),
            events.clone(),
        )
        .unwrap();

    registry.write(&id, "exit 3\n").unwrap();
    events.wait_for(Duration::from_secs(10), "the exit event", |s| s.1.is_some());
    let exit = events.state.lock().unwrap().1.clone().unwrap();
    assert_eq!(
        exit,
        TerminalExit {
            exit_code: Some(3),
            signal: None
        }
    );

    // An exited shell keeps its tab until the user closes it.
    assert_eq!(registry.list().len(), 1);
    registry.close(&id).unwrap();
    wait_until(Duration::from_secs(10), "the threads to stop", || {
        registry.running_threads() == 0
    });
}

#[cfg(unix)]
#[test]
fn close_all_ends_every_shell() {
    let registry = TerminalRegistry::default();
    let dir = tempfile::tempdir().unwrap();
    let mut pids = Vec::new();
    for _ in 0..2 {
        registry
            .open_with(
                &plain_sh(),
                dir.path(),
                pty_size(80, 24).unwrap(),
                Arc::new(Collected::default()),
            )
            .unwrap();
    }
    for info in registry.list() {
        pids.push(info.pid.unwrap());
    }
    registry.close_all();
    assert!(registry.list().is_empty());
    for pid in pids {
        wait_until(Duration::from_secs(10), "each shell to be gone", || {
            !process_exists(pid)
        });
    }
}

// ── Review fixes ─────────────────────────────────────────────────────────────

#[test]
fn the_shell_does_not_inherit_variables_agent_sessions_drop() {
    use super::registry::build_command;
    let mut base = portable_pty::CommandBuilder::new("/bin/sh");
    base.env("CLAUDECODE", "1");
    base.env("ANTHROPIC_BASE_URL", "http://example.invalid");
    base.env("KEEP_ME", "yes");
    let dir = tempfile::tempdir().unwrap();
    let built = build_command(
        base,
        &ShellCommand {
            program: "/bin/sh".into(),
            args: vec![],
        },
        dir.path(),
    );
    assert!(built.get_env("CLAUDECODE").is_none());
    assert!(built.get_env("ANTHROPIC_BASE_URL").is_none());
    assert_eq!(
        built.get_env("KEEP_ME").and_then(|v| v.to_str()),
        Some("yes")
    );
    assert_eq!(
        built.get_env("TERM").and_then(|v| v.to_str()),
        Some("xterm-256color")
    );
}

#[cfg(unix)]
#[test]
fn the_shell_sees_xterm_256color_and_the_app_path() {
    let registry = TerminalRegistry::default();
    let dir = tempfile::tempdir().unwrap();
    let events = Arc::new(Collected::default());
    let id = registry
        .open_with(
            &plain_sh(),
            dir.path(),
            pty_size(400, 24).unwrap(),
            events.clone(),
        )
        .unwrap();
    registry
        .write(&id, "printf 'T=%s;P=%s;\\n' \"$TERM\" \"$PATH\"\n")
        .unwrap();
    let path = std::env::var("PATH").unwrap_or_default();
    let expected = format!("T=xterm-256color;P={};", path);
    events.wait_for(Duration::from_secs(10), "TERM and PATH", |s| {
        s.0.contains(&expected)
    });
    registry.close(&id).unwrap();
    wait_until(Duration::from_secs(10), "the threads to stop", || {
        registry.running_threads() == 0
    });
}

/// A shell that ignores hang-ups, so only a kill ends it.
#[cfg(unix)]
fn hangup_proof_sh() -> ShellCommand {
    ShellCommand {
        program: "/bin/sh".to_string(),
        args: vec!["-c".to_string(), "trap '' HUP; exec /bin/sh".to_string()],
    }
}

#[cfg(unix)]
#[test]
fn closing_never_types_enter_into_a_half_typed_line() {
    let registry = TerminalRegistry::default();
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("ran");
    let events = Arc::new(Collected::default());
    let id = registry
        .open_with(
            &hangup_proof_sh(),
            dir.path(),
            pty_size(200, 24).unwrap(),
            events.clone(),
        )
        .unwrap();
    // Typed but not entered. A newline written on close would run it.
    registry
        .write(&id, &format!("touch '{}'", marker.display()))
        .unwrap();
    events.wait_for(Duration::from_secs(10), "the typed line's echo", |s| {
        s.0.contains("touch")
    });
    registry.close_all();
    std::thread::sleep(Duration::from_millis(800));
    assert!(!marker.exists(), "closing ran the half-typed line");
}

#[cfg(unix)]
#[test]
fn close_does_not_wait_on_a_shell_that_stops_reading() {
    // A background job in its own process group keeps the PTY open after the
    // shell is killed, so a blocked write would never fail by itself.
    if std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("skipped: needs python3 to start a job in its own process group");
        return;
    }
    let registry = TerminalRegistry::default();
    let dir = tempfile::tempdir().unwrap();
    let script = "python3 -c 'import os,time; os.setpgid(0,0); time.sleep(5)' & exec sleep 30";
    let command = ShellCommand {
        program: "/bin/sh".to_string(),
        args: vec!["-c".to_string(), script.to_string()],
    };
    let id = registry
        .open_with(
            &command,
            dir.path(),
            pty_size(80, 24).unwrap(),
            Arc::new(Collected::default()),
        )
        .unwrap();
    // Far more than the tty's input buffer, which nothing reads.
    registry.write(&id, &"x".repeat(64 * 1024)).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    registry.close(&id).unwrap();
    wait_until(
        Duration::from_secs(4),
        "every terminal thread to stop",
        || registry.running_threads() == 0,
    );
}

#[test]
fn chat_input_types_or_submits_one_clean_line() {
    use super::registry::{chat_input, CLEAR_INPUT_LINE};
    assert_eq!(chat_input("ls -la", false).unwrap(), "ls -la");
    #[cfg(unix)]
    assert_eq!(
        chat_input("npm test", true).unwrap(),
        format!("{}npm test\r", CLEAR_INPUT_LINE)
    );
    assert!(chat_input("ls\nrm -rf x", false).is_err());
    assert!(chat_input("ls\u{1b}[201~", false).is_err());
    assert!(chat_input("  ", true).is_err());
}

#[cfg(unix)]
#[test]
fn chat_input_is_refused_while_another_program_has_the_foreground() {
    let registry = TerminalRegistry::default();
    let dir = tempfile::tempdir().unwrap();
    let events = Arc::new(Collected::default());
    let id = registry
        .open_with(
            &plain_sh(),
            dir.path(),
            pty_size(120, 24).unwrap(),
            events.clone(),
        )
        .unwrap();

    // At the idle prompt the shell has the foreground.
    wait_until(
        Duration::from_secs(10),
        "the shell to take chat input",
        || registry.write_from_chat(&id, "echo idle-ok", false).is_ok(),
    );

    // `cat` reads the terminal in the foreground, as vim would.
    registry.write(&id, "\u{15}cat\n").unwrap();
    wait_until(
        Duration::from_secs(10),
        "cat to take the foreground",
        || registry.write_from_chat(&id, "ggdGZZ", false).is_err(),
    );
    let refusal = registry.write_from_chat(&id, "npm test", true).unwrap_err();
    assert!(
        refusal.contains("Another program is running"),
        "{}",
        refusal
    );

    // Enter ends any text typed before cat had the foreground, then Ctrl+D
    // ends cat, and the shell takes the foreground again.
    registry.write(&id, "\n\u{4}").unwrap();
    wait_until(
        Duration::from_secs(10),
        "the shell to take the foreground back",
        || registry.write_from_chat(&id, "echo back", false).is_ok(),
    );

    registry.close(&id).unwrap();
    wait_until(Duration::from_secs(10), "the threads to stop", || {
        registry.running_threads() == 0
    });
}
