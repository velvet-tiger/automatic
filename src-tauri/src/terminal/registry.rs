//! The open terminals, each a shell in a pseudo-terminal (PTY).
//!
//! Each terminal has three threads. The reader sends the shell's output to
//! [`TerminalEvents::output`]. The writer writes queued input in order. The
//! waiter reaps the shell and reports its exit to [`TerminalEvents::exited`].
//! Closing a terminal hangs up the shell, kills it if it is still there
//! after a short wait, and stops all three threads. On unix the reader polls with a timeout and checks a stop flag,
//! so it ends even when a background job still holds the PTY open.
//!
//! The shell is spawned straight into the PTY, not through
//! [`crate::spawn_safe`]. That module gives a child null stdio and no
//! controlling terminal, which is the opposite of what a terminal needs.
//! The PTY is the shell's stdio and its controlling terminal, and
//! portable-pty calls `setsid` first, so the shell cannot reach the tty
//! Automatic itself may have been started from.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use portable_pty::{native_pty_system, Child, ChildKiller, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;

use super::shell::{self, ShellCommand};
use super::utf8::Utf8Stream;

/// How long a closed shell has to end after the hang-up before it is killed.
const HANG_UP_GRACE: Duration = Duration::from_millis(300);

/// How long the waiter waits for the last output before it reports the exit.
/// A background job that keeps the PTY open would otherwise hold it forever.
const OUTPUT_DRAIN: Duration = Duration::from_millis(500);

/// How often the unix reader checks whether its terminal was closed.
#[cfg(unix)]
const READ_POLL: Duration = Duration::from_millis(100);

/// Where a terminal's output and exit go. The app emits them as Tauri
/// events; tests collect them.
pub trait TerminalEvents: Send + Sync + 'static {
    /// Text the shell wrote. Never splits a UTF-8 character.
    fn output(&self, id: &str, data: String);
    /// The shell ended. Sent once, after its last output.
    fn exited(&self, id: &str, exit: TerminalExit);
}

/// How a shell ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalExit {
    /// The exit code. `None` when the status could not be read.
    pub exit_code: Option<u32>,
    /// The signal that ended it, by name, such as "Hangup: 1".
    pub signal: Option<String>,
}

/// An open terminal, for listing.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalInfo {
    pub id: String,
    pub cwd: String,
    /// The shell's process id, when the platform gives one.
    pub pid: Option<u32>,
}

struct OpenTerminal {
    cwd: PathBuf,
    pid: Option<u32>,
    /// Taken on close, which closes the PTY. On Windows that is what ends
    /// the shell's console and the reader's pipe.
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    /// Input for the writer thread, which writes it to the PTY in order.
    /// Taken on close, which ends that thread.
    input: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    stop: Arc<AtomicBool>,
    exited: Arc<AtomicBool>,
    /// Dropped on close, after the last signal, to let the waiter reap the
    /// shell. Until then an exited shell stays a zombie, which keeps its pid
    /// and process group id from being reused, so a signal sent on close
    /// can only reach this terminal's processes.
    reap: Mutex<Option<mpsc::Sender<()>>>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

/// The open terminals, by id. Held as Tauri state.
#[derive(Default)]
pub struct TerminalRegistry {
    terminals: Mutex<HashMap<String, Arc<OpenTerminal>>>,
    /// Reader, writer and waiter threads still running, across every terminal.
    running_threads: Arc<AtomicUsize>,
}

/// A poisoned lock only means another thread panicked while holding it.
/// The data is still usable for closing and killing shells.
fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// The PTY size for `cols` by `rows`. Both must be at least 1.
pub fn pty_size(cols: u16, rows: u16) -> Result<PtySize, String> {
    if cols == 0 || rows == 0 {
        return Err(format!(
            "A terminal needs at least one column and one row, not {}x{}.",
            cols, rows
        ));
    }
    Ok(PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    })
}

impl TerminalRegistry {
    /// Start the user's shell in `cwd`, or the home folder when `None`, at
    /// `cols` by `rows`. Returns the new terminal's id. Output and the exit
    /// go to `events`. Refuses a `cwd` that is not an existing folder.
    pub fn open(
        &self,
        cwd: Option<&Path>,
        cols: u16,
        rows: u16,
        events: Arc<dyn TerminalEvents>,
    ) -> Result<String, String> {
        let size = pty_size(cols, rows)?;
        let folder = shell::starting_folder(cwd, dirs::home_dir())?;
        self.open_with(&shell::user_shell_command(), &folder, size, events)
    }

