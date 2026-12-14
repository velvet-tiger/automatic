// ── Terminal panel commands ──────────────────────────────────────────────────
//
// Thin wrappers over `crate::terminal`. Output reaches the frontend as
// `terminal-output` events with `{ id, data }`, and a shell's end as one
// `terminal-exit` event with `{ id, exitCode, signal }`.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::terminal::registry::TerminalInfo;
use crate::terminal::{TerminalEvents, TerminalExit, TerminalRegistry};

const OUTPUT_EVENT: &str = "terminal-output";
const EXIT_EVENT: &str = "terminal-exit";

#[derive(Serialize, Clone)]
struct OutputPayload<'a> {
    id: &'a str,
    data: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ExitPayload<'a> {
    id: &'a str,
    #[serde(flatten)]
    exit: TerminalExit,
}

/// Sends a terminal's output and exit to every window as events.
struct EmittedEvents(AppHandle);

impl TerminalEvents for EmittedEvents {
    fn output(&self, id: &str, data: String) {
        if let Err(e) = self.0.emit(OUTPUT_EVENT, OutputPayload { id, data }) {
            eprintln!("[terminal] could not send output of {}: {}", id, e);
        }
    }

    fn exited(&self, id: &str, exit: TerminalExit) {
        if let Err(e) = self.0.emit(EXIT_EVENT, ExitPayload { id, exit }) {
            eprintln!("[terminal] could not send the exit of {}: {}", id, e);
        }
    }
}

/// Start the user's shell in `cwd` (the home folder when null) at `cols`
/// by `rows`, and return the terminal's id. Fails when `cwd` is not an
/// existing folder.
#[tauri::command(async)]
pub fn terminal_open(
    app: AppHandle,
    registry: State<'_, TerminalRegistry>,
    cwd: Option<String>,
    cols: u16,
    rows: u16,
) -> Result<String, String> {
    let cwd = cwd.map(PathBuf::from);
    registry.open(cwd.as_deref(), cols, rows, Arc::new(EmittedEvents(app)))
}

/// Send `data` to the terminal `id` as typed input. Synchronous, so
/// keystrokes reach the shell in the order they were typed. It only queues
/// the data, so it does not hold up the main thread.
#[tauri::command]
pub fn terminal_write(
    registry: State<'_, TerminalRegistry>,
    id: String,
    data: String,
) -> Result<(), String> {
    registry.write(&id, &data)
}

/// Type a command from chat into the terminal `id`: `text` alone, or with
/// `submit` after emptying the input line and followed by Enter. Refused
/// while another program is in the terminal's foreground. Synchronous for
/// the same ordering reason as `terminal_write`.
#[tauri::command]
pub fn terminal_write_from_chat(
    registry: State<'_, TerminalRegistry>,
    id: String,
    text: String,
    submit: bool,
) -> Result<(), String> {
    registry.write_from_chat(&id, &text, submit)
}

/// Tell the terminal `id` its size changed.
#[tauri::command]
pub fn terminal_resize(
    registry: State<'_, TerminalRegistry>,
    id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    registry.resize(&id, cols, rows)
}

/// End the terminal `id`'s shell and forget it.
#[tauri::command]
pub fn terminal_close(registry: State<'_, TerminalRegistry>, id: String) -> Result<(), String> {
    registry.close(&id)
}

/// The open terminals.
#[tauri::command]
pub fn terminal_list(registry: State<'_, TerminalRegistry>) -> Vec<TerminalInfo> {
    registry.list()
}
