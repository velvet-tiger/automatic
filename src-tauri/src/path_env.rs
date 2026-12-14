//! Fixes up this process's `PATH` so subprocess spawning (npm/pnpm/yarn,
//! editor CLIs, MCP server binaries) can find whatever the user actually has
//! installed.
//!
//! On macOS and Linux, an app launched from Finder/Dock/a desktop launcher
//! does not go through the user's shell profile, so it inherits a minimal
//! system `PATH` (typically just `/usr/bin:/bin:/usr/sbin:/sbin`) — none of
//! nvm, Homebrew, volta, fnm, etc. are on it, even though a terminal in the
//! same account finds them fine. A binary is on disk and detectable with
//! `which` from a terminal, then reported missing from the GUI app, purely
//! because of how it was launched. Windows GUI apps inherit the full
//! registry-configured `PATH` natively, so there's nothing to fix there.
//!
//! The fix (the same one Electron/Tauri apps commonly use, e.g. the
//! `fix-path-env` package): ask the user's own login shell what its `PATH`
//! is, once, and adopt it for the rest of this process's lifetime.
//!
//! # Other variables
//!
//! The same probe reads a short allowlist of other variables,
//! [`ADOPTED_VARS`], that change where an agent keeps its files. Pi's
//! `PI_CODING_AGENT_DIR` is one: exported in `.zshrc`, it moves Pi's
//! user-level folder, and Automatic must write there too. A variable is
//! adopted only when this process did not inherit a value, so an app
//! started from a terminal keeps the value it was started with. The probe
//! reads the shell's exported environment, which is exactly what an agent
//! started from that shell sees. A shell variable that is set but not
//! exported is left out, as the agent would not see it either.
//!
//! # When the shell is slow
//!
//! The startup probe has a short limit so a broken profile cannot hold up
//! launch. A heavy profile (nvm, antigen, pyenv) can pass that limit right
//! after a reboot, when the disk cache is cold and many apps start at once.
//! When that happens, [`fix_path_env`] appends common install folders that
//! exist on disk, and [`reprobe_login_shell_path`] lets a caller that cannot
//! find a binary ask the shell once more with a longer limit.
//!
//! A re-probe calls `std::env::set_var` while other threads are running.
//! Rust's own env reads and `Command` spawns take std's env lock, so they
//! are safe. C code that calls `getenv` without that lock could race it. The
//! window is one `set_var`, once per process, which is accepted here.
//!
//! # Tty safety
//!
//! The probe subprocess is built through [`crate::spawn_safe`], which
//! guarantees stdin is `/dev/null` and — on unix — that the child calls
//! `setsid(2)` before exec. Without those guarantees, an interactive login
//! shell spawned from inside a Claude Code MCP subprocess would inherit
//! Claude's real controlling terminal, call `tcsetpgrp` during its own
//! interactive setup, and take foreground group ownership away from the
//! host process — which then stops on `SIGTTIN` the next time it reads
//! stdin. See [`crate::spawn_safe`] for the full mechanism.

#[cfg(unix)]
use std::ffi::{OsStr, OsString};
#[cfg(unix)]
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::sync::Mutex;
#[cfg(unix)]
use std::time::Duration;

/// Limit for the probe at launch, which blocks app startup. A healthy shell
/// answers well inside it, so it only costs time when the shell hangs. Three
/// seconds was too short for an ordinary zsh profile on a busy restart.
#[cfg(unix)]
const STARTUP_PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// Limit for a re-probe. Callers are already off the UI thread, and waiting
/// longer here beats reporting an installed binary as missing.
#[cfg(unix)]
const REPROBE_TIMEOUT: Duration = Duration::from_secs(15);

/// Markers around the probe's output. An interactive login shell can print
/// banners before the command and logout text after it, so values are taken
/// from between these and nowhere else. Each probe uses a fresh random
/// nonce, so no exported value can contain a marker and forge an entry.
#[cfg(unix)]
#[derive(Debug, Clone)]
struct ProbeMarkers {
    /// Starts the NUL-separated output of `env -0`.
    env: String,
    /// Starts the `PATH`, printed on its own.
    path: String,
    end: String,
}