    /// Run `command` in a new terminal in `cwd`, at `cols` by `rows`, and
    /// return its id. The user's login shell runs it non-interactively
    /// (see [`shell::command_shell`]) and ends when it ends, which sends
    /// the exit event. It is a real PTY, so the user can answer prompts.
    /// Refuses a `cwd` that is not an existing folder, and a command that
    /// is empty or has a newline or other control character: a chat
    /// command is one cleaned line.
    pub fn run_command(
        &self,
        cwd: &Path,
        command: &str,
        cols: u16,
        rows: u16,
        events: Arc<dyn TerminalEvents>,
    ) -> Result<String, String> {
        let size = pty_size(cols, rows)?;
        let folder = shell::starting_folder(Some(cwd), None)?;
        let command = shell::checked_command(command)?;
        self.open_with(&shell::command_shell(command), &folder, size, events)
    }

    /// [`Self::open`] with a chosen shell, for tests.
    pub(crate) fn open_with(
        &self,
        command: &ShellCommand,
        folder: &Path,
        size: PtySize,
        events: Arc<dyn TerminalEvents>,
    ) -> Result<String, String> {
        let pair = native_pty_system()
            .openpty(size)
            .map_err(|e| format!("Could not open a terminal: {}", e))?;
        let mut child = pair
            .slave
            .spawn_command(build_command(
                CommandBuilder::new(&command.program),
                command,
                folder,
            ))
            .map_err(|e| format!("Could not start {} in a terminal: {}", command.program, e))?;
        // The shell has its own copy of the PTY's slave side. Dropping this
        // one lets the reader see the end of output once the shell exits.
        drop(pair.slave);

        let io = PtyReader::new(pair.master.as_ref())
            .and_then(|reader| Ok((reader, PtyWriter::new(pair.master.as_ref())?)));
        let (reader, writer) = match io {
            Ok(io) => io,
            Err(e) => {
                // Best effort: the shell is ours and must not outlive a failed open.
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        };

        let id = format!("term-{}", uuid::Uuid::new_v4());
        let stop = Arc::new(AtomicBool::new(false));
        let exited = Arc::new(AtomicBool::new(false));
        let (drained_tx, drained_rx) = mpsc::channel::<()>();
        let (input_tx, input_rx) = mpsc::channel::<Vec<u8>>();
        let (reap_tx, reap_rx) = mpsc::channel::<()>();
        let reader_thread = self.spawn_thread("reader", {
            let (id, stop, events) = (id.clone(), stop.clone(), events.clone());
            move || {
                read_output(&id, reader, &stop, events.as_ref());
                // The waiter may already have stopped listening.
                let _ = drained_tx.send(());
            }
        });
        let reader_thread = match reader_thread {
            Ok(thread) => thread,
            Err(e) => {
                // Best effort, as above.
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        };
        let terminal = Arc::new(OpenTerminal {
            cwd: folder.to_path_buf(),
            pid: child.process_id(),
            killer: Mutex::new(child.clone_killer()),
            master: Mutex::new(Some(pair.master)),
            input: Mutex::new(Some(input_tx)),
            stop: stop.clone(),
            exited: exited.clone(),
            reap: Mutex::new(Some(reap_tx)),
            threads: Mutex::new(vec![reader_thread]),
        });
        let waiter = self.spawn_thread("waiter", {
            let id = id.clone();
            move || {
                let exit = wait_for_exit(child.as_mut());
                exited.store(true, Ordering::SeqCst);
                // The exit follows the shell's last output, unless a background
                // job holds the PTY open or the terminal was closed.
                let _ = drained_rx.recv_timeout(OUTPUT_DRAIN);
                events.exited(&id, exit);
                // Reap only once the terminal closes (the sender drops).
                let _ = reap_rx.recv();
                reap(child.as_mut());
            }
        });
        let waiter = match waiter {
            Ok(waiter) => waiter,
            Err(e) => {
                end_terminal(terminal, HANG_UP_GRACE);
                return Err(e);
            }
        };
        lock(&terminal.threads).push(waiter);
        let writer = self.spawn_thread("writer", {
            let id = id.clone();
            move || write_input(&id, writer, input_rx, &stop)
        });
        let writer = match writer {
            Ok(writer) => writer,
            Err(e) => {
                end_terminal(terminal, HANG_UP_GRACE);
                return Err(e);
            }
        };
        lock(&terminal.threads).push(writer);
        lock(&self.terminals).insert(id.clone(), terminal);
        Ok(id)
    }

    /// Queue `data` for the shell as typed input. It never blocks: the
    /// terminal's writer thread writes the queue in order, so a shell that
    /// is not reading cannot hold up the caller.
    pub fn write(&self, id: &str, data: &str) -> Result<(), String> {
        let terminal = self.get(id)?;
        queue_input(&terminal, id, data)
    }

    /// Tell the shell its window is now `cols` by `rows`.
    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<(), String> {
        let size = pty_size(cols, rows)?;
        let terminal = self.get(id)?;
        let master = lock(&terminal.master);
        master
            .as_ref()
            .ok_or_else(|| closed(id))?
            .resize(size)
            .map_err(|e| format!("Could not resize terminal {}: {}", id, e))
    }

    /// End the shell and forget the terminal. The shell is hung up, then
    /// killed on a background thread if it has not ended after a short
    /// wait. That thread also joins the reader, writer and waiter.
    pub fn close(&self, id: &str) -> Result<(), String> {
        let terminal = lock(&self.terminals)
            .remove(id)
            .ok_or_else(|| unknown(id))?;
        std::thread::Builder::new()
            .name(format!("terminal-close-{}", id))
            .spawn(move || end_terminal(terminal, HANG_UP_GRACE))
            .map(|_| ())
            .map_err(|e| format!("Could not close terminal {}: {}", id, e))
    }

    /// End every shell, waiting for each at most a short time. Called as
    /// the app exits, so no shell outlives it.
    pub fn close_all(&self) {
        let terminals: Vec<Arc<OpenTerminal>> =
            lock(&self.terminals).drain().map(|(_, t)| t).collect();
        for terminal in &terminals {
            hang_up(terminal);
            lock(&terminal.input).take();
        }
        let deadline = Instant::now() + HANG_UP_GRACE;
        while Instant::now() < deadline
            && terminals.iter().any(|t| !t.exited.load(Ordering::SeqCst))
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        for terminal in terminals {
            force_kill(&terminal);
            lock(&terminal.reap).take();
        }
    }

    /// The open terminals.
    pub fn list(&self) -> Vec<TerminalInfo> {
        lock(&self.terminals)
            .iter()
            .map(|(id, t)| TerminalInfo {
                id: id.clone(),
                cwd: t.cwd.display().to_string(),
                pid: t.pid,
            })
            .collect()
    }

    /// Reader, writer and waiter threads still running. 0 once every closed
    /// terminal has finished ending.
    pub fn running_threads(&self) -> usize {
        self.running_threads.load(Ordering::SeqCst)
    }

    fn get(&self, id: &str) -> Result<Arc<OpenTerminal>, String> {
        lock(&self.terminals)
            .get(id)
            .cloned()
            .ok_or_else(|| unknown(id))
    }

    /// Run `body` on a named thread counted in [`Self::running_threads`].
    fn spawn_thread(
        &self,
        role: &str,
        body: impl FnOnce() + Send + 'static,
    ) -> Result<JoinHandle<()>, String> {
        let counter = self.running_threads.clone();
        counter.fetch_add(1, Ordering::SeqCst);
        let spawned = std::thread::Builder::new()
            .name(format!("terminal-{}", role))
            .spawn({
                let counter = counter.clone();
                move || {
                    body();
                    counter.fetch_sub(1, Ordering::SeqCst);
                }
            });
        spawned.map_err(|e| {
            counter.fetch_sub(1, Ordering::SeqCst);
            format!("Could not start the terminal's {} thread: {}", role, e)
        })
    }
}

/// Hand `data` to the terminal's writer thread.
fn queue_input(terminal: &OpenTerminal, id: &str, data: &str) -> Result<(), String> {
    let input = lock(&terminal.input);
    input
        .as_ref()
        .ok_or_else(|| closed(id))?
        .send(data.as_bytes().to_vec())
        // The writer thread stops when a write fails, as it does once the shell has exited.
        .map_err(|_| {
            format!(
                "Terminal {} no longer takes input. Its shell has ended.",
                id
            )
        })
}

fn unknown(id: &str) -> String {
    format!("No open terminal has the id {}.", id)
}

fn closed(id: &str) -> String {
    format!("Terminal {} is closed.", id)
}

/// The shell as a PTY command: in `folder`, with a 256-colour `TERM` and
/// the `PATH` Automatic adopted from the login shell at startup (see
/// [`crate::path_env`]), so the terminal finds what agents find.
/// `builder` is `CommandBuilder::new(program)`, which copies Automatic's
/// environment. Tests pass one with chosen variables.
pub(crate) fn build_command(
    mut builder: CommandBuilder,
    command: &ShellCommand,
    folder: &Path,
) -> CommandBuilder {
    builder.args(&command.args);
    builder.cwd(folder);
    // The same variables agent sessions drop: markers that tell a CLI it
    // runs inside Claude Code, and provider switches meant for Automatic.
    for name in crate::agent_sessions::launch::REMOVED_ENV {
        builder.env_remove(name);
    }
    builder.env("TERM", "xterm-256color");
    builder.env("COLORTERM", "truecolor");
    if let Some(path) = std::env::var_os("PATH") {
        builder.env("PATH", path);
    }
    builder
}

/// Hang up, wait up to `grace` for the shell to end, kill it if it has
/// not, then close the PTY and join the terminal's threads.
fn end_terminal(terminal: Arc<OpenTerminal>, grace: Duration) {
    hang_up(&terminal);
    let deadline = Instant::now() + grace;
    while Instant::now() < deadline && !terminal.exited.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(20));
    }
    // Always: a job that ignored the hang-up can outlive the shell. The
    // shell is not reaped yet, so its group id still names only our group.
    force_kill(&terminal);
    lock(&terminal.reap).take();
    lock(&terminal.input).take();
    lock(&terminal.master).take();
    let threads: Vec<JoinHandle<()>> = lock(&terminal.threads).drain(..).collect();
    for thread in threads {
        // A panicked reader or waiter has nothing left to clean up.
        let _ = thread.join();
    }
}

