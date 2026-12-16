// ── Dictation commands ──────────────────────────────────────────────────────

use std::sync::Arc;

use tauri::{AppHandle, Emitter};

use crate::speech::{self, DictationEvent, DICTATION_EVENT};

/// Whether this build can dictate. False on platforms other than macOS.
#[tauri::command]
pub async fn speech_available() -> bool {
    speech::available()
}

/// Starts dictation `id`, stopping any dictation already running. Returns
/// once the microphone is on, after any permission prompt. Updates arrive
/// as `speech-dictation` events tagged with `id`.
#[tauri::command]
pub async fn speech_start(app: AppHandle, id: u64) -> Result<(), String> {
    let emit: speech::Emit = Arc::new(move |event: DictationEvent| {
        if let Err(e) = app.emit(DICTATION_EVENT, &event) {
            eprintln!("[automatic] could not send a dictation update: {e}");
        }
    });
    tauri::async_runtime::spawn_blocking(move || speech::start(id, emit))
        .await
        .map_err(|e| {
            eprintln!("[automatic] the dictation start task failed: {e}");
            "Dictation could not start.".to_string()
        })?
}

/// Stops dictation `id`, or any dictation when `id` is absent. Does nothing
/// when that dictation has already stopped.
#[tauri::command]
pub async fn speech_stop(id: Option<u64>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || speech::stop(id))
        .await
        .map_err(|e| {
            eprintln!("[automatic] the dictation stop task failed: {e}");
            "Dictation could not stop.".to_string()
        })
}