#[cfg(unix)]
impl ProbeMarkers {
    fn new(nonce: &str) -> Self {
        Self {
            env: format!("__AUTOMATIC_ENV_{nonce}__"),
            path: format!("__AUTOMATIC_PATH_{nonce}__"),
            end: format!("__AUTOMATIC_END_{nonce}__"),
        }
    }

    fn random() -> Self {
        Self::new(&uuid::Uuid::new_v4().simple().to_string())
    }
}

/// Variables other than `PATH` that are adopted from the login shell. Each
/// one changes where an agent reads its files, so Automatic must see the
/// same value the agent does. Keep this list short: every entry is a value
/// the user's profile can set for the whole app.
#[cfg(unix)]
// `CLAUDE_CONFIG_DIR` moves Claude Code's user settings and `.claude.json`.
// Automatic writes the writable-folder entries there, so the GUI must see the
// value an agent started from the shell sees, as the MCP server does.
pub(crate) const ADOPTED_VARS: &[&str] = &["PI_CODING_AGENT_DIR", "CLAUDE_CONFIG_DIR"];

/// What the probe read from the login shell.
#[cfg(unix)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct ShellEnv {
    path: String,
    /// Only names in [`ADOPTED_VARS`], each with a non-empty value.
    vars: Vec<(String, String)>,
}

/// Whether the shell's `PATH` has been adopted, and whether the one allowed
/// re-probe has been used.
#[cfg(unix)]
#[derive(Debug, Default)]
struct ProbeState {
    adopted: bool,
    reprobe_attempted: bool,
}

/// Guarded by a mutex so concurrent re-probes run one shell, not one each.
#[cfg(unix)]
static PROBE_STATE: Mutex<ProbeState> = Mutex::new(ProbeState {
    adopted: false,
    reprobe_attempted: false,
});

/// Adopt the login shell's `PATH` and [`ADOPTED_VARS`]. If the shell does
/// not answer in time, log why and append common install folders instead.
///
/// This is the only place [`ADOPTED_VARS`] are set. It runs before any
/// other thread starts, so `set_var` cannot race a C `getenv`, and the
/// folders those variables name cannot move while the app is running.
#[cfg(unix)]
pub fn fix_path_env() {
    // `make fresh` sets a minimal PATH on purpose, to imitate a bare machine.
    if crate::core::is_fresh_run() {
        return;
    }
    let mut state = PROBE_STATE.lock().unwrap_or_else(|e| e.into_inner());
    match probe_login_shell_path(STARTUP_PROBE_TIMEOUT) {
        Ok(env) => {
            std::env::set_var("PATH", &env.path);
            adopt_vars(&env.vars);
            state.adopted = true;
        }
        Err(reason) => {
            eprintln!(
                "[automatic] could not read PATH from the login shell ({}); adding common install folders instead. {} keep the values Automatic was started with until it is restarted",
                reason,
                ADOPTED_VARS.join(", ")
            );
            append_fallback_dirs();
        }
    }
}

#[cfg(not(unix))]
pub fn fix_path_env() {}

/// Ask the login shell for its `PATH` once more, with a longer limit, when
/// the startup probe did not succeed. Callers should look their binary up
/// again afterwards whatever this does: a concurrent caller may have fixed
/// `PATH` while this one waited for the lock.
///
/// Runs the shell at most once per process. A profile that failed twice is
/// unlikely to work on a third try, and each attempt can cost
/// [`REPROBE_TIMEOUT`]. Callers must not be on the UI thread.
///
/// Only `PATH` is adopted here. [`ADOPTED_VARS`] are read at startup alone,
/// see [`fix_path_env`].
#[cfg(unix)]
pub fn reprobe_login_shell_path() {
    // Tests must never replace the test process's PATH or wait on the
    // developer's shell profile.
    if cfg!(test) || crate::core::is_fresh_run() {
        return;
    }
    let mut state = PROBE_STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(env) = reprobe_with(&mut state, || probe_login_shell_path(REPROBE_TIMEOUT)) {
        std::env::set_var("PATH", env.path);
    }
}

#[cfg(not(unix))]
pub fn reprobe_login_shell_path() {}