/// Stop the reader and send the shell, and the job in the foreground, a
/// hang-up, as closing a terminal window does.
fn hang_up(terminal: &OpenTerminal) {
    terminal.stop.store(true, Ordering::SeqCst);
    #[cfg(unix)]
    for group in process_groups(terminal) {
        crate::path_env::signal_group(group, libc::SIGHUP);
    }
    // A failure means the shell has already ended.
    let _ = lock(&terminal.killer).kill();
}

/// Kill the shell and the job in the foreground.
fn force_kill(terminal: &OpenTerminal) {
    #[cfg(unix)]
    for group in process_groups(terminal) {
        crate::path_env::signal_group(group, libc::SIGKILL);
    }
    // On Windows this terminates the shell. On unix it repeats the hang-up.
    let _ = lock(&terminal.killer).kill();
}

/// The shell's process group and the foreground job's. portable-pty starts
/// the shell with `setsid`, so its pid is its group id. The foreground job
/// is read from the PTY while it is still open.
#[cfg(unix)]
fn process_groups(terminal: &OpenTerminal) -> Vec<u32> {
    let mut groups: Vec<u32> = terminal.pid.into_iter().collect();
    let foreground = lock(&terminal.master)
        .as_ref()
        .and_then(|master| master.process_group_leader())
        .and_then(|group| u32::try_from(group).ok());
    if let Some(group) = foreground {
        if !groups.contains(&group) {
            groups.push(group);
        }
    }
    groups
}

/// Wait for the shell to end and describe how. On unix the shell is left
/// unreaped (see `OpenTerminal::reap`); [`reap`] reaps it later.
#[cfg(unix)]
fn wait_for_exit(child: &mut (dyn Child + Send + Sync)) -> TerminalExit {
    let Some(pid) = child.process_id() else {
        return wait_and_reap(child);
    };
    match wait_without_reaping(pid) {
        Ok(exit) => exit,
        Err(e) => {
            eprintln!("[terminal] could not wait for the shell {}: {}", pid, e);
            TerminalExit {
                exit_code: None,
                signal: None,
            }
        }
    }
}

#[cfg(windows)]
fn wait_for_exit(child: &mut (dyn Child + Send + Sync)) -> TerminalExit {
    wait_and_reap(child)
}

/// The `si_code` values of a child's exit, the same on Linux and macOS.
/// libc does not define them for macOS.
#[cfg(unix)]
const CLD_EXITED: libc::c_int = 1;
#[cfg(unix)]
const CLD_KILLED: libc::c_int = 2;
#[cfg(unix)]
const CLD_DUMPED: libc::c_int = 3;

/// Block until `pid` ends, and read its status without reaping it
/// (`waitid` with `WNOWAIT`), so it stays a zombie.
#[cfg(unix)]
fn wait_without_reaping(pid: u32) -> std::io::Result<TerminalExit> {
    let id = libc::id_t::try_from(pid)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "pid out of range"))?;
    loop {
        // Safety: zeroed is a valid siginfo_t, and waitid only writes into it.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let rc = unsafe { libc::waitid(libc::P_PID, id, &mut info, libc::WEXITED | libc::WNOWAIT) };
        if rc != 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        // Safety: waitid filled in a child's exit, so the status field is set.
        let status = unsafe { info.si_status() };
        return Ok(match info.si_code {
            CLD_EXITED => TerminalExit {
                exit_code: Some(status as u32),
                signal: None,
            },
            CLD_KILLED | CLD_DUMPED => TerminalExit {
                exit_code: None,
                signal: Some(signal_name(status)),
            },
            _ => TerminalExit {
                exit_code: None,
                signal: None,
            },
        });
    }
}