/// Set each of the shell's variables that this process did not inherit.
#[cfg(unix)]
fn adopt_vars(shell_vars: &[(String, String)]) {
    for (name, value) in vars_to_adopt(shell_vars, |name| std::env::var_os(name)) {
        std::env::set_var(name, value);
    }
}

/// The shell's variables that should be set here: those this process has
/// no value for. An empty inherited value counts as none, as it does for
/// the agents that read these variables.
#[cfg(unix)]
fn vars_to_adopt(
    shell_vars: &[(String, String)],
    inherited: impl Fn(&str) -> Option<OsString>,
) -> Vec<(&str, &str)> {
    shell_vars
        .iter()
        .filter(|(name, _)| inherited(name).is_none_or(|value| value.is_empty()))
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect()
}

/// The re-probe decision, apart from the shell and the environment. Runs
/// `probe` only if neither the startup probe nor an earlier re-probe has
/// been tried to completion, and returns the environment to adopt.
#[cfg(unix)]
fn reprobe_with(
    state: &mut ProbeState,
    probe: impl FnOnce() -> Result<ShellEnv, String>,
) -> Option<ShellEnv> {
    if state.adopted || state.reprobe_attempted {
        return None;
    }
    state.reprobe_attempted = true;
    match probe() {
        Ok(env) => {
            state.adopted = true;
            Some(env)
        }
        Err(reason) => {
            eprintln!(
                "[automatic] re-reading PATH from the login shell failed ({})",
                reason
            );
            None
        }
    }
}

/// The user's shell: `$SHELL`, else zsh (the macOS default) where it is
/// installed, else `/bin/sh`, which every unix has. The `PATH` probe and dev
/// server custom commands both run through it, so a command sees the same
/// shell the adopted `PATH` came from.
#[cfg(unix)]
pub fn user_shell() -> String {
    shell_from(std::env::var("SHELL").ok(), Path::new("/bin/zsh").is_file())
}

/// [`user_shell`]'s choice, given `$SHELL` and whether zsh is installed.
#[cfg(unix)]
fn shell_from(shell_var: Option<String>, zsh_installed: bool) -> String {
    match shell_var.filter(|shell| !shell.trim().is_empty()) {
        Some(shell) => shell,
        None if zsh_installed => "/bin/zsh".to_string(),
        None => "/bin/sh".to_string(),
    }
}

/// Probe the user's shell (see [`user_shell`]).
#[cfg(unix)]
fn probe_login_shell_path(timeout: Duration) -> Result<ShellEnv, String> {
    probe_shell(&user_shell(), timeout)
}

/// The command the probe shell runs. It prints the exported environment
/// with `env -0`, then `PATH` on its own, each after its marker. `PATH`
/// does not depend on `env -0`: where that is missing (BusyBox) or prints
/// something else, only the variables are lost. Plain `;` keeps the syntax
/// valid in sh, bash, zsh and fish. Fish before 3.0 joins a quoted `$PATH`
/// with spaces, as it did before this probe read other variables.
#[cfg(unix)]
fn probe_script(markers: &ProbeMarkers) -> String {
    format!(
        "printf '%s' '{}'; command env -0; printf '%s' '{}'; printf '%s' \"$PATH\"; printf '%s' '{}'",
        markers.env, markers.path, markers.end
    )
}

/// Run `shell` as a login shell, print its environment between fresh
/// markers, and return `PATH` and [`ADOPTED_VARS`], or a short reason the
/// probe failed. Kills the shell if it passes `timeout`.
#[cfg(unix)]
fn probe_shell(shell: &str, timeout: Duration) -> Result<ShellEnv, String> {
    probe_shell_with(shell, timeout, &ProbeMarkers::random())
}