/// The system's name for `signal`, such as "Hangup: 1".
#[cfg(unix)]
fn signal_name(signal: libc::c_int) -> String {
    // Safety: strsignal returns a valid C string, or null.
    let name = unsafe { libc::strsignal(signal) };
    if name.is_null() {
        return format!("signal {}", signal);
    }
    // Safety: non-null and NUL-terminated, read before any other strsignal call here.
    unsafe { std::ffi::CStr::from_ptr(name) }
        .to_string_lossy()
        .into_owned()
}

/// Reap the shell once the terminal closes. On Windows `wait_for_exit`
/// already did, and this returns at once.
fn reap(child: &mut (dyn Child + Send + Sync)) {
    // The status was reported when the shell ended.
    let _ = child.wait();
}

/// Reap the shell and describe how it ended.
fn wait_and_reap(child: &mut (dyn Child + Send + Sync)) -> TerminalExit {
    match child.wait() {
        Ok(status) => TerminalExit {
            exit_code: Some(status.exit_code()),
            signal: status.signal().map(str::to_string),
        },
        Err(e) => {
            eprintln!("[terminal] could not read the shell's exit status: {}", e);
            TerminalExit {
                exit_code: None,
                signal: None,
            }
        }
    }
}

/// Write each queued input to the PTY, in order, until the queue closes,
/// `stop` is set or a write fails.
fn write_input(id: &str, mut writer: PtyWriter, input: mpsc::Receiver<Vec<u8>>, stop: &AtomicBool) {
    for data in input {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        if let Err(e) = writer.write_all(&data, stop) {
            eprintln!("[terminal] could not write to {}: {}", id, e);
            return;
        }
    }
}

/// Send the shell's output to `events` until the PTY ends or `stop` is set.
fn read_output(id: &str, mut reader: PtyReader, stop: &AtomicBool, events: &dyn TerminalEvents) {
    let mut text = Utf8Stream::default();
    let mut buf = [0u8; 8192];
    while !stop.load(Ordering::SeqCst) {
        match reader.read(&mut buf) {
            Ok(Some(0)) => break,
            Ok(Some(n)) => {
                let chunk = text.push(&buf[..n]);
                if !chunk.is_empty() {
                    events.output(id, chunk);
                }
            }
            Ok(None) => continue,
            // EIO is how a PTY reports that the shell side closed.
            Err(_) => break,
        }
    }
    let tail = text.finish();
    if !tail.is_empty() && !stop.load(Ordering::SeqCst) {
        events.output(id, tail);
    }
}

/// The PTY's output side. On unix it polls with a timeout, so the reader
/// can notice a close. On Windows a read blocks until output arrives or
/// the pseudo console closes, which closing the terminal does.
#[cfg(unix)]
struct PtyReader {
    file: std::fs::File,
}

/// A new descriptor for the PTY's master side, closed when the file drops.
#[cfg(unix)]
fn dup_master(master: &dyn MasterPty) -> Result<std::fs::File, String> {
    use std::os::fd::FromRawFd;
    let fd = master
        .as_raw_fd()
        .ok_or_else(|| "The terminal has no file descriptor.".to_string())?;
    // Safety: dup only copies a descriptor this process owns.
    let copy = unsafe { libc::dup(fd) };
    if copy < 0 {
        return Err(format!(
            "Could not use the terminal: {}",
            std::io::Error::last_os_error()
        ));
    }
    // Safety: `copy` is a new descriptor that nothing else owns.
    Ok(unsafe { std::fs::File::from_raw_fd(copy) })
}