#[cfg(unix)]
fn probe_shell_with(
    shell: &str,
    timeout: Duration,
    markers: &ProbeMarkers,
) -> Result<ShellEnv, String> {
    use std::io::Read;
    use std::time::Instant;

    // The probe uses the tty-safe helper: stdin=/dev/null, stderr=/dev/null,
    // and the child runs in its own session via `setsid`. This is what
    // stops an interactive login shell from grabbing the parent's tty
    // and stalling MCP hosts like Claude Code with `SIGTTIN`.
    let mut cmd = crate::spawn_safe::safe_command_captured(&shell);
    cmd.args(["-ilc", &probe_script(markers)]);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("could not run '{}': {}", shell, e))?;

    // stdout is drained on its own thread so a chatty profile cannot fill
    // the pipe and stall the shell while this thread waits on it. Output
    // arrives in chunks over a channel, never through a join: a background
    // job started by the profile can hold the pipe open long after the
    // shell exits, and nothing here may wait for that job.
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("'{}' has no stdout pipe", shell))?;
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = stdout.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });

    // Bounded wait: a broken shell profile must never block the caller
    // indefinitely. The shell ran under `setsid` with `/dev/null` for
    // stdin/stderr, so nothing it started can touch the host's tty.
    let deadline = Instant::now() + timeout;
    let timed_out = || {
        format!(
            "'{}' did not answer within {} seconds",
            shell,
            timeout.as_secs_f32()
        )
    };
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                kill_process_group(&mut child);
                return Err(timed_out());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(e) => return Err(format!("waiting for '{}' failed: {}", shell, e)),
        }
    };
    if !status.success() {
        return Err(format!("'{}' exited with {}", shell, status));
    }

    // Everything the shell printed is already in the pipe, so this loop
    // normally ends at the first parse. A shell that exits just before the
    // deadline still gets a short grace for the reader thread to pass its
    // output along, rather than a false timeout.
    let drain_deadline = deadline.max(Instant::now() + Duration::from_millis(250));
    let mut output = Vec::new();
    loop {
        if let Some(env) = parse_probe_output(&String::from_utf8_lossy(&output), markers) {
            return Ok(env);
        }
        let remaining = drain_deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(remaining) {
            Ok(chunk) => output.extend_from_slice(&chunk),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Err(format!("'{}' printed no PATH", shell))
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return Err(timed_out()),
        }
    }
}

/// Kill a timed-out child and everything it started, then reap it. The
/// child called `setsid`, so its pid is also its process group id, and
/// signalling the group stops a hung grandchild such as `nvm` too. The
/// signal goes by `killpg`, with no external `kill` to find;
/// `Child::kill` is the fallback for the child itself.
#[cfg(unix)]
pub(crate) fn kill_process_group(child: &mut std::process::Child) {
    signal_group(child.id(), libc::SIGKILL);
    let _ = child.kill();
    let _ = child.wait();
}

/// Send `signal` to the process group `group`. A failure means the group
/// has already ended, which is what the caller wants.
#[cfg(unix)]
pub(crate) fn signal_group(group: u32, signal: libc::c_int) {
    let Ok(group) = libc::pid_t::try_from(group) else { return };
    // Safety: killpg only sends a signal; it touches no memory of ours.
    unsafe {
        libc::killpg(group, signal);
    }
}

/// Pick `PATH` and [`ADOPTED_VARS`] out of the probe's stdout. The
/// variables come from the NUL-separated `NAME=value` entries after the
/// env marker, and `PATH` from the text between the path and end markers.
/// Returns `None` until all three markers have arrived in order and `PATH`
/// is not empty.
#[cfg(unix)]
fn parse_probe_output(stdout: &str, markers: &ProbeMarkers) -> Option<ShellEnv> {
    let env_start = stdout.find(&markers.env)? + markers.env.len();
    let env_len = stdout[env_start..].find(&markers.path)?;
    let path_start = env_start + env_len + markers.path.len();
    let path_len = stdout[path_start..].find(&markers.end)?;
    let path = stdout[path_start..path_start + path_len].trim();
    if path.is_empty() {
        return None;
    }
    // Only entries that `env -0` ended with a NUL count. Output from an
    // `env` that ignored `-0` has none, and must not be read as one entry.
    let env_section = &stdout[env_start..env_start + env_len];
    let terminated = env_section.rfind('\0').map_or("", |i| &env_section[..i]);
    let vars = terminated
        .split('\0')
        .filter_map(|entry| entry.split_once('='))
        .filter(|(name, value)| ADOPTED_VARS.contains(name) && !value.is_empty())
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    Some(ShellEnv {
        path: path.to_string(),
        vars,
    })
}

/// Append the fallback folders that exist on disk to this process's `PATH`.
#[cfg(unix)]
fn append_fallback_dirs() {
    let Some(home) = dirs::home_dir() else {
        return;
    };
    let current = std::env::var_os("PATH").unwrap_or_default();
    let candidates = fallback_dirs(&home);
    match path_with_fallbacks(&current, &candidates, |dir| dir.is_dir()) {
        Ok(path) => std::env::set_var("PATH", path),
        Err(e) => eprintln!("[automatic] could not add fallback folders to PATH: {}", e),
    }
}

/// Folders where package managers and Node tools are commonly installed,
/// in the order they should be searched.
#[cfg(unix)]
fn fallback_dirs(home: &Path) -> Vec<PathBuf> {
    vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/opt/homebrew/sbin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/home/linuxbrew/.linuxbrew/bin"),
        home.join("Library/pnpm"),
        home.join(".local/share/pnpm"),
        home.join(".volta/bin"),
        home.join(".bun/bin"),
        home.join(".local/share/mise/shims"),
        home.join(".asdf/shims"),
        home.join(".local/bin"),
    ]
}

/// `current` with each candidate that `exists` and is not already present
/// appended to the end, so anything the inherited `PATH` names still wins.
#[cfg(unix)]
fn path_with_fallbacks(
    current: &OsStr,
    candidates: &[PathBuf],
    exists: impl Fn(&Path) -> bool,
) -> Result<OsString, std::env::JoinPathsError> {
    // An empty `PATH` splits into one empty entry, which would mean "the
    // current directory" once joined.
    let mut dirs: Vec<PathBuf> = std::env::split_paths(current)
        .filter(|dir| !dir.as_os_str().is_empty())
        .collect();
    for candidate in candidates {
        if exists(candidate) && !dirs.contains(candidate) {
            dirs.push(candidate.clone());
        }
    }
    std::env::join_paths(dirs)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn user_shell_prefers_shell_then_zsh_then_sh() {
        assert_eq!(shell_from(Some("/opt/homebrew/bin/fish".into()), true), "/opt/homebrew/bin/fish");
        assert_eq!(shell_from(Some("  ".into()), true), "/bin/zsh");
        assert_eq!(shell_from(None, true), "/bin/zsh");
        assert_eq!(shell_from(None, false), "/bin/sh");
    }

    fn markers() -> ProbeMarkers {
        ProbeMarkers::new("test")
    }

    /// Probe output with no exported variables and the given `PATH`.
    fn wrapped(path: &str) -> String {
        wrapped_env(&[], path)
    }

    /// Probe output as the script prints it: `env -0` entries, then `PATH`.
    fn wrapped_env(entries: &[(&str, &str)], path: &str) -> String {
        let m = markers();
        let body: String = entries
            .iter()
            .map(|(name, value)| format!("{name}={value}\0"))
            .collect();
        format!("{}{body}{}{path}{}", m.env, m.path, m.end)
    }

    fn parse(out: &str) -> Option<ShellEnv> {
        parse_probe_output(out, &markers())
    }

    fn parsed_path(out: &str) -> Option<String> {
        parse(out).map(|env| env.path)
    }

    fn env_with_path(path: &str) -> ShellEnv {
        ShellEnv {
            path: path.to_string(),
            vars: Vec::new(),
        }
    }

    #[test]
    fn parse_probe_output_ignores_banners_and_logout_text() {
        let out = format!(
            "Welcome to antigen\n\n{}Bye from .zlogout\n",
            wrapped("/opt/homebrew/bin:/usr/bin")
        );
        assert_eq!(
            parsed_path(&out).as_deref(),
            Some("/opt/homebrew/bin:/usr/bin")
        );
    }

    #[test]
    fn parse_probe_output_rejects_missing_markers_and_empty_path() {
        let m = markers();
        assert_eq!(parse(""), None);
        assert_eq!(parse("/usr/bin:/bin"), None);
        assert_eq!(parse(&m.env), None);
        assert_eq!(parse(&format!("{}{}/usr/bin", m.env, m.path)), None);
        assert_eq!(parse(&wrapped("  ")), None);
    }

    #[test]
    fn parse_probe_output_ignores_markers_from_another_probe() {
        let other = ProbeMarkers::new("other");
        let out = format!("{}{}/evil/bin{}", other.env, other.path, other.end);
        assert_eq!(parse(&out), None);
    }

    #[test]
    fn a_value_cannot_forge_path_or_variables() {
        // Every exported value sits inside the env section. Without this
        // probe's nonce, a value naming other markers or entries is just text.
        // A real value cannot hold a NUL, so a newline stands in for one.
        let forged = "__AUTOMATIC_PATH_x__/evil/bin\nPI_CODING_AGENT_DIR=/evil";
        let out = wrapped_env(&[("EVIL", forged)], "/usr/bin");
        assert_eq!(parse(&out), Some(env_with_path("/usr/bin")));
    }

    #[test]
    fn path_comes_from_its_own_section_not_from_env() {
        let out = wrapped_env(&[("PATH", "/from/env")], "/from/printf");
        assert_eq!(parsed_path(&out).as_deref(), Some("/from/printf"));
    }

    #[test]
    fn parse_probe_output_keeps_only_allowlisted_variables() {
        let out = wrapped_env(
            &[
                ("HOME", "/Users/u"),
                ("PI_CODING_AGENT_DIR", "~/work/pi"),
                ("SECRET_TOKEN", "do-not-keep"),
            ],
            "/usr/bin",
        );
        assert_eq!(
            parse(&out),
            Some(ShellEnv {
                path: "/usr/bin".into(),
                vars: vec![("PI_CODING_AGENT_DIR".into(), "~/work/pi".into())],
            })
        );
    }

    #[test]
    fn parse_probe_output_keeps_equals_signs_and_newlines_in_values() {
        let out = wrapped_env(&[("PI_CODING_AGENT_DIR", "/work/a=b\nc")], "/usr/bin");
        assert_eq!(
            parse(&out).unwrap().vars,
            vec![("PI_CODING_AGENT_DIR".into(), "/work/a=b\nc".into())]
        );
    }

    #[test]
    fn parse_probe_output_leaves_out_unset_and_empty_variables() {
        assert_eq!(parse(&wrapped("/usr/bin")).unwrap().vars, vec![]);
        let out = wrapped_env(&[("PI_CODING_AGENT_DIR", "")], "/usr/bin");
        assert_eq!(parse(&out).unwrap().vars, vec![]);
    }

    #[test]
    fn env_output_without_nul_separators_loses_only_the_variables() {
        // An `env` that ignores `-0` prints newline-separated entries.
        let m = markers();
        let out = format!(
            "{}PI_CODING_AGENT_DIR=/work/pi\nHOME=/u\n{}/usr/bin{}",
            m.env, m.path, m.end
        );
        let env = parse(&out).unwrap();
        assert_eq!(env.path, "/usr/bin");
        assert_eq!(env.vars, vec![]);
    }

    #[test]
    fn adopt_vars_sets_only_variables_that_were_not_inherited() {
        // Names unique to this test, so no other test reads or writes them.
        let unset = "AUTOMATIC_TEST_ADOPT_UNSET_7F3A";
        let inherited = "AUTOMATIC_TEST_ADOPT_INHERITED_7F3A";
        std::env::remove_var(unset);
        std::env::set_var(inherited, "/from/launch");
        adopt_vars(&[
            (unset.to_string(), "/from/shell".to_string()),
            (inherited.to_string(), "/from/shell".to_string()),
        ]);
        assert_eq!(std::env::var(unset).as_deref(), Ok("/from/shell"));
        assert_eq!(std::env::var(inherited).as_deref(), Ok("/from/launch"));
        std::env::remove_var(unset);
        std::env::remove_var(inherited);
    }

    #[test]
    fn inherited_variables_win_over_the_shell() {
        let shell = vec![("PI_CODING_AGENT_DIR".to_string(), "/from/shell".to_string())];
        let inherited = |value: &'static str| move |_: &str| Some(OsString::from(value));
        assert_eq!(vars_to_adopt(&shell, inherited("/from/launch")), vec![]);
        assert_eq!(
            vars_to_adopt(&shell, inherited("")),
            vec![("PI_CODING_AGENT_DIR", "/from/shell")]
        );
        assert_eq!(
            vars_to_adopt(&shell, |_| None),
            vec![("PI_CODING_AGENT_DIR", "/from/shell")]
        );
    }

    #[test]
    fn reprobe_runs_once_and_adopts_the_result() {
        let mut state = ProbeState::default();
        let env = reprobe_with(&mut state, || Ok(env_with_path("/opt/homebrew/bin")));
        assert_eq!(env.map(|e| e.path).as_deref(), Some("/opt/homebrew/bin"));
        assert!(state.adopted);
        assert_eq!(
            reprobe_with(&mut state, || panic!("must not probe again")),
            None
        );
    }

    #[test]
    fn reprobe_is_not_retried_after_a_failure() {
        let mut state = ProbeState::default();
        assert_eq!(reprobe_with(&mut state, || Err("timed out".into())), None);
        assert!(!state.adopted);
        assert_eq!(
            reprobe_with(&mut state, || panic!("must not probe again")),
            None
        );
    }

    #[test]
    fn reprobe_is_skipped_once_the_startup_probe_succeeded() {
        let mut state = ProbeState {
            adopted: true,
            reprobe_attempted: false,
        };
        assert_eq!(reprobe_with(&mut state, || panic!("must not probe")), None);
    }

    #[test]
    fn fallbacks_are_appended_only_when_present_and_missing() {
        let current = OsStr::new("/usr/bin:/opt/homebrew/bin");
        let candidates = vec![
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/home/u/Library/pnpm"),
        ];
        let path = path_with_fallbacks(current, &candidates, |dir| {
            dir != Path::new("/usr/local/bin")
        })
        .unwrap();
        assert_eq!(
            path,
            OsString::from("/usr/bin:/opt/homebrew/bin:/home/u/Library/pnpm")
        );
    }

    #[test]
    fn fallbacks_on_an_empty_path() {
        let candidates = vec![PathBuf::from("/opt/homebrew/bin")];
        let path = path_with_fallbacks(OsStr::new(""), &candidates, |_| true).unwrap();
        assert_eq!(path, OsString::from("/opt/homebrew/bin"));
    }

    #[test]
    fn fallback_dirs_include_pnpm_home() {
        let dirs = fallback_dirs(Path::new("/Users/u"));
        assert!(dirs.contains(&PathBuf::from("/Users/u/Library/pnpm")));
        assert!(dirs.contains(&PathBuf::from("/opt/homebrew/bin")));
    }

    #[test]
    fn probe_reads_path_from_a_real_shell() {
        // Uses /bin/sh with a known PATH rather than the developer's own
        // profile, so the result does not depend on the machine.
        let path = probe_shell("/bin/sh", Duration::from_secs(10))
            .unwrap()
            .path;
        assert!(path.contains("/usr/bin"), "unexpected PATH: {path}");
    }

    /// Runs the probe's command in `shell -c` with the given `PATH` and an
    /// exported test variable, and parses what it prints.
    fn run_probe_script(shell: &str, path: &str) -> Option<ShellEnv> {
        let home = tempfile::tempdir().unwrap();
        let m = markers();
        let out = std::process::Command::new(shell)
            .args(["-c", &probe_script(&m)])
            .env_clear()
            .env("HOME", home.path())
            .env("PATH", path)
            .env("PI_CODING_AGENT_DIR", "~/work/pi")
            .output()
            .unwrap();
        parse_probe_output(&String::from_utf8_lossy(&out.stdout), &m)
    }

    /// The shells the probe may meet that exist on this machine.
    fn installed_shells() -> Vec<&'static str> {
        [
            "/bin/sh",
            "/bin/bash",
            "/bin/zsh",
            "/bin/dash",
            "/usr/bin/fish",
            "/opt/homebrew/bin/fish",
            "/usr/local/bin/fish",
        ]
        .into_iter()
        .filter(|shell| Path::new(shell).exists())
        .collect()
    }

    #[test]
    fn probe_script_reads_exported_variables_in_every_installed_shell() {
        let shells = installed_shells();
        assert!(shells.contains(&"/bin/sh"));
        for shell in shells {
            let env = run_probe_script(shell, "/usr/bin:/bin")
                .unwrap_or_else(|| panic!("{shell} printed no environment"));
            assert_eq!(env.path, "/usr/bin:/bin", "{shell}");
            assert_eq!(
                env.vars,
                vec![("PI_CODING_AGENT_DIR".into(), "~/work/pi".into())],
                "{shell}"
            );
        }
    }

    #[test]
    fn probe_script_keeps_path_without_env_dash_zero() {
        // An `env` that rejects every option, as BusyBox's rejects `-0`.
        let dir = tempfile::tempdir().unwrap();
        let fake_env = dir.path().join("env");
        std::fs::write(&fake_env, "#!/bin/sh\nexit 1\n").unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&fake_env, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = format!("{}:/usr/bin:/bin", dir.path().display());
        for shell in installed_shells() {
            let env =
                run_probe_script(shell, &path).unwrap_or_else(|| panic!("{shell} printed no PATH"));
            assert_eq!(env.path, path, "{shell}");
            assert_eq!(env.vars, vec![], "{shell}");
        }
    }

    #[test]
    fn probe_reads_adopted_variables_through_a_login_shell() {
        let dir = tempfile::tempdir().unwrap();
        let m = markers();
        let script = fake_shell(
            dir.path(),
            &format!(
                "echo 'Welcome'\nprintf '{}PI_CODING_AGENT_DIR=/work/pi\\000TERM=xterm\\000{}/usr/bin{}'",
                m.env, m.path, m.end
            ),
        );
        let env = probe_shell_with(script.to_str().unwrap(), Duration::from_secs(10), &m).unwrap();
        assert_eq!(
            env,
            ShellEnv {
                path: "/usr/bin".into(),
                vars: vec![("PI_CODING_AGENT_DIR".into(), "/work/pi".into())],
            }
        );
    }

    /// Writes an executable script standing in for the user's shell. It
    /// ignores the `-ilc` arguments the probe passes.
    fn fake_shell(dir: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let script = dir.join("fake-shell");
        std::fs::write(&script, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    fn process_is_alive(pid: &str) -> bool {
        std::process::Command::new("/bin/kill")
            .args(["-0", pid])
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    #[test]
    fn probe_kills_a_shell_and_its_children_past_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("child.pid");
        let script = fake_shell(
            dir.path(),
            &format!("sleep 30 &\necho $! > '{}'\nwait", pid_file.display()),
        );

        // The probe's limit starts when it spawns the shell, so under a
        // loaded test run a short limit can kill the shell before it has
        // recorded its child. That run proves nothing about the child, so
        // retry with a longer limit. Every attempt must still time out.
        let mut child_pid = None;
        for limit_ms in [500, 2_000, 5_000] {
            let limit = Duration::from_millis(limit_ms);
            let started = std::time::Instant::now();
            let err = probe_shell(script.to_str().unwrap(), limit).unwrap_err();
            assert!(err.contains("did not answer"), "unexpected error: {err}");
            assert!(started.elapsed() < limit + Duration::from_secs(5));

            match std::fs::read_to_string(&pid_file) {
                Ok(pid) if !pid.trim().is_empty() => {
                    child_pid = Some(pid.trim().to_string());
                    break;
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => panic!("could not read {}: {e}", pid_file.display()),
            }
        }
        let child_pid = child_pid.expect("the fake shell never recorded its child's pid");

        // A SIGKILLed process can linger briefly until it is reaped.
        let gone = (0..40).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            !process_is_alive(&child_pid)
        });
        assert!(gone, "the shell's child {child_pid} survived the timeout");
    }

    #[test]
    fn probe_does_not_wait_for_a_background_job_holding_stdout() {
        let dir = tempfile::tempdir().unwrap();
        let m = markers();
        let script = fake_shell(
            dir.path(),
            &format!("sleep 30 &\nprintf '{}{}/usr/bin{}'", m.env, m.path, m.end),
        );

        let started = std::time::Instant::now();
        let env = probe_shell_with(script.to_str().unwrap(), Duration::from_secs(10), &m).unwrap();
        assert_eq!(env.path, "/usr/bin");
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