/// Wait up to [`READ_POLL`] for `events` on `file`. True when it is ready.
#[cfg(unix)]
fn poll_ready(file: &std::fs::File, events: libc::c_short) -> std::io::Result<bool> {
    use std::os::fd::AsRawFd;
    let mut poll = libc::pollfd {
        fd: file.as_raw_fd(),
        events,
        revents: 0,
    };
    let timeout = READ_POLL.as_millis() as libc::c_int;
    // Safety: `poll` points at one valid pollfd for the length of the call.
    let ready = unsafe { libc::poll(&mut poll, 1, timeout) };
    if ready < 0 {
        let error = std::io::Error::last_os_error();
        return match error.kind() {
            std::io::ErrorKind::Interrupted => Ok(false),
            _ => Err(error),
        };
    }
    Ok(ready > 0)
}

#[cfg(unix)]
impl PtyReader {
    fn new(master: &dyn MasterPty) -> Result<Self, String> {
        Ok(Self {
            file: dup_master(master)?,
        })
    }

    /// `Some(n)` bytes read (0 at the end), or `None` when nothing arrived in time.
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<Option<usize>> {
        use std::io::Read;
        if !poll_ready(&self.file, libc::POLLIN)? {
            return Ok(None);
        }
        match self.file.read(buf) {
            Ok(n) => Ok(Some(n)),
            // The descriptor is non-blocking (see `PtyWriter`), so a read can find nothing.
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock
                ) =>
            {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
}

/// The PTY's input side.
///
/// On unix it is a plain descriptor, not portable-pty's writer. That writer
/// types a newline and end-of-file into the PTY when it drops, which could
/// run a half-typed line while a terminal closes. Writes are non-blocking
/// and wait for room with a timeout, so a shell that stops reading cannot
/// hold the writer thread after the terminal closes. The non-blocking flag
/// is shared with the reader's descriptor, which handles it.
#[cfg(unix)]
struct PtyWriter {
    file: std::fs::File,
}

#[cfg(unix)]
impl PtyWriter {
    fn new(master: &dyn MasterPty) -> Result<Self, String> {
        use std::os::fd::AsRawFd;
        let file = dup_master(master)?;
        let fd = file.as_raw_fd();
        // Safety: fcntl only reads and sets this descriptor's status flags.
        let set = unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFL);
            flags >= 0 && libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) == 0
        };
        if !set {
            return Err(format!(
                "Could not set up the terminal's input: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(Self { file })
    }

    /// Write all of `data`, waiting for room as needed, unless `stop` is set first.
    fn write_all(&mut self, mut data: &[u8], stop: &AtomicBool) -> std::io::Result<()> {
        while !data.is_empty() {
            if stop.load(Ordering::SeqCst) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "the terminal closed",
                ));
            }
            match self.file.write(data) {
                Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
                Ok(n) => data = &data[n..],
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    poll_ready(&self.file, libc::POLLOUT)?;
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

/// The PTY's input side on Windows: portable-pty's writer, which adds
/// nothing when it drops. Closing the pseudo console ends a blocked write.
#[cfg(windows)]
struct PtyWriter {
    inner: Box<dyn Write + Send>,
}

#[cfg(windows)]
impl PtyWriter {
    fn new(master: &dyn MasterPty) -> Result<Self, String> {
        let inner = master
            .take_writer()
            .map_err(|e| format!("Could not write to the terminal: {}", e))?;
        Ok(Self { inner })
    }

    fn write_all(&mut self, data: &[u8], _stop: &AtomicBool) -> std::io::Result<()> {
        self.inner.write_all(data).and_then(|_| self.inner.flush())
    }
}

#[cfg(windows)]
struct PtyReader {
    inner: Box<dyn std::io::Read + Send>,
}

#[cfg(windows)]
impl PtyReader {
    fn new(master: &dyn MasterPty) -> Result<Self, String> {
        let inner = master
            .try_clone_reader()
            .map_err(|e| format!("Could not read the terminal: {}", e))?;
        Ok(Self { inner })
    }

    /// `Some(n)` bytes read, 0 at the end. Never `None`: the read blocks.
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<Option<usize>> {
        use std::io::Read;
        self.inner.read(buf).map(Some)
    }
}
