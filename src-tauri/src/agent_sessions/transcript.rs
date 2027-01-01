//! Saved conversations.
//!
//! Every session event is appended to `<id>.jsonl` with a sequence number,
//! and a small `<id>.json` record holds what the session list and resume
//! need. Both live in `<automatic dir>/agent-sessions/transcripts/`.
//!
//! The sequence number lets a page that reattaches to a running session
//! read the saved events, then apply only the live events after them.
//!
//! [`TranscriptStore`] does the file I/O. [`Recorder`] numbers and saves
//! one session's events as they happen.

use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::choice::ModelChoice;
use super::events::{PromptOrigin, SessionEvent};
use super::hold::{HeldWith, HoldReason};
use super::mode::PermissionMode;
use super::next_step::NextStepState;
use super::pause::paused_after;
use super::AgentKind;

/// The longest title kept from a session's first message, in characters.
pub(crate) const TITLE_CHARS: usize = 80;

/// Serialises the changes made to saved records from outside a running
/// session, so two changes at once cannot overwrite each other. One lock
/// for every record: each change is short, and running sessions do not
/// take it.
static RECORD_CHANGES: Mutex<()> = Mutex::new(());

/// One repository of a session that works on several: a project folder that
/// holds repositories but is not one itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRepository {
    /// Its folder name in the project folder.
    pub name: String,
    /// The folder the session works on it in: a worktree Automatic made, or
    /// the main checkout for a session in the project folder.
    pub folder: String,
    /// The branch of that worktree. `None` for the main checkout. This and
    /// the fields below are as the `worktree_*` and `*_at_start` fields of
    /// [`SessionRecord`], for this repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_at_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dirty_at_start: Option<crate::agent_sessions::before_session::FileFingerprints>,
}

/// What the session list shows and what resume needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRecord {
    pub id: String,
    pub agent: AgentKind,
    /// The plan of `agent` the session runs on, by id. `None` is the
    /// Default plan, as in records saved before plans existed. Resume uses
    /// the same plan, because the CLI keeps the session in the plan's folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// The project's local key or name, as the GUI passed it.
    pub project: String,
    /// The folder the CLI ran in.
    pub folder: String,
    /// The start of the first message, once there is one.
    pub title: Option<String>,
    /// `title` was made from the first message, and the user has not renamed
    /// the session since. Only such a title gives way to a model's name.
    /// Records saved before it existed load as false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub title_from_message: bool,
    /// The CLI's own session (Claude) or thread (Codex) id, used to resume.
    pub agent_session_id: Option<String>,
    /// RFC 3339.
    pub started_at: String,
    /// RFC 3339. Set when the user sends a message.
    pub updated_at: String,
    /// The model the session last ran with, for resume. `None`: the CLI's
    /// default. Records saved before the choice existed have neither field.
    #[serde(default)]
    pub model: Option<String>,
    /// The effort the session last ran with. `None`: the CLI's default.
    #[serde(default)]
    pub effort: Option<String>,
    /// The permission mode the session last ran in, for resume. Records
    /// saved before modes existed load as Ask, which is how they ran.
    #[serde(default)]
    pub permission_mode: PermissionMode,
    /// The session was running when the app last saved it, and has not
    /// ended since. The app keeps this set when it quits or crashes, and
    /// resumes such sessions when it starts. Cleared by `exited`.
    #[serde(default)]
    pub live: bool,
    /// The session moved to another agent, which has not yet been sent
    /// the conversation so far. The next message carries it.
    #[serde(default)]
    pub handover_pending: bool,
    /// The folder the session ran in before the user moved it to another
    /// project, while the handover is still pending. The handover then tells
    /// the agent the earlier work happened in that folder. Cleared with
    /// `handover_pending`. `None` in records saved before moves existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved_from: Option<String>,
    /// The user archived the session. It leaves the session list but keeps
    /// its transcript, until the user unarchives it or deletes it. Records
    /// saved before archiving existed load as not archived.
    #[serde(default)]
    pub archived: bool,
    /// The user put the session On hold. It has no turn running and sits in
    /// its own group until the user sends it a message or resumes it.
    /// Records saved before holds existed load as not held.
    #[serde(default)]
    pub on_hold: bool,
    /// The user paused the session: its agent was asked to finish its step
    /// and wait. Its CLI can keep running. Set by the pause message and
    /// cleared by the next other message or a hold, so it outlives an exit,
    /// an app restart and a resume. Records saved before pauses existed
    /// load as not paused.
    #[serde(default)]
    pub paused: bool,
    /// The branch Automatic created a worktree on for this session, when
    /// `folder` is that worktree. `None` for a session in the project
    /// folder. The agent can switch branches later, so this is the branch
    /// the session started on.
    #[serde(default)]
    pub worktree_branch: Option<String>,
    /// The branch `worktree_branch` was started from, read from the
    /// repository config when the session started, before its agent ran.
    /// The session's work merges into it when the project has no "Merge
    /// into" setting. Kept here because the agent can rewrite the
    /// repository config. `None` in records saved before it existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_start_branch: Option<String>,
    /// The branch the worktree was on when archiving removed it, when that
    /// was not `worktree_branch`. Resume makes the worktree again on it, then
    /// clears this. `None` in records saved before it existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_other_branch: Option<String>,
    /// The linked worktrees of the session folder when the session started,
    /// so the Next Step bar can find one the agent made. `None` in records
    /// saved before the snapshot existed, and those never guess.
    #[serde(default)]
    pub worktrees_at_start: Option<Vec<String>>,
    /// The orchestrator that started this session, when one did. The list
    /// shows it as "via <name>".
    #[serde(default)]
    pub orchestrator_id: Option<String>,
    /// Set when this session was started for a session request: the session
    /// that asked. Its own id is the request's id. Only a session with this
    /// mark is the request's to end or delete. `None` for any other, and in
    /// records saved before it existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_by: Option<String>,
    /// The opaque reference the orchestrator gave the work, such as a task
    /// id. An orchestrator uses it so it does not start the same work twice.
    #[serde(default)]
    pub external_ref: Option<String>,
    /// The tracker task the user linked the session to. It holds no text of
    /// the task. `None` in records saved before it existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_link: Option<crate::core::tasks::TaskLink>,
    /// RFC 3339. When `task_link` was made, so a pull request that was open
    /// before then does not change the task's status. `None` without a link,
    /// and for a link made before this field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_linked_at: Option<String>,
    /// The work type the user chose or last switched to, with its text as it was then, so a
    /// resume or a change of agent keeps it after the type is edited or
    /// deleted. `None` for General, and in records saved before it existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_type: Option<super::work_types::ChosenWorkType>,
    /// Set when this session is a run of an orchestrator: the orchestrator's
    /// id. A run is hidden from the session list, never resumes, and is the
    /// only kind of session that gets the orchestrator tools.
    #[serde(default)]
    pub orchestrator_run: Option<String>,
    /// Set when this session is a review worker: the session whose work it
    /// reviews. Its verdict line is recorded on that work.
    #[serde(default)]
    pub reviews: Option<String>,
    /// Who put the session on hold, when an orchestrator did: its id. `None`
    /// for the user's own hold. An orchestrator releases only its own holds.
    #[serde(default)]
    pub held_by: Option<String>,
    /// Why the session is on hold. `None` when it is not held, and in
    /// records saved before reasons existed.
    #[serde(default)]
    pub hold_reason: Option<HoldReason>,
    /// What an orchestrator's hold or a pause cut off, which the agent has
    /// not been told yet. It outlives the release, so the message that
    /// tells the agent can still go when the session next starts. Cleared
    /// once the agent takes a message. `None` for the user's own holds,
    /// and in records saved before it existed.
    #[serde(default)]
    pub held_with: Option<HeldWith>,
    /// The commit HEAD pointed at in the session folder when the session
    /// started, so the Changes view can show what changed since. `None` in
    /// records saved before it existed, and in a repository with no
    /// commits.
    #[serde(default)]
    pub head_at_start: Option<String>,
    /// The uncommitted files in the session folder when the session
    /// started, each with a fingerprint of its content, so the Next Step bar
    /// and the Changes view can tell the user's earlier edits from the
    /// session's work. `None` in records saved before it existed, and when
    /// there were more than [`MAX_DIRTY_FILES`]: every uncommitted file then
    /// counts as the session's.
    ///
    /// [`MAX_DIRTY_FILES`]: crate::agent_sessions::before_session::MAX_DIRTY_FILES
    #[serde(default)]
    pub dirty_at_start: Option<crate::agent_sessions::before_session::FileFingerprints>,
    /// The work state the last Next Step check found. `None` until a check
    /// has run, and in records saved before the field existed.
    #[serde(default)]
    pub work_state: Option<NextStepState>,
    /// The user's pick: `Some(true)` complete, `Some(false)` not complete.
    /// `None` follows the work state. Records saved before it existed load
    /// as `None`.
    #[serde(default)]
    pub complete_override: Option<bool>,
    /// What the session waits for between turns, when it is more than the
    /// user's next message. `None` in records saved before it existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<super::waiting::SessionWait>,
    /// The repositories the session works on, for a project folder that
    /// holds several and is not one. Empty for any other session, and in
    /// records saved before it existed; `worktree_branch` and the fields
    /// beside it then describe the session's one checkout. When it is not
    /// empty those fields are `None`, and either every repository has a
    /// worktree in `folder` or none has. Read git state through
    /// [`SessionRecord::for_repository`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repositories: Vec<SessionRepository>,
}

/// One saved event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedEvent {
    pub seq: u64,
    pub event: SessionEvent,
}

/// Only the sequence number of a saved line, so a line whose event cannot
/// be read still counts toward the last number used.
#[derive(Deserialize)]
struct SavedSeq {
    seq: u64,
}

/// Whether `id` is a session id: a UUID written as Automatic writes it, in
/// lower case with hyphens. macOS ignores letter case in file names, so
/// another spelling would name the files of an existing session.
pub fn is_session_id(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|parsed| parsed.hyphenated().to_string() == id)
}

/// What a listing does with an error from reading one record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadFault {
    /// The error belongs to one record, such as damaged bytes, a bad disk
    /// block or a symlink loop. The listing logs it and goes on.
    SkipFile,
    /// The process or the system has run out of a resource. Other records
    /// may be fine, but the listing cannot find them all, so it fails.
    FailListing,
}

/// The `ERROR_TOO_MANY_OPEN_FILES` code from the Windows error table.
#[cfg(windows)]
const ERROR_TOO_MANY_OPEN_FILES: i32 = 4;

/// Classifies an error from reading one record. Only running out of a
/// resource fails the listing. Every other error belongs to the record that
/// raised it, so it is skipped as a damaged record is.
fn classify_read_fault(error: &std::io::Error) -> ReadFault {
    if is_resource_exhaustion(error) {
        ReadFault::FailListing
    } else {
        ReadFault::SkipFile
    }
}

/// Whether `error` says the process or the system has run out of file
/// descriptors or memory. A read that fails this way says nothing about the
/// record it was reading.
fn is_resource_exhaustion(error: &std::io::Error) -> bool {
    if error.kind() == std::io::ErrorKind::OutOfMemory {
        return true;
    }
    match error.raw_os_error() {
        #[cfg(unix)]
        Some(code) => code == libc::EMFILE || code == libc::ENFILE,
        #[cfg(windows)]
        Some(code) => code == ERROR_TOO_MANY_OPEN_FILES,
        _ => false,
    }
}

/// The error a listing returns when it fails. It names no session and no
/// path. See `TranscriptStore::list_records`.
fn listing_failed(error: &std::io::Error) -> String {
    format!("Could not read the saved sessions: {}", error)
}

/// Reads and writes saved conversations in one folder.
#[derive(Debug, Clone)]
pub struct TranscriptStore {
    dir: PathBuf,
}

impl TranscriptStore {
    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// `<automatic dir>/agent-sessions/transcripts`.
    pub fn default_location() -> Result<Self, String> {
        let dir = crate::core::get_automatic_dir()?;
        Ok(Self::at(dir.join("agent-sessions").join("transcripts")))
    }

    /// The file of session `id`. Checking the id keeps one from the GUI from
    /// naming a file outside the folder, or another session's file.
    fn file(&self, id: &str, extension: &str) -> Result<PathBuf, String> {
        if !is_session_id(id) {
            return Err(format!("'{}' is not a session id", id));
        }
        Ok(self.dir.join(format!("{}.{}", id, extension)))
    }

    /// Write a session's record. Writes a temporary file and renames it.
    pub fn save_record(&self, record: &SessionRecord) -> Result<(), String> {
        let path = self.file(&record.id, "json")?;
        fs::create_dir_all(&self.dir).map_err(|e| format!("Could not create {}: {}", self.dir.display(), e))?;
        let text = serde_json::to_string_pretty(record).map_err(|e| format!("Could not encode the record: {}", e))?;
        crate::core::replace_via_temp(&path, &text)
    }

    pub fn load_record(&self, id: &str) -> Result<SessionRecord, String> {
        let path = self.file(id, "json")?;
        let text = fs::read_to_string(&path).map_err(|e| format!("Could not read the session {}: {}", id, e))?;
        serde_json::from_str(&text).map_err(|e| format!("The session record {} is damaged: {}", id, e))
    }

    /// The record of session `id`, or `None` when it has none, such as one
    /// that was deleted.
    pub fn find_record(&self, id: &str) -> Result<Option<SessionRecord>, String> {
        let path = self.file(id, "json")?;
        match path.try_exists() {
            Ok(true) => self.load_record(id).map(Some),
            Ok(false) => Ok(None),
            Err(e) => Err(format!("Could not look for the session {}: {}", id, e)),
        }
    }

    /// Save `record` as a launch does. The saved record's `title`,
    /// `title_from_message`, `task_link` and `task_linked_at` win over `record`'s, since a
    /// model's name, a rename or a link made while the session was stopped is
    /// saved there, and the copy the launch holds may be older. A session with no readable saved record
    /// is saved as it is. The read and the save happen under the record lock.
    /// Returns the record as saved.
    pub fn save_launched(&self, record: &SessionRecord) -> Result<SessionRecord, String> {
        let _guard = RECORD_CHANGES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let saved = match self.find_record(&record.id) {
            Ok(saved) => saved,
            Err(e) => {
                eprintln!("[automatic] could not read the saved record of agent session {}: {}", record.id, e);
                None
            }
        };
        let next = match saved {
            Some(saved) => SessionRecord {
                title: saved.title,
                title_from_message: saved.title_from_message,
                task_link: saved.task_link,
                task_linked_at: saved.task_linked_at,
                ..record.clone()
            },
            None => record.clone(),
        };
        self.save_record(&next)?;
        Ok(next)
    }

    /// Change a saved record: load it, apply `change`, and save the result
    /// when `change` returns one. The load and the save happen under a lock,
    /// so two changes to one record cannot overwrite each other. `change`
    /// must not call back into the store. Returns the record as saved, or
    /// `None` when `change` left it alone.
    pub fn update_record(
        &self,
        id: &str,
        change: impl FnOnce(SessionRecord) -> Option<SessionRecord>,
    ) -> Result<Option<SessionRecord>, String> {
        let _guard = RECORD_CHANGES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let record = self.load_record(id)?;
        match change(record) {
            Some(next) => {
                self.save_record(&next)?;
                Ok(Some(next))
            }
            None => Ok(None),
        }
    }

    /// Every saved session, most recently used first.
    ///
    /// A record that cannot be read is logged and left out, so one bad file
    /// does not hide the others. The listing fails when the folder cannot be
    /// read, or when a resource such as file descriptors or memory runs out.
    /// The error it returns names neither a session nor a path. Its callers include the
    /// orchestrator tools, which must learn nothing about sessions they
    /// cannot see. The detail goes to the log, with the ids.
    pub fn list_records(&self) -> Result<Vec<SessionRecord>, String> {
        self.list_records_reading(|path: &Path| fs::read_to_string(path))
    }

    /// `list_records`, reading each record through `read_file`. The seam
    /// lets a test make one record fail in a chosen way.
    fn list_records_reading(&self, read_file: impl Fn(&Path) -> std::io::Result<String>) -> Result<Vec<SessionRecord>, String> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => {
                eprintln!("[automatic] could not read {}: {}", self.dir.display(), e);
                return Err(listing_failed(&e));
            }
        };
        let mut records = Vec::new();
        for entry in entries {
            // The folder failed, not one record, and the iterator ends after
            // an error. Going on would return a list cut short.
            let entry = entry.map_err(|e| {
                eprintln!("[automatic] could not read an entry in {}: {}", self.dir.display(), e);
                listing_failed(&e)
            })?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|s| s.to_str()) else { continue };
            if let Some(record) = self.read_listed_record(id, &read_file)? {
                records.push(record);
            }
        }
        records.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(records)
    }

    /// The record of session `id` for a listing. `Ok(None)` means the record
    /// is skipped, after its reason is logged. An error means the listing
    /// must fail.
    fn read_listed_record(
        &self,
        id: &str,
        read_file: &impl Fn(&Path) -> std::io::Result<String>,
    ) -> Result<Option<SessionRecord>, String> {
        let path = match self.file(id, "json") {
            Ok(path) => path,
            Err(e) => {
                eprintln!("[automatic] skipping a saved agent session: {}", e);
                return Ok(None);
            }
        };
        let text = match read_file(&path) {
            Ok(text) => text,
            Err(e) => match classify_read_fault(&e) {
                ReadFault::SkipFile => {
                    eprintln!("[automatic] skipping a saved agent session: Could not read the session {}: {}", id, e);
                    return Ok(None);
                }
                ReadFault::FailListing => {
                    eprintln!("[automatic] could not read the saved session {}: {}", id, e);
                    return Err(listing_failed(&e));
                }
            },
        };
        match serde_json::from_str(&text) {
            Ok(record) => Ok(Some(record)),
            Err(e) => {
                eprintln!("[automatic] skipping a saved agent session: The session record {} is damaged: {}", id, e);
                Ok(None)
            }
        }
    }

    /// Append one event to a session's transcript.
    pub fn append_event(&self, id: &str, saved: &SavedEvent) -> Result<(), String> {
        let path = self.file(id, "jsonl")?;
        fs::create_dir_all(&self.dir).map_err(|e| format!("Could not create {}: {}", self.dir.display(), e))?;
        let mut line = serde_json::to_string(saved).map_err(|e| format!("Could not encode an event: {}", e))?;
        line.push('\n');
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .and_then(|mut file| file.write_all(line.as_bytes()))
            .map_err(|e| format!("Could not save to {}: {}", path.display(), e))
    }

    /// A session's saved events, in order. A line that cannot be read is
    /// logged and skipped.
    pub fn read_events(&self, id: &str) -> Result<Vec<SavedEvent>, String> {
        self.scan(id).map(readable)
    }

    /// The highest sequence number saved for a session, or 0. A line whose
    /// event cannot be read still counts, so the next event never reuses
    /// its number.
    pub fn last_seq(&self, id: &str) -> Result<u64, String> {
        Ok(self.scan(id)?.last().map(|(seq, _)| *seq).unwrap_or(0))
    }

    /// Each saved line's sequence number and event, in file order. The
    /// event is `None` when the line's event cannot be read. A line with no
    /// readable number, such as one cut short by a crash, is logged and
    /// skipped. A number that does not rise is raised to one more than the
    /// line before, and so is one above [`MAX_SAVED_SEQ`]. An older build can
    /// repeat a number, and the frontend ignores any event that is not past
    /// the last one it applied.
    fn scan(&self, id: &str) -> Result<Vec<ScannedLine>, String> {
        Ok(self.scan_from(id, ScanEnd::default(), LastLine::Included)?.0)
    }

    /// [`TranscriptStore::scan`] of the lines after `from`, and where this
    /// scan ended, so the next can go on from there.
    fn scan_from(&self, id: &str, from: ScanEnd, last_line: LastLine) -> Result<(Vec<ScannedLine>, ScanEnd), String> {
        let path = self.file(id, "jsonl")?;
        let unreadable = |e: std::io::Error| format!("Could not read {}: {}", path.display(), e);
        let mut file = match fs::File::open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Vec::new(), from)),
            Err(e) => return Err(unreadable(e)),
        };
        file.seek(SeekFrom::Start(from.offset)).map_err(unreadable)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(unreadable)?;
        if last_line == LastLine::OnlyIfComplete {
            bytes.truncate(bytes.iter().rposition(|b| *b == b'\n').map_or(0, |at| at + 1));
        }
        let text = std::str::from_utf8(&bytes).map_err(|e| format!("Could not read {}: {}", path.display(), e))?;
        let mut last_seq = from.last_seq;
        let mut scanned = Vec::new();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let Ok(SavedSeq { seq }) = serde_json::from_str::<SavedSeq>(line) else {
                eprintln!("[automatic] skipping a saved agent session line in {}: no sequence number", id);
                continue;
            };
            last_seq = if seq <= last_seq || seq > MAX_SAVED_SEQ { last_seq + 1 } else { seq };
            let event = match serde_json::from_str::<SavedEvent>(line) {
                Ok(saved) => Some(saved.event),
                Err(e) => {
                    eprintln!("[automatic] skipping a saved agent session event in {}: {}", id, e);
                    None
                }
            };
            scanned.push((last_seq, event));
        }
        Ok((scanned, ScanEnd { offset: from.offset + bytes.len() as u64, last_seq }))
    }

    /// Delete a session's transcript, then its record. The record goes last,
    /// so a failed step leaves the session listed and it can be deleted again.
    /// A file that is already gone is not an error.
    pub fn delete(&self, id: &str) -> Result<(), String> {
        remove_file_if_present(&self.file(id, "jsonl")?)?;
        remove_file_if_present(&self.file(id, "json")?)
    }

    /// Delete session `id` when its record, as saved now, passes `due`.
    /// `remove_first` removes what belongs to the session elsewhere; when it
    /// fails, the session is left as it was. The check and the delete happen
    /// under the record lock, so no `update_record`, `save_launched` or
    /// `load_for_start` comes between them. A running session writes its own
    /// record without that lock, so `due` must refuse one. Neither closure may call back into a method that changes a
    /// record. Returns whether the session was deleted.
    pub fn delete_if(
        &self,
        id: &str,
        due: impl FnOnce(&SessionRecord) -> bool,
        remove_first: impl FnOnce() -> Result<(), String>,
    ) -> Result<bool, String> {
        let _guard = RECORD_CHANGES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if !self.find_record(id)?.is_some_and(|record| due(&record)) {
            return Ok(false);
        }
        remove_first()?;
        self.delete(id)?;
        Ok(true)
    }

    /// The record of session `id`, read under the record lock, for a start.
    /// The caller marks the session as starting first (see
    /// `SessionRegistry::mark_starting`). A [`Self::delete_if`] then either
    /// sees the mark, or has finished before this reads.
    pub fn load_for_start(&self, id: &str) -> Result<SessionRecord, String> {
        let _guard = RECORD_CHANGES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        self.load_record(id)
    }

    /// When session `id`'s transcript or record was last written, whichever
    /// is later, or `None` when it has neither.
    pub fn last_written(&self, id: &str) -> Result<Option<chrono::DateTime<chrono::Utc>>, String> {
        let mut latest = None;
        for extension in ["jsonl", "json"] {
            match fs::metadata(self.file(id, extension)?).and_then(|found| found.modified()) {
                Ok(written) => latest = latest.max(Some(written.into())),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("Could not read when the session {} was last written: {}", id, e)),
            }
        }
        Ok(latest)
    }

    /// The size of session `id`'s transcript and record, in bytes, to show
    /// the user. A file that cannot be read counts as 0.
    pub fn size(&self, id: &str) -> u64 {
        ["jsonl", "json"]
            .into_iter()
            .filter_map(|extension| self.file(id, extension).ok())
            .filter_map(|path| fs::metadata(path).ok())
            .map(|found| found.len())
            .sum()
    }

    /// The path of session `id`'s transcript, for tests that set its age.
    #[cfg(test)]
    pub(crate) fn transcript_path(&self, id: &str) -> Result<PathBuf, String> {
        self.file(id, "jsonl")
    }

    /// The path of session `id`'s record, for tests that set its age.
    #[cfg(test)]
    pub(crate) fn record_path(&self, id: &str) -> Result<PathBuf, String> {
        self.file(id, "json")
    }
}

/// Delete one file. A file that is already gone is not an error.
fn remove_file_if_present(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Could not delete {}: {}", path.display(), e)),
    }
}

impl SessionRecord {
    /// A new session's record, before anything has happened in it.
    pub fn new(
        id: &str,
        agent: AgentKind,
        project: &str,
        folder: &str,
        choice: &ModelChoice,
        permission_mode: PermissionMode,
        now: &str,
    ) -> Self {
        Self {
            id: id.to_string(),
            agent,
            plan: None,
            project: project.to_string(),
            folder: folder.to_string(),
            title: None,
            title_from_message: false,
            agent_session_id: None,
            started_at: now.to_string(),
            updated_at: now.to_string(),
            model: choice.model.clone(),
            effort: choice.effort.clone(),
            permission_mode,
            live: false,
            handover_pending: false,
            moved_from: None,
            archived: false,
            on_hold: false,
            paused: false,
            worktree_branch: None,
            worktree_start_branch: None,
            worktree_other_branch: None,
            worktrees_at_start: None,
            orchestrator_id: None,
            requested_by: None,
            external_ref: None,
            task_link: None,
            task_linked_at: None,
            work_type: None,
            orchestrator_run: None,
            reviews: None,
            held_by: None,
            hold_reason: None,
            held_with: None,
            head_at_start: None,
            dirty_at_start: None,
            work_state: None,
            complete_override: None,
            wait: None,
            repositories: Vec::new(),
        }
    }

    /// This session as if it worked on `repository` alone, in the one
    /// checkout it has there. Everything that reads or changes the git state
    /// of a session with one checkout then works for each repository. It has
    /// the session's id, so it must never be saved.
    pub fn for_repository(&self, repository: &SessionRepository) -> SessionRecord {
        SessionRecord {
            folder: repository.folder.clone(),
            worktree_branch: repository.branch.clone(),
            worktree_start_branch: repository.start_branch.clone(),
            worktree_other_branch: repository.other_branch.clone(),
            worktrees_at_start: None,
            head_at_start: repository.head_at_start.clone(),
            dirty_at_start: repository.dirty_at_start.clone(),
            repositories: Vec::new(),
            ..self.clone()
        }
    }

    /// The session's repository named `name`. Refused for a name the session
    /// does not work on, so it cannot name a path.
    pub fn repository(&self, name: &str) -> Result<&SessionRepository, String> {
        self.repositories
            .iter()
            .find(|repository| repository.name == name)
            .ok_or_else(|| format!("This session does not work in a repository named {}.", crate::sync::shown_path(name)))
    }

    /// The checkout of this session a command acts on: the one of repository
    /// `name`, or the session's only one without a name. Refused when a
    /// session with several repositories is given no name, or the reverse.
    pub fn checkout_view(&self, name: Option<&str>) -> Result<SessionRecord, String> {
        match name {
            Some(name) => Ok(self.for_repository(self.repository(name)?)),
            None if self.repositories.is_empty() => Ok(self.clone()),
            None => Err("This session works on several repositories. Choose one of them.".to_string()),
        }
    }

    /// Whether the session runs in a folder that holds a worktree of each of
    /// its repositories ([`crate::sync::create_session_set`]).
    pub fn runs_in_set(&self) -> bool {
        self.repositories.iter().any(|repository| repository.branch.is_some())
    }

    /// The record with `change` made to its repository `name`.
    pub fn with_repository(mut self, name: &str, change: impl FnOnce(&mut SessionRepository)) -> SessionRecord {
        if let Some(repository) = self.repositories.iter_mut().find(|repository| repository.name == name) {
            change(repository);
        }
        self
    }

    /// The record working on `added` too. One it already works on stays as
    /// it is, so this is safe to repeat.
    pub fn with_added(&self, added: &[SessionRepository]) -> SessionRecord {
        let mut next = self.clone();
        for repository in added {
            if next.repository(&repository.name).is_err() {
                next.repositories.push(repository.clone());
            }
        }
        next
    }

    /// Whether the session counts as complete. The user's pick wins when
    /// there is one. Otherwise a session is complete when its work is merged
    /// or finished.
    pub fn is_complete(&self) -> bool {
        self.complete_override
            .unwrap_or(matches!(self.work_state, Some(NextStepState::Merged | NextStepState::Finished)))
    }

    /// The record with the title `title`, in place of any made from its
    /// first message. A model's name no longer replaces it.
    pub fn renamed(&self, title: &str) -> SessionRecord {
        SessionRecord { title: Some(title.to_string()), title_from_message: false, ..self.clone() }
    }

    /// The record linked to `link` at `now`, in place of any other task, or
    /// to none. The same link again keeps its time.
    pub fn linked_to(&self, link: Option<crate::core::tasks::TaskLink>, now: &str) -> SessionRecord {
        if self.task_link == link {
            return self.clone();
        }
        SessionRecord { task_linked_at: link.is_some().then(|| now.to_string()), task_link: link, ..self.clone() }
    }

    /// The record taken off hold: no longer held, by no one, for no
    /// reason. What the hold cut off is kept until the agent takes a
    /// message.
    pub fn released(&self) -> SessionRecord {
        SessionRecord { on_hold: false, held_by: None, hold_reason: None, ..self.clone() }
    }

    /// The record put on hold by orchestrator `by`, or by the user when
    /// `by` is `None`, for `reason`, with what the hold cut off. Never
    /// left live, so it does not start again at the next app start. An
    /// orchestrator's hold does not replace a hold already in place, which
    /// may be the user's, nor the user's pause: `None` then. The user's hold
    /// always applies, and ends a pause.
    pub fn held(&self, by: Option<String>, reason: HoldReason, cut_off: Option<HeldWith>) -> Option<SessionRecord> {
        if by.is_some() && (self.on_hold || self.paused) {
            return None;
        }
        Some(SessionRecord { on_hold: true, paused: false, live: false, held_by: by, hold_reason: Some(reason), held_with: cut_off, ..self.clone() })
    }

    /// The record taken off orchestrator `by`'s hold, only while `by`
    /// still holds it for `reason`. `None` when the hold changed since,
    /// for example because the user took it over.
    pub fn released_by(&self, by: &str, reason: Option<HoldReason>) -> Option<SessionRecord> {
        let still = self.on_hold && self.held_by.as_deref() == Some(by) && self.hold_reason == reason;
        still.then(|| self.released())
    }

    /// What the project and this record say about the branch the session
    /// merges into: `project`'s "Merge into" setting and the recorded
    /// start branch.
    pub fn merge_hints<'a>(&'a self, project: &'a crate::core::Project) -> crate::core::git_ops::branches::MergeHints<'a> {
        crate::core::git_ops::branches::MergeHints {
            setting: project.merge_branch.as_deref(),
            recorded_start: self.worktree_start_branch.as_deref(),
        }
    }

    ///The model and effort to start the CLI with.
    pub fn choice(&self) -> ModelChoice {
        ModelChoice {
            model: self.model.clone(),
            effort: self.effort.clone(),
        }
    }
}

/// Whether a message from `origin` can title or name its session. The
/// messages Automatic writes itself, such as a pause, say nothing about
/// the work.
pub(super) fn says_what_the_work_is(origin: Option<&PromptOrigin>) -> bool {
    !matches!(origin, Some(PromptOrigin::Pause | PromptOrigin::Automatic | PromptOrigin::MergeQueue | PromptOrigin::Queue | PromptOrigin::WorkType { .. }))
}

/// The record after `event`, or `None` when the event does not change it.
pub fn updated_record(record: &SessionRecord, event: &SessionEvent, now: &str) -> Option<SessionRecord> {
    match event {
        SessionEvent::Started { agent_session_id, .. }
            if record.agent_session_id.as_deref() != Some(agent_session_id) =>
        {
            Some(SessionRecord {
                agent_session_id: Some(agent_session_id.clone()),
                ..record.clone()
            })
        }
        // A message the agent took has carried any pending handover. Sending
        // a message is also how the user picks a held session up again.
        SessionEvent::UserPrompt { text, origin, .. } => {
            let (title, title_from_message) = match &record.title {
                Some(title) if !title.trim().is_empty() => (record.title.clone(), record.title_from_message),
                _ => {
                    let title = if says_what_the_work_is(origin.as_ref()) { title_from(text) } else { None };
                    let made = title.is_some();
                    (title, made)
                }
            };
            Some(SessionRecord {
                title,
                title_from_message,
                work_type: match origin {
                    Some(PromptOrigin::WorkType { chosen }) => chosen.clone(),
                    _ => record.work_type.clone(),
                },
                paused: paused_after(origin.as_ref()),
                updated_at: now.to_string(),
                handover_pending: false,
                moved_from: None,
                on_hold: false,
                held_by: None,
                hold_reason: None,
                held_with: None,
                wait: super::waiting::after_prompt(record.wait.as_ref(), origin.as_ref()),
                ..record.clone()
            })
        }
        SessionEvent::TurnStarted => {
            let wait = super::waiting::after_turn_started(record.wait.as_ref());
            (wait != record.wait).then(|| SessionRecord { wait, ..record.clone() })
        }
        SessionEvent::TurnEnded { stop, .. } => {
            let wait = super::waiting::after_turn_ended(record.wait.as_ref(), *stop);
            (wait != record.wait).then(|| SessionRecord { wait, ..record.clone() })
        }
        SessionEvent::WaitChanged { wait } if record.wait.as_ref() != Some(wait) => Some(SessionRecord {
            wait: Some(wait.clone()),
            ..record.clone()
        }),
        // Resume is the other way the user picks a held session up. What
        // the hold cut off stays until the agent is told.
        SessionEvent::Resumed if record.on_hold => Some(record.released()),
        SessionEvent::Renamed { title } if record.title.as_deref() != Some(title) || record.title_from_message => {
            Some(record.renamed(title))
        }
        // Checked and changed in one step, so a name the user typed while
        // the model was asked is never replaced.
        SessionEvent::AutoNamed { title, replaces }
            if record.title_from_message && record.title.as_deref() == Some(replaces) =>
        {
            Some(record.renamed(title))
        }
        SessionEvent::WorkStateChanged { state } if record.work_state != Some(*state) => Some(SessionRecord {
            work_state: Some(*state),
            ..record.clone()
        }),
        SessionEvent::RepositoriesAdded { repositories } => {
            let next = record.with_added(repositories);
            (next != *record).then_some(next)
        }
        SessionEvent::CompleteMarked { complete } if record.complete_override != *complete => Some(SessionRecord {
            complete_override: *complete,
            ..record.clone()
        }),
        SessionEvent::TaskLinkChanged { link } if record.task_link != *link => Some(record.linked_to(link.clone(), now)),
        SessionEvent::ModeChanged { mode, .. } if record.permission_mode != *mode => Some(SessionRecord {
            permission_mode: *mode,
            ..record.clone()
        }),
        SessionEvent::ChoiceChanged { model, effort, .. } if record.model != *model || record.effort != *effort => {
            Some(SessionRecord {
                model: model.clone(),
                effort: effort.clone(),
                ..record.clone()
            })
        }
        // A session only records `exited` when it really ended. The app
        // leaves it out when it quits, so the session stays live. A CLI
        // that ended by itself also stays live, so the next start resumes
        // it. Only a stop Automatic asked for ends the session for good.
        SessionEvent::Exited { requested: true, .. } if record.live => Some(SessionRecord {
            live: false,
            ..record.clone()
        }),
        _ => None,
    }
}

/// A title the user typed, trimmed. Refuses an empty title, more than one
/// line, control characters, and more than [`TITLE_CHARS`] characters, so
/// a chosen title fits where a title from a message does.
pub fn chosen_title(raw: &str) -> Result<String, String> {
    let title = raw.trim();
    if title.is_empty() {
        return Err("Enter a name for the session".into());
    }
    if title.chars().any(char::is_control) {
        return Err("A session name must be one line of text".into());
    }
    if title.chars().count() > TITLE_CHARS {
        return Err(format!("A session name can be at most {} characters", TITLE_CHARS));
    }
    Ok(title.to_string())
}

/// A one-line title from a message, or `None` when the message has no text,
/// such as an image sent on its own. The session then shows as "New
/// session" until a message with text names it.
pub(crate) fn title_from(text: &str) -> Option<String> {
    let line = text.lines().find(|l| !l.trim().is_empty())?.trim();
    Some(match line.char_indices().nth(TITLE_CHARS) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line.to_string(),
    })
}

/// The highest number taken from a saved line. No session comes near it, so
/// a higher one is damage. The frontend counts exactly up to 2^53.
const MAX_SAVED_SEQ: u64 = 1 << 52;

/// A saved line's sequence number, and its event when that can be read.
type ScannedLine = (u64, Option<SessionEvent>);

/// Where a scan of a transcript ended.
#[derive(Clone, Copy, Default)]
struct ScanEnd {
    /// Bytes of the file read.
    offset: u64,
    /// The last line's number, or 0.
    last_seq: u64,
}

/// What a scan does with a last line that has no line end.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LastLine {
    Included,
    /// Leave it for the next scan: it may still be being written.
    OnlyIfComplete,
}

/// The scanned lines whose event could be read. Pure.
fn readable(scanned: Vec<ScannedLine>) -> Vec<SavedEvent> {
    scanned.into_iter().filter_map(|(seq, event)| event.map(|event| SavedEvent { seq, event })).collect()
}

/// Numbers and saves one session's events as they happen.
pub struct Recorder {
    store: TranscriptStore,
    state: Mutex<RecorderState>,
}

struct RecorderState {
    record: SessionRecord,
    next_seq: u64,
    /// How far the file has been read.
    scanned: ScanEnd,
    /// A save failed already. The user is told once, not per event.
    save_failed: bool,
}

/// What [`Recorder::record`] did with an event.
pub struct Recorded {
    pub seq: u64,
    /// Set the first time a save fails, for the GUI to show.
    pub save_error: Option<String>,
}

impl Recorder {
    /// Record into `record`'s transcript, after sequence `last_seq`.
    pub fn new(store: TranscriptStore, record: SessionRecord, last_seq: u64) -> Self {
        Self {
            store,
            state: Mutex::new(RecorderState {
                record,
                next_seq: last_seq + 1,
                scanned: ScanEnd::default(),
                save_failed: false,
            }),
        }
    }

    /// The session's saved events, in order, for a page that then applies
    /// the live ones. Moves the numbering past the highest number read, so
    /// the page never takes a later live event for one it already has.
    ///
    /// The two differ when something else wrote to the transcript, such as
    /// a second copy of the app: reading raises the repeated numbers, and
    /// this recorder knows nothing of them. Recording waits only while the
    /// lines added since the start of this read are read.
    pub fn read_events(&self) -> Result<Vec<SavedEvent>, String> {
        let id = self.state.lock().unwrap().record.id.clone();
        let (mut scanned, end) = self.store.scan_from(&id, ScanEnd::default(), LastLine::OnlyIfComplete)?;
        let mut state = self.state.lock().unwrap();
        scanned.extend(self.catch_up_from(&mut state, end)?);
        Ok(readable(scanned))
    }

    /// Move the numbering past what else was written to the transcript.
    /// Reads only the lines added since the last read.
    pub fn catch_up(&self) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        let from = state.scanned;
        self.catch_up_from(&mut state, from).map(|_| ())
    }

    /// Read the lines after `from` and number the next event past them.
    fn catch_up_from(&self, state: &mut RecorderState, from: ScanEnd) -> Result<Vec<ScannedLine>, String> {
        let (added, end) = self.store.scan_from(&state.record.id, from, LastLine::Included)?;
        state.scanned = end;
        state.next_seq = state.next_seq.max(end.last_seq + 1);
        Ok(added)
    }

    /// Number `event`, append it to the transcript, and update the record
    /// when the event changes it. The session goes on if saving fails.
    pub fn record(&self, event: &SessionEvent) -> Recorded {
        let mut state = self.state.lock().unwrap();
        let seq = state.next_seq;
        state.next_seq += 1;
        let id = state.record.id.clone();
        let mut result = self.store.append_event(&id, &SavedEvent { seq, event: event.clone() });
        if result.is_ok() {
            if let Some(next) = updated_record(&state.record, event, &chrono::Utc::now().to_rfc3339()) {
                result = self.store.save_record(&next);
                state.record = next;
            }
        }
        let save_error = match result {
            Err(e) if !state.save_failed => {
                state.save_failed = true;
                eprintln!("[automatic] could not save agent session {}: {}", id, e);
                Some(format!("This conversation is not being saved: {}", e))
            }
            _ => None,
        };
        Recorded { seq, save_error }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";

    fn record() -> SessionRecord {
        SessionRecord {
            id: ID.into(),
            agent: AgentKind::Claude,
            plan: None,
            project: "proj".into(),
            folder: "/work/proj".into(),
            title: None,
            title_from_message: false,
            agent_session_id: None,
            started_at: "2026-12-07T00:00:00Z".into(),
            updated_at: "2026-12-07T00:00:00Z".into(),
            model: None,
            effort: None,
            permission_mode: PermissionMode::Ask,
            live: false,
            handover_pending: false,
            moved_from: None,
            archived: false,
            on_hold: false,
            paused: false,
            worktree_branch: None,
            worktree_start_branch: None,
            worktree_other_branch: None,
            worktrees_at_start: None,
            orchestrator_id: None,
            requested_by: None,
            external_ref: None,
            task_link: None,
            task_linked_at: None,
            work_type: None,
            orchestrator_run: None,
            reviews: None,
            held_by: None,
            hold_reason: None,
            held_with: None,
            head_at_start: None,
            dirty_at_start: None,
            work_state: None,
            complete_override: None,
            wait: None,
            repositories: Vec::new(),
        }
    }

    #[test]
    fn who_asked_for_a_session_round_trips_and_old_records_load_without_it() {
        let asked = SessionRecord { requested_by: Some("s0".into()), ..record() };
        let saved = serde_json::to_value(&asked).unwrap();
        assert_eq!(serde_json::from_value::<SessionRecord>(saved).unwrap(), asked);
        let old = serde_json::to_value(record()).unwrap();
        assert!(old.get("requestedBy").is_none());
        assert_eq!(serde_json::from_value::<SessionRecord>(old).unwrap().requested_by, None);
    }

    fn task_link(key: &str) -> crate::core::tasks::TaskLink {
        crate::core::tasks::TaskLink { tracker: "linear".into(), account: "a1".into(), task_id: format!("id-{key}"), key: key.into() }
    }

    #[test]
    fn a_task_link_round_trips_beside_the_external_ref_and_old_records_load_without_it() {
        let linked = SessionRecord { task_link: Some(task_link("SHOP-142")), external_ref: Some("acme/app#12".into()), ..record() };
        let saved = serde_json::to_value(&linked).unwrap();
        assert_eq!(
            saved["taskLink"],
            serde_json::json!({ "tracker": "linear", "account": "a1", "taskId": "id-SHOP-142", "key": "SHOP-142" })
        );
        assert_eq!(serde_json::from_value::<SessionRecord>(saved).unwrap(), linked);
        let old = serde_json::to_value(record()).unwrap();
        assert!(old.get("taskLink").is_none());
        assert_eq!(serde_json::from_value::<SessionRecord>(old).unwrap().task_link, None);
    }

    #[test]
    fn a_running_session_keeps_its_link_through_later_events_and_can_replace_and_remove_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let before = SessionRecord { external_ref: Some("acme/app#12".into()), ..record() };
        store.save_record(&before).unwrap();
        let recorder = Recorder::new(store.clone(), before.clone(), 0);
        for link in [Some(task_link("SHOP-142")), Some(task_link("SHOP-9")), None] {
            recorder.record(&SessionEvent::TaskLinkChanged { link: link.clone() });
            recorder.record(&SessionEvent::Renamed { title: format!("{link:?}") });
            let saved = store.load_record(ID).unwrap();
            assert_eq!(saved.task_link, link);
            assert_eq!(saved.external_ref, before.external_ref);
            assert_eq!(saved.updated_at, before.updated_at, "a link is not a use of the session");
        }
    }

    #[test]
    fn a_launch_keeps_the_link_saved_while_it_was_prepared() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let linked = SessionRecord { task_link: Some(task_link("SHOP-142")), ..record() };
        for (launching, saved) in [(record(), linked.clone()), (linked, record())] {
            store.save_record(&saved).unwrap();
            assert_eq!(store.save_launched(&launching).unwrap().task_link, saved.task_link);
            assert_eq!(store.load_record(ID).unwrap().task_link, saved.task_link);
        }
    }

    #[test]
    fn the_other_branch_of_a_removed_worktree_round_trips_and_old_records_load_without_it() {
        let left = SessionRecord { worktree_other_branch: Some("feature/y".into()), ..record() };
        let saved = serde_json::to_value(&left).unwrap();
        assert_eq!(saved["worktreeOtherBranch"], "feature/y");
        assert_eq!(serde_json::from_value::<SessionRecord>(saved).unwrap(), left);
        let old = serde_json::to_value(record()).unwrap();
        assert!(old.get("worktreeOtherBranch").is_none());
        assert_eq!(serde_json::from_value::<SessionRecord>(old).unwrap().worktree_other_branch, None);
    }

    #[test]
    fn a_record_without_a_plan_runs_on_the_default_plan() {
        let mut saved = serde_json::to_value(record()).unwrap();
        assert!(saved.get("plan").is_none(), "the Default plan is not written");
        saved.as_object_mut().unwrap().remove("plan");
        let loaded: SessionRecord = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(loaded.plan, None);
        saved["plan"] = serde_json::json!("0123456789abcdef0123456789abcdef");
        let loaded: SessionRecord = serde_json::from_value(saved).unwrap();
        assert_eq!(loaded.plan.as_deref(), Some("0123456789abcdef0123456789abcdef"));
    }

    #[test]
    fn concurrent_record_saves_never_leave_a_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let threads: Vec<_> = (0..8)
            .map(|n| {
                let store = store.clone();
                std::thread::spawn(move || {
                    let mut r = record();
                    r.title = Some(format!("title {}", n));
                    store.save_record(&r).unwrap();
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        assert!(store.load_record(ID).unwrap().title.unwrap().starts_with("title "));
        let leftovers = fs::read_dir(dir.path()).unwrap().filter_map(Result::ok).filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).count();
        assert_eq!(leftovers, 0);
    }

    #[test]
    fn records_saved_before_the_model_choice_load_with_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let old = serde_json::json!({ "id": ID, "agent": "claude", "project": "proj", "folder": "/work/proj",
            "title": null, "agentSessionId": "cli-1", "startedAt": "t", "updatedAt": "t" });
        fs::write(dir.path().join(format!("{}.json", ID)), old.to_string()).unwrap();
        let loaded = store.load_record(ID).unwrap();
        assert_eq!(loaded.choice(), ModelChoice::default());
        assert_eq!(loaded.permission_mode, PermissionMode::Ask);
        assert!(!loaded.live, "an old record must not be resumed at startup");
    }

    #[test]
    fn an_exit_ends_a_live_session() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let live = SessionRecord { live: true, ..record() };
        store.save_record(&live).unwrap();
        let recorder = Recorder::new(store.clone(), live, 0);
        recorder.record(&SessionEvent::TurnStarted);
        assert!(store.load_record(ID).unwrap().live);
        recorder.record(&SessionEvent::Exited { code: Some(0), requested: true });
        assert!(!store.load_record(ID).unwrap().live);
    }

    #[test]
    fn a_cli_that_ends_by_itself_stays_live_for_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let live = SessionRecord { live: true, ..record() };
        store.save_record(&live).unwrap();
        let recorder = Recorder::new(store.clone(), live, 0);
        recorder.record(&SessionEvent::Exited { code: Some(0), requested: false });
        assert!(store.load_record(ID).unwrap().live);
    }

    #[test]
    fn an_exit_saved_before_requested_existed_loads_as_not_requested() {
        let old: SessionEvent = serde_json::from_value(serde_json::json!({ "type": "exited", "code": 0 })).unwrap();
        assert_eq!(old, SessionEvent::Exited { code: Some(0), requested: false });
    }

    #[test]
    fn a_subagent_saved_before_usage_and_model_existed_loads_without_them() {
        let old: SessionEvent = serde_json::from_value(serde_json::json!({
            "type": "subagentUpdated", "subagentId": "a1", "toolCallId": null, "title": "A",
            "agentType": null, "activity": null, "report": null, "status": "running", "atMs": 1,
        }))
        .unwrap();
        assert!(matches!(old, SessionEvent::SubagentUpdated { usage: None, model: None, .. }));
    }

    #[test]
    fn a_record_keeps_the_model_choice_for_resume() {
        let choice = ModelChoice { model: Some("opus".into()), effort: Some("high".into()) };
        let record = SessionRecord::new(ID, AgentKind::Claude, "proj", "/work/proj", &choice, PermissionMode::Plan, "t");
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        store.save_record(&record).unwrap();
        let loaded = store.load_record(ID).unwrap();
        assert_eq!(loaded.choice(), choice);
        assert_eq!(loaded.permission_mode, PermissionMode::Plan);
    }

    #[test]
    fn a_choice_change_is_saved_for_resume() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let recorder = Recorder::new(store.clone(), record(), 0);
        recorder.record(&SessionEvent::ChoiceChanged { model: Some("opus".into()), effort: Some("max".into()), next_turn: false });
        let saved = store.load_record(ID).unwrap();
        assert_eq!(saved.choice(), ModelChoice { model: Some("opus".into()), effort: Some("max".into()) });
    }

    #[test]
    fn the_next_message_clears_a_pending_handover() {
        let pending = SessionRecord { handover_pending: true, ..record() };
        let after = updated_record(&pending, &SessionEvent::UserPrompt { text: "go".into(), attachments: vec![], origin: None }, "now").unwrap();
        assert!(!after.handover_pending);
        let moved = SessionRecord { handover_pending: true, moved_from: Some("/old".into()), ..record() };
        let after = updated_record(&moved, &SessionEvent::UserPrompt { text: "go".into(), attachments: vec![], origin: None }, "now").unwrap();
        assert_eq!(after.moved_from, None);
        // Older records have no such field and load as not pending.
        let mut json = serde_json::to_value(record()).unwrap();
        json.as_object_mut().unwrap().remove("handoverPending");
        assert!(!serde_json::from_value::<SessionRecord>(json).unwrap().handover_pending);
    }

    #[test]
    fn a_mode_change_is_saved_for_resume() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let recorder = Recorder::new(store.clone(), record(), 0);
        recorder.record(&SessionEvent::ModeChanged { mode: PermissionMode::AllowAll, next_turn: true });
        assert_eq!(store.load_record(ID).unwrap().permission_mode, PermissionMode::AllowAll);
    }

    #[test]
    fn records_and_events_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().join("transcripts"));
        store.save_record(&record()).unwrap();
        let recorder = Recorder::new(store.clone(), record(), 0);
        recorder.record(&SessionEvent::Started { agent_session_id: "cli-1".into(), model: None });
        recorder.record(&SessionEvent::UserPrompt { text: "Fix the build\nplease".into(), attachments: vec![], origin: None });
        let third = recorder.record(&SessionEvent::TurnStarted);
        assert_eq!(third.seq, 3);
        assert!(third.save_error.is_none());

        let events = store.read_events(ID).unwrap();
        assert_eq!(events.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![1, 2, 3]);
        assert_eq!(events[2].event, SessionEvent::TurnStarted);
        let saved = store.load_record(ID).unwrap();
        assert_eq!(saved.agent_session_id.as_deref(), Some("cli-1"));
        assert_eq!(saved.title.as_deref(), Some("Fix the build"));
        assert_eq!(store.last_seq(ID).unwrap(), 3);
        assert_eq!(store.list_records().unwrap(), vec![saved]);
    }

    #[test]
    fn a_subagent_s_events_are_saved_with_their_tag_and_never_set_the_title() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        store.save_record(&record()).unwrap();
        let recorder = Recorder::new(store.clone(), record(), 0);
        let tagged = vec![
            SessionEvent::SubagentPrompt { subagent_id: "a1".into(), text: "Count the files".into() },
            SessionEvent::MessageChunk { text: "3".into(), subagent_id: Some("a1".into()) },
            SessionEvent::ToolCall { tool_call_id: "s1".into(), name: "Glob".into(), title: "*".into(), subagent_id: Some("a1".into()) },
            SessionEvent::PermissionRequested {
                request_id: "p1".into(),
                title: "Allow Bash?".into(),
                detail: "ls".into(),
                reason: None,
                options: Vec::new(),
                complete: true,
                subagent_id: Some("a1".into()),
            },
        ];
        for event in &tagged {
            recorder.record(event);
        }
        let read: Vec<SessionEvent> = store.read_events(ID).unwrap().into_iter().map(|e| e.event).collect();
        assert_eq!(read, tagged);
        assert_eq!(store.load_record(ID).unwrap().title, None, "a subagent's brief is not the user's first message");
    }

    #[test]
    fn a_resumed_session_continues_the_numbering_and_keeps_its_title() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let mut first = record();
        first.title = Some("First".into());
        let recorder = Recorder::new(store.clone(), first, 7);
        assert_eq!(recorder.record(&SessionEvent::UserPrompt { text: "Second".into(), attachments: vec![], origin: None }).seq, 8);
        assert_eq!(store.load_record(ID).unwrap().title.as_deref(), Some("First"));
    }

    #[test]
    fn ids_that_are_not_uuids_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        assert!(store.read_events("../../etc/passwd").is_err());
        assert!(store.load_record("x").is_err());
    }

    #[test]
    fn another_spelling_of_an_id_cannot_reach_the_sessions_files() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let id = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";
        let saved = SessionRecord { id: id.into(), ..record() };
        store.save_record(&saved).unwrap();
        for other in [id.to_uppercase(), id.replace('-', ""), format!("{{{}}}", id)] {
            assert!(!is_session_id(&other));
            assert!(store.save_record(&SessionRecord { id: other.clone(), ..record() }).is_err());
            assert!(store.delete(&other).is_err());
        }
        assert_eq!(store.load_record(id).unwrap(), saved);
    }

    #[test]
    fn an_archived_record_round_trips_and_old_records_load_unarchived() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        store.save_record(&SessionRecord { archived: true, ..record() }).unwrap();
        assert!(store.load_record(ID).unwrap().archived);
        let mut json = serde_json::to_value(record()).unwrap();
        json.as_object_mut().unwrap().remove("archived");
        assert!(!serde_json::from_value::<SessionRecord>(json).unwrap().archived);
    }

    #[test]
    fn a_work_state_change_is_saved_and_an_unchanged_one_is_not() {
        let state = SessionEvent::WorkStateChanged { state: NextStepState::Finished };
        let after = updated_record(&record(), &state, "now").unwrap();
        assert_eq!(after.work_state, Some(NextStepState::Finished));
        assert_eq!(after.updated_at, record().updated_at, "a check is not a use of the session");
        assert_eq!(updated_record(&after, &state, "now"), None);
    }

    #[test]
    fn a_complete_mark_is_saved_and_an_unchanged_one_is_not() {
        let mark = SessionEvent::CompleteMarked { complete: Some(false) };
        let after = updated_record(&record(), &mark, "now").unwrap();
        assert_eq!(after.complete_override, Some(false));
        assert_eq!(updated_record(&after, &mark, "now"), None);
        let cleared = updated_record(&after, &SessionEvent::CompleteMarked { complete: None }, "now").unwrap();
        assert_eq!(cleared.complete_override, None);
    }

    #[test]
    fn a_wait_starts_from_its_event_and_ends_with_the_reply_or_the_next_turn() {
        use super::super::{events::TurnStop, waiting::SessionWait};
        let asked = SessionWait::Orchestrator { orchestrator_id: "o1".into(), name: "Test Manager".into(), since: "t1".into(), reason: None };
        let event = SessionEvent::WaitChanged { wait: asked.clone() };
        let waits = updated_record(&record(), &event, "now").unwrap();
        assert_eq!(waits.wait, Some(asked.clone()));
        assert_eq!(updated_record(&waits, &event, "now"), None, "nothing to save twice");
        assert_eq!(updated_record(&waits, &SessionEvent::TurnStarted, "now"), None, "a turn leaves the wait");
        let prompt = |origin| SessionEvent::UserPrompt { text: "hi".into(), attachments: Vec::new(), origin };
        assert_eq!(updated_record(&waits, &prompt(None), "now").unwrap().wait, Some(asked), "the user's message leaves it");
        let reply = PromptOrigin::Orchestrator { id: Some("o1".into()), name: "Renamed".into() };
        assert_eq!(updated_record(&waits, &prompt(Some(reply)), "now").unwrap().wait, None);

        let ended = |stop| SessionEvent::TurnEnded { stop, message: None };
        assert_eq!(updated_record(&waits, &ended(TurnStop::Completed), "now"), None);
        assert_eq!(updated_record(&waits, &ended(TurnStop::Failed), "now").unwrap().wait, None, "the user looks at the failure");

        let says = SessionRecord { wait: Some(SessionWait::User { reason: "Pick a colour".into() }), ..record() };
        assert_eq!(updated_record(&says, &SessionEvent::TurnStarted, "now").unwrap().wait, None);
        assert_eq!(updated_record(&record(), &SessionEvent::TurnStarted, "now"), None, "most turns save nothing");
    }

    #[test]
    fn a_record_saved_before_waits_existed_loads_without_one() {
        let json = serde_json::to_value(record()).unwrap();
        assert!(json.get("wait").is_none(), "none is left out");
        assert_eq!(serde_json::from_value::<SessionRecord>(json).unwrap().wait, None);
    }

    #[test]
    fn the_override_decides_completeness_and_otherwise_the_work_state_does() {
        let with = |work_state: Option<NextStepState>, complete_override: Option<bool>| SessionRecord {
            work_state,
            complete_override,
            ..record()
        };
        for state in [NextStepState::Merged, NextStepState::Finished] {
            assert!(with(Some(state), None).is_complete(), "{:?} is complete", state);
            assert!(!with(Some(state), Some(false)).is_complete(), "{:?} marked not complete", state);
            assert!(with(Some(state), Some(true)).is_complete());
        }
        for state in [
            NextStepState::Uncommitted,
            NextStepState::Unmerged,
            NextStepState::Untouched,
            NextStepState::Clean,
            NextStepState::None,
        ] {
            assert!(!with(Some(state), None).is_complete(), "{:?} is not complete", state);
            assert!(with(Some(state), Some(true)).is_complete(), "{:?} marked complete", state);
        }
        assert!(!with(None, None).is_complete());
        assert!(with(None, Some(true)).is_complete());
    }

    #[test]
    fn records_saved_before_completion_existed_load_without_it() {
        let finished = SessionRecord { work_state: Some(NextStepState::Finished), ..record() };
        let mut json = serde_json::to_value(finished).unwrap();
        let object = json.as_object_mut().unwrap();
        object.remove("workState");
        object.remove("completeOverride");
        let loaded: SessionRecord = serde_json::from_value(json).unwrap();
        assert_eq!(loaded.work_state, None);
        assert_eq!(loaded.complete_override, None);
        assert!(!loaded.is_complete());
    }

    #[test]
    fn a_change_to_a_record_is_saved_only_when_the_change_returns_one() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        store.save_record(&record()).unwrap();
        assert_eq!(store.update_record(ID, |_| None).unwrap(), None);
        assert_eq!(store.load_record(ID).unwrap(), record());
        let saved = store.update_record(ID, |r| Some(SessionRecord { title: Some("Mine".into()), ..r })).unwrap();
        assert_eq!(saved.unwrap().title.as_deref(), Some("Mine"));
        assert_eq!(store.load_record(ID).unwrap().title.as_deref(), Some("Mine"));
    }

    #[test]
    fn a_launch_keeps_the_name_saved_while_it_was_prepared() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let from_message = SessionRecord { title: Some("the build is broken".into()), title_from_message: true, ..record() };
        store.save_record(&from_message).unwrap();
        // The launch's copy is loaded, then a model names the session.
        let launching = store.load_record(ID).unwrap();
        store.update_record(ID, |r| Some(SessionRecord { title: Some("Fix the build".into()), title_from_message: false, ..r })).unwrap();
        let saved = store.save_launched(&launching).unwrap();
        assert_eq!(saved.title.as_deref(), Some("Fix the build"));
        assert!(!saved.title_from_message);
        assert_eq!(store.load_record(ID).unwrap(), saved, "the launch's other fields are saved");
    }

    #[test]
    fn a_launch_with_no_saved_record_saves_its_own_title() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let new = SessionRecord { title: Some("Typed".into()), title_from_message: false, ..record() };
        assert_eq!(store.save_launched(&new).unwrap(), new);
        assert_eq!(store.load_record(ID).unwrap(), new);
    }

    #[test]
    fn two_changes_to_one_record_both_survive_when_the_first_is_slow() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        store.save_record(&record()).unwrap();
        let slow = store.clone();
        let first = std::thread::spawn(move || {
            slow.update_record(ID, |r| {
                // Hold the record while the other change tries to load it.
                std::thread::sleep(std::time::Duration::from_millis(200));
                Some(SessionRecord { complete_override: Some(true), ..r })
            })
            .unwrap();
        });
        std::thread::sleep(std::time::Duration::from_millis(50));
        store
            .update_record(ID, |r| Some(SessionRecord { title: Some("Mine".into()), ..r }))
            .unwrap();
        first.join().unwrap();
        let saved = store.load_record(ID).unwrap();
        assert_eq!(saved.complete_override, Some(true), "the first change was lost");
        assert_eq!(saved.title.as_deref(), Some("Mine"), "the second change was lost");
    }

    #[test]
    fn a_held_record_round_trips_and_old_records_load_not_held() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        store.save_record(&SessionRecord { on_hold: true, ..record() }).unwrap();
        assert!(store.load_record(ID).unwrap().on_hold);
        let mut json = serde_json::to_value(record()).unwrap();
        json.as_object_mut().unwrap().remove("onHold");
        assert!(!serde_json::from_value::<SessionRecord>(json).unwrap().on_hold);
    }

    #[test]
    fn a_hold_reason_and_what_it_cut_off_round_trip_and_old_records_load_without_them() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let held_with = HeldWith { mid_turn: true, open_requests: vec!["a question: Why?".into()], background_tasks: 1 };
        let held = SessionRecord {
            on_hold: true,
            held_by: Some("orch".into()),
            hold_reason: Some(HoldReason::Pause),
            held_with: Some(held_with.clone()),
            ..record()
        };
        store.save_record(&held).unwrap();
        let loaded = store.load_record(ID).unwrap();
        assert_eq!(loaded.hold_reason, Some(HoldReason::Pause));
        assert_eq!(loaded.held_with, Some(held_with));
        let mut json = serde_json::to_value(&held).unwrap();
        json.as_object_mut().unwrap().remove("holdReason");
        json.as_object_mut().unwrap().remove("heldWith");
        let old = serde_json::from_value::<SessionRecord>(json).unwrap();
        assert_eq!((old.hold_reason, old.held_with), (None, None));
    }

    #[test]
    fn an_orchestrator_neither_replaces_a_hold_nor_releases_one_it_does_not_hold() {
        let cut = HeldWith { mid_turn: true, ..HeldWith::default() };
        let held = record().held(Some("orch".into()), HoldReason::Pause, Some(cut.clone())).unwrap();
        assert!(held.on_hold && !held.live);
        assert_eq!((held.held_by.as_deref(), held.hold_reason, held.held_with.clone()), (Some("orch"), Some(HoldReason::Pause), Some(cut)));
        let users = record().held(None, HoldReason::User, None).unwrap();
        assert!(users.held(Some("orch".into()), HoldReason::Pause, None).is_none(), "the user's hold stays");
        assert!(held.held(None, HoldReason::User, None).is_some(), "the user's hold always applies");

        assert!(held.released_by("orch", Some(HoldReason::Pause)).is_some());
        assert!(held.released_by("orch", Some(HoldReason::Orchestrator)).is_none(), "another kind of hold");
        assert!(held.released_by("other", Some(HoldReason::Pause)).is_none(), "another orchestrator's");
        assert!(users.released_by("orch", Some(HoldReason::Pause)).is_none(), "the user took it over");
        let released = held.released_by("orch", Some(HoldReason::Pause)).unwrap();
        assert!(!released.on_hold && released.held_with.is_some(), "what was cut off stays until the agent is told");
    }

    #[test]
    fn a_work_type_switch_is_kept_by_later_messages_and_names_no_session() {
        let sent = |origin| SessionEvent::UserPrompt { text: "Switch".into(), attachments: vec![], origin };
        let bug = crate::agent_sessions::work_types::ChosenWorkType { name: "Bug fix".into(), instructions: "Find it.".into() };
        let switched = updated_record(&record(), &sent(Some(PromptOrigin::WorkType { chosen: Some(bug.clone()) })), "t").unwrap();
        assert_eq!(switched.work_type, Some(bug.clone()));
        assert_eq!(switched.title, None);
        let later = updated_record(&switched, &sent(None), "t").unwrap();
        assert_eq!(later.work_type, Some(bug));
        let general = updated_record(&later, &sent(Some(PromptOrigin::WorkType { chosen: None })), "t").unwrap();
        assert_eq!(general.work_type, None);
    }

    #[test]
    fn the_pause_message_pauses_a_session_until_the_next_other_message_or_a_hold() {
        let sent = |origin| SessionEvent::UserPrompt { text: "Pause".into(), attachments: vec![], origin };
        let paused = updated_record(&SessionRecord { live: true, ..record() }, &sent(Some(PromptOrigin::Pause)), "t").unwrap();
        assert!(paused.paused);
        assert_eq!(paused.title, None, "the pause message names no session");
        let exited = updated_record(&paused, &SessionEvent::Exited { code: Some(0), requested: true }, "t").unwrap();
        assert!(exited.paused, "an exit keeps the pause");
        assert!(updated_record(&exited, &SessionEvent::Resumed, "t").is_none_or(|r| r.paused), "a resume keeps the pause");
        assert!(!updated_record(&paused, &sent(None), "t").unwrap().paused);
        assert!(!updated_record(&paused, &sent(Some(PromptOrigin::Automatic)), "t").unwrap().paused);
        let held = paused.held(None, HoldReason::User, None).unwrap();
        assert!(held.on_hold && !held.paused, "the user's hold ends the pause");
        assert!(paused.held(Some("orch".into()), HoldReason::Pause, None).is_none(), "an orchestrator's does not replace it");
        let mut old = serde_json::to_value(&paused).unwrap();
        assert!(serde_json::from_value::<SessionRecord>(old.clone()).unwrap().paused);
        old.as_object_mut().unwrap().remove("paused");
        assert!(!serde_json::from_value::<SessionRecord>(old).unwrap().paused);
    }

    #[test]
    fn a_message_or_a_resume_takes_a_session_off_hold_and_other_events_do_not() {
        let held = SessionRecord {
            on_hold: true,
            hold_reason: Some(HoldReason::User),
            held_with: Some(HeldWith { mid_turn: true, ..HeldWith::default() }),
            ..record()
        };
        let prompt = SessionEvent::UserPrompt { text: "carry on".into(), attachments: vec![], origin: None };
        let released = updated_record(&held, &SessionEvent::Resumed, "t").unwrap();
        assert!(!released.on_hold);
        assert_eq!(released.hold_reason, None);
        assert!(released.held_with.is_some(), "a resume keeps what was cut off until the agent is told");
        let told = updated_record(&released, &prompt, "t").unwrap();
        assert_eq!(told.held_with, None, "a message the agent took clears it");
        assert!(!updated_record(&held, &prompt, "t").unwrap().on_hold);
        assert!(updated_record(&held, &SessionEvent::TurnStarted, "t").is_none());
    }

    #[test]
    fn delete_removes_one_session_and_keeps_the_others() {
        const OTHER: &str = "7b1c0f2e-9a4d-4c3e-8f21-5d6e7a8b9c0d";
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        store.save_record(&record()).unwrap();
        store.save_record(&SessionRecord { id: OTHER.into(), ..record() }).unwrap();
        store.append_event(ID, &SavedEvent { seq: 1, event: SessionEvent::TurnStarted }).unwrap();
        store.delete(ID).unwrap();
        assert!(store.load_record(ID).is_err());
        assert!(store.read_events(ID).unwrap().is_empty());
        assert!(!dir.path().join(format!("{}.jsonl", ID)).exists());
        assert_eq!(store.list_records().unwrap().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec![OTHER]);
    }

    #[test]
    fn deleting_a_session_that_is_already_gone_is_not_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        assert!(store.delete(ID).is_ok());
    }

    #[test]
    fn delete_refuses_an_id_that_is_not_a_uuid() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        assert!(store.delete("../../etc/passwd").is_err());
    }

    #[test]
    fn a_cut_short_line_is_skipped_and_the_rest_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        store.append_event(ID, &SavedEvent { seq: 1, event: SessionEvent::TurnStarted }).unwrap();
        fs::OpenOptions::new()
            .append(true)
            .open(dir.path().join(format!("{}.jsonl", ID)))
            .unwrap()
            .write_all(b"{\"seq\":2,\"ev")
            .unwrap();
        assert_eq!(store.read_events(ID).unwrap().len(), 1);
    }

    #[test]
    fn a_usage_event_saved_before_parts_existed_loads_with_no_parts() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let line = r#"{"seq":1,"event":{"type":"usageUpdated","plan":null,"limits":null,"context":{"usedTokens":10,"maxTokens":100,"autoCompactAt":null}}}"#;
        fs::write(dir.path().join(format!("{}.jsonl", ID)), format!("{}\n", line)).unwrap();
        let events = store.read_events(ID).unwrap();
        assert_eq!(events.len(), 1);
        match &events[0].event {
            SessionEvent::UsageUpdated { context: Some(context), .. } => {
                assert_eq!(context.used_tokens, 10);
                assert!(context.parts.is_empty());
            }
            other => panic!("expected a usage event, got {:?}", other),
        }
    }

    #[test]
    fn a_line_whose_event_cannot_be_read_still_counts_toward_the_last_sequence_number() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let first = serde_json::to_string(&SavedEvent { seq: 1, event: SessionEvent::TurnStarted }).unwrap();
        let text = format!("{}\n{}\n", first, r#"{"seq":2,"event":{"type":"notAnEvent"}}"#);
        fs::write(dir.path().join(format!("{}.jsonl", ID)), text).unwrap();
        assert_eq!(store.read_events(ID).unwrap().len(), 1);
        assert_eq!(store.last_seq(ID).unwrap(), 2);
    }

    #[test]
    fn a_repeated_sequence_number_is_raised_so_the_later_event_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let line = |seq| serde_json::to_string(&SavedEvent { seq, event: SessionEvent::TurnStarted }).unwrap();
        let text = format!("{}\n{}\n{}\n", line(1), line(2), line(2));
        fs::write(dir.path().join(format!("{}.jsonl", ID)), text).unwrap();
        let seqs: Vec<u64> = store.read_events(ID).unwrap().iter().map(|e| e.seq).collect();
        assert_eq!(seqs, vec![1, 2, 3]);
        assert_eq!(store.last_seq(ID).unwrap(), 3);
    }

    #[test]
    fn reading_a_running_session_moves_its_numbering_past_what_a_second_writer_added() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let running = Recorder::new(store.clone(), record(), 0);
        running.record(&SessionEvent::TurnStarted);
        // A second copy of the app resumes the session.
        let second = Recorder::new(store.clone(), record(), store.last_seq(ID).unwrap());
        for _ in 0..3 {
            second.record(&SessionEvent::ResumedAfterRestart { interrupted_turn: true });
        }
        assert_eq!(running.record(&SessionEvent::TurnStarted).seq, 2, "it cannot know of the other writer yet");

        let shown = running.read_events().unwrap().last().unwrap().seq;
        assert_eq!(shown, 5);
        assert_eq!(running.record(&SessionEvent::TurnStarted).seq, 6);
        let seqs: Vec<u64> = store.read_events(ID).unwrap().iter().map(|e| e.seq).collect();
        assert_eq!(seqs, vec![1, 2, 3, 4, 5, 6], "the live and the saved numbers agree again");
    }

    #[test]
    fn catching_up_reads_on_from_the_last_read() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let recorder = Recorder::new(store.clone(), record(), 0);
        recorder.record(&SessionEvent::TurnStarted);
        recorder.catch_up().unwrap();
        for _ in 0..2 {
            let seq = store.last_seq(ID).unwrap() + 1;
            store.append_event(ID, &SavedEvent { seq, event: SessionEvent::TurnStarted }).unwrap();
            recorder.catch_up().unwrap();
            assert_eq!(recorder.record(&SessionEvent::TurnStarted).seq, seq + 1);
        }
    }

    #[test]
    fn a_line_still_being_written_is_left_for_the_next_scan() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let line = serde_json::to_string(&SavedEvent { seq: 1, event: SessionEvent::TurnStarted }).unwrap();
        fs::write(dir.path().join(format!("{}.jsonl", ID)), format!("{}\n{}", line, &line[..9])).unwrap();
        let (first, end) = store.scan_from(ID, ScanEnd::default(), LastLine::OnlyIfComplete).unwrap();
        assert_eq!((first.len(), end.last_seq), (1, 1));
        fs::write(dir.path().join(format!("{}.jsonl", ID)), format!("{}\n{}\n", line, line)).unwrap();
        let (rest, end) = store.scan_from(ID, end, LastLine::Included).unwrap();
        assert_eq!((rest.len(), end.last_seq), (1, 2));
    }

    #[test]
    fn a_damaged_huge_number_is_replaced_by_the_next_one() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        for seq in [1, u64::MAX, 3] {
            store.append_event(ID, &SavedEvent { seq, event: SessionEvent::TurnStarted }).unwrap();
        }
        let recorder = Recorder::new(store, record(), 0);
        let seqs: Vec<u64> = recorder.read_events().unwrap().iter().map(|e| e.seq).collect();
        assert_eq!(seqs, vec![1, 2, 3]);
        assert_eq!(recorder.record(&SessionEvent::TurnStarted).seq, 4);
    }

    #[test]
    fn reading_a_running_session_never_lowers_its_numbering() {
        let dir = tempfile::tempdir().unwrap();
        let recorder = Recorder::new(TranscriptStore::at(dir.path().to_path_buf()), record(), 7);
        assert_eq!(recorder.read_events().unwrap(), Vec::new());
        assert_eq!(recorder.record(&SessionEvent::TurnStarted).seq, 8);
    }

    #[test]
    fn a_failed_save_is_reported_once() {
        let dir = tempfile::tempdir().unwrap();
        // A file where the folder should be makes every save fail.
        let blocked = dir.path().join("blocked");
        fs::write(&blocked, "").unwrap();
        let recorder = Recorder::new(TranscriptStore::at(blocked), record(), 0);
        assert!(recorder.record(&SessionEvent::TurnStarted).save_error.is_some());
        assert!(recorder.record(&SessionEvent::TurnStarted).save_error.is_none());
    }

    #[test]
    fn a_rename_sets_the_title_and_later_messages_keep_it() {
        let renamed = updated_record(&record(), &SessionEvent::Renamed { title: "Mine".into() }, "now").unwrap();
        assert_eq!(renamed.title.as_deref(), Some("Mine"));
        let prompted =
            updated_record(&renamed, &SessionEvent::UserPrompt { text: "go".into(), attachments: vec![], origin: None }, "now").unwrap();
        assert_eq!(prompted.title.as_deref(), Some("Mine"));
        assert_eq!(updated_record(&renamed, &SessionEvent::Renamed { title: "Mine".into() }, "now"), None);
    }

    #[test]
    fn a_models_name_replaces_only_the_title_it_was_made_for() {
        let prompt = SessionEvent::UserPrompt { text: "the build is broken".into(), attachments: vec![], origin: None };
        let prompted = updated_record(&record(), &prompt, "t1").unwrap();
        let named = SessionEvent::AutoNamed { title: "Fix the build".into(), replaces: "the build is broken".into() };
        let after = updated_record(&prompted, &named, "t2").unwrap();
        assert_eq!(after.title.as_deref(), Some("Fix the build"));
        assert_eq!(after.updated_at, "t1", "a name does not move the session up the list");
        // The user typed a name while the model was asked.
        let mine = updated_record(&prompted, &SessionEvent::Renamed { title: "Mine".into() }, "t2").unwrap();
        assert_eq!(updated_record(&mine, &named, "t3"), None);
        assert_eq!(updated_record(&record(), &named, "t3"), None, "a session with no title has nothing to replace");
        assert_eq!(updated_record(&after, &named, "t3"), None, "a second time changes nothing");
        // The user renamed it, then typed the first line back.
        let back = updated_record(&mine, &SessionEvent::Renamed { title: "the build is broken".into() }, "t3").unwrap();
        assert_eq!(updated_record(&back, &named, "t4"), None, "any rename ends the wait for a name");
        let same = updated_record(&prompted, &SessionEvent::Renamed { title: "the build is broken".into() }, "t2").unwrap();
        assert_eq!(updated_record(&same, &named, "t3"), None, "also one to the title it has");
    }

    #[test]
    fn a_running_sessions_record_keeps_the_users_name_over_the_models() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let recorder = Recorder::new(store.clone(), record(), 0);
        let named = SessionEvent::AutoNamed { title: "Fix the build".into(), replaces: "the build is broken".into() };
        recorder.record(&SessionEvent::UserPrompt { text: "the build is broken".into(), attachments: vec![], origin: None });
        recorder.record(&SessionEvent::Renamed { title: "Mine".into() });
        recorder.record(&named);
        assert_eq!(store.load_record(ID).unwrap().title.as_deref(), Some("Mine"));
        assert_eq!(store.read_events(ID).unwrap().last().unwrap().event, named, "the event loads back");
    }

    #[test]
    fn a_chosen_title_is_one_trimmed_line_of_limited_length() {
        assert_eq!(chosen_title("  Fix the build \t").unwrap(), "Fix the build");
        assert!(chosen_title("   ").is_err());
        assert!(chosen_title("one\ntwo").is_err());
        assert_eq!(chosen_title(&"é".repeat(TITLE_CHARS)).unwrap().chars().count(), TITLE_CHARS);
        assert!(chosen_title(&"a".repeat(TITLE_CHARS + 1)).is_err());
    }

    #[test]
    fn a_renamed_record_saves_and_loads() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let recorder = Recorder::new(store.clone(), record(), 0);
        recorder.record(&SessionEvent::Renamed { title: "Mine".into() });
        assert_eq!(store.load_record(ID).unwrap().title.as_deref(), Some("Mine"));
    }

    #[test]
    fn long_first_messages_make_short_titles() {
        assert_eq!(title_from("\n  hello  \nworld").as_deref(), Some("hello"));
        let long = title_from(&"a".repeat(200)).unwrap();
        assert_eq!(long.chars().count(), TITLE_CHARS + 1);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn a_message_with_no_text_leaves_the_title_for_a_later_message() {
        let image = SessionEvent::UserPrompt {
            text: " \n ".into(),
            attachments: vec![super::super::events::AttachedFile { name: "shot.png".into(), path: "/tmp/shot.png".into() }],
            origin: None,
        };
        let after_image = updated_record(&record(), &image, "now").unwrap();
        assert_eq!(after_image.title, None);
        let text = SessionEvent::UserPrompt { text: "Fix the build".into(), attachments: vec![], origin: None };
        assert_eq!(updated_record(&after_image, &text, "now").unwrap().title.as_deref(), Some("Fix the build"));
    }

    #[test]
    fn a_blank_saved_title_is_replaced_by_the_next_message() {
        let blank = SessionRecord { title: Some(String::new()), ..record() };
        let text = SessionEvent::UserPrompt { text: "Fix the build".into(), attachments: vec![], origin: None };
        assert_eq!(updated_record(&blank, &text, "now").unwrap().title.as_deref(), Some("Fix the build"));
    }

    #[test]
    fn a_damaged_record_is_skipped_and_the_others_still_list() {
        const OTHER: &str = "7b1c0f2e-9a4d-4c3e-8f21-5d6e7a8b9c0d";
        const NOT_UTF8: &str = "1f2e3d4c-5b6a-4987-8a7b-6c5d4e3f2a10";
        const DIRECTORY: &str = "2a3b4c5d-6e7f-4a8b-9c0d-1e2f3a4b5c6d";
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        store.save_record(&record()).unwrap();
        fs::write(dir.path().join(format!("{}.json", OTHER)), "{ not json").unwrap();
        fs::write(dir.path().join(format!("{}.json", NOT_UTF8)), [0xff_u8, 0xfe]).unwrap();
        fs::create_dir(dir.path().join(format!("{}.json", DIRECTORY))).unwrap();
        assert_eq!(store.list_records().unwrap().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec![ID]);
    }

    /// Reads like `fs::read_to_string`, except that the record `bad` fails
    /// with the error `fault` makes.
    fn reading_with_fault(bad: &'static str, fault: fn() -> std::io::Error) -> impl Fn(&Path) -> std::io::Result<String> {
        move |path: &Path| {
            if path.file_stem().and_then(|s| s.to_str()) == Some(bad) {
                Err(fault())
            } else {
                fs::read_to_string(path)
            }
        }
    }

    #[test]
    fn only_running_out_of_memory_fails_the_listing_and_every_other_error_skips_one_record() {
        use std::io::{Error, ErrorKind};
        assert_eq!(classify_read_fault(&Error::from(ErrorKind::OutOfMemory)), ReadFault::FailListing);
        assert_eq!(classify_read_fault(&Error::new(ErrorKind::InvalidData, "not UTF-8")), ReadFault::SkipFile);
        assert_eq!(classify_read_fault(&Error::from(ErrorKind::NotFound)), ReadFault::SkipFile);
        assert_eq!(classify_read_fault(&Error::from(ErrorKind::PermissionDenied)), ReadFault::SkipFile);
        assert_eq!(classify_read_fault(&Error::from(ErrorKind::IsADirectory)), ReadFault::SkipFile);
        assert_eq!(classify_read_fault(&Error::other("an error nobody classified")), ReadFault::SkipFile);
    }

    #[cfg(unix)]
    #[test]
    fn on_unix_only_descriptor_exhaustion_fails_the_listing() {
        use std::io::Error;
        assert_eq!(classify_read_fault(&Error::from_raw_os_error(libc::EMFILE)), ReadFault::FailListing);
        assert_eq!(classify_read_fault(&Error::from_raw_os_error(libc::ENFILE)), ReadFault::FailListing);
        // A bad disk block, a symlink loop, a missing or unreadable file, and
        // a code nobody classified all belong to one record.
        for code in [libc::EIO, libc::ELOOP, libc::ENOENT, libc::EACCES, libc::EISDIR, 9999] {
            assert_eq!(classify_read_fault(&Error::from_raw_os_error(code)), ReadFault::SkipFile, "errno {}", code);
        }
    }

    #[cfg(windows)]
    #[test]
    fn on_windows_only_too_many_open_files_fails_the_listing() {
        use std::io::Error;
        assert_eq!(classify_read_fault(&Error::from_raw_os_error(4)), ReadFault::FailListing);
        // A sharing or lock violation is one file that another program holds.
        assert_eq!(classify_read_fault(&Error::from_raw_os_error(32)), ReadFault::SkipFile);
        assert_eq!(classify_read_fault(&Error::from_raw_os_error(33)), ReadFault::SkipFile);
    }

    #[cfg(unix)]
    #[test]
    fn exhausted_descriptors_fail_the_listing_and_the_error_names_no_session_or_path() {
        const BAD: &str = "3c4d5e6f-7a8b-4c9d-8e0f-1a2b3c4d5e6f";
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        store.save_record(&record()).unwrap();
        fs::write(dir.path().join(format!("{}.json", BAD)), "{}").unwrap();
        let fault = || std::io::Error::from_raw_os_error(libc::EMFILE);
        let error = store.list_records_reading(reading_with_fault(BAD, fault)).unwrap_err();
        assert_eq!(error, format!("Could not read the saved sessions: {}", fault()));
        assert!(!error.contains(BAD), "the error names a session: {}", error);
        assert!(!error.contains(ID), "the error names a session: {}", error);
        assert!(!error.contains(&dir.path().display().to_string()), "the error names a path: {}", error);
    }

    #[test]
    fn an_io_error_on_one_record_skips_only_that_record() {
        const BAD: &str = "3c4d5e6f-7a8b-4c9d-8e0f-1a2b3c4d5e6f";
        const OTHER: &str = "7b1c0f2e-9a4d-4c3e-8f21-5d6e7a8b9c0d";
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        store.save_record(&record()).unwrap();
        store.save_record(&SessionRecord { id: OTHER.into(), ..record() }).unwrap();
        fs::write(dir.path().join(format!("{}.json", BAD)), "{}").unwrap();
        let mut ids: Vec<String> = store
            .list_records_reading(reading_with_fault(BAD, || std::io::Error::other("a bad disk block")))
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect();
        ids.sort();
        let mut expected = vec![ID.to_string(), OTHER.to_string()];
        expected.sort();
        assert_eq!(ids, expected);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_loop_skips_only_that_record() {
        const LOOP: &str = "3c4d5e6f-7a8b-4c9d-8e0f-1a2b3c4d5e6f";
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        store.save_record(&record()).unwrap();
        let link = dir.path().join(format!("{}.json", LOOP));
        std::os::unix::fs::symlink(&link, &link).unwrap();
        assert_eq!(store.list_records().unwrap().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec![ID]);
    }

    fn over_repositories() -> SessionRecord {
        let repository = |name: &str| SessionRepository {
            name: name.into(),
            folder: format!("/p/.automatic/worktrees/.sets/one/{name}"),
            branch: Some("session/one".into()),
            start_branch: Some("main".into()),
            other_branch: None,
            head_at_start: Some("abc".into()),
            dirty_at_start: None,
        };
        SessionRecord { repositories: vec![repository("crm"), repository("web")], ..record() }
    }

    #[test]
    fn a_record_without_repositories_is_saved_as_it_was_before() {
        let plain = record();
        let saved = serde_json::to_value(&plain).unwrap();
        assert!(saved.get("repositories").is_none());
        assert_eq!(serde_json::from_value::<SessionRecord>(saved).unwrap(), plain);
        assert!(!plain.runs_in_set());
        assert_eq!(plain.checkout_view(None).unwrap(), plain);
        assert!(plain.checkout_view(Some("crm")).is_err());
    }

    #[test]
    fn each_repository_of_a_record_is_seen_as_its_one_checkout() {
        let record = over_repositories();
        assert_eq!(serde_json::from_value::<SessionRecord>(serde_json::to_value(&record).unwrap()).unwrap(), record);
        let view = record.checkout_view(Some("web")).unwrap();
        assert_eq!(view.folder, "/p/.automatic/worktrees/.sets/one/web");
        assert_eq!(view.worktree_branch.as_deref(), Some("session/one"));
        assert_eq!(view.worktree_start_branch.as_deref(), Some("main"));
        assert_eq!(view.head_at_start.as_deref(), Some("abc"));
        assert!(view.repositories.is_empty());
        assert!(record.checkout_view(None).unwrap_err().contains("Choose one"));
        for bad in ["../web", "api", ""] {
            assert!(record.checkout_view(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn added_repositories_join_the_record_once() {
        let whole = over_repositories();
        let first = SessionRecord { repositories: whole.repositories[..1].to_vec(), ..whole.clone() };
        let event = SessionEvent::RepositoriesAdded { repositories: whole.repositories[1..].to_vec() };
        let next = updated_record(&first, &event, "t1").expect("changed");
        assert_eq!(next.repositories, whole.repositories);
        assert_eq!(updated_record(&next, &event, "t2").map(|r| r.repositories), None);
        let sent = serde_json::to_value(&event).unwrap();
        assert_eq!((&sent["type"], &sent["repositories"][0]["name"]), (&"repositoriesAdded".into(), &"web".into()));
    }

    #[test]
    fn an_event_about_one_repository_names_it() {
        let event = SessionEvent::CompleteMarked { complete: Some(true) };
        assert_eq!(event.clone().in_repository(None), event);
        let named = serde_json::to_value(event.in_repository(Some("crm"))).unwrap();
        assert_eq!(named["type"], "inRepository");
        assert_eq!(named["repository"], "crm");
        assert_eq!(named["event"]["type"], "completeMarked");
    }

    #[test]
    fn a_link_keeps_the_time_it_was_made() {
        let link = |task: &str| {
            let (tracker, account, key) = ("linear".into(), "a1".into(), "SHOP-142".into());
            Some(crate::core::tasks::TaskLink { tracker, account, task_id: task.into(), key })
        };
        let first = over_repositories().linked_to(link("t1"), "then");
        assert_eq!(first.task_linked_at.as_deref(), Some("then"));
        assert_eq!(first.linked_to(link("t1"), "now"), first, "the same link");
        assert_eq!(first.linked_to(link("t2"), "now").task_linked_at.as_deref(), Some("now"));
        assert_eq!(first.linked_to(None, "now").task_linked_at, None);
        // A record an older version saved has no time.
        let mut old = serde_json::to_value(&first).unwrap();
        old.as_object_mut().unwrap().remove("taskLinkedAt").expect("the field");
        let old: SessionRecord = serde_json::from_value(old).unwrap();
        assert_eq!((old.task_linked_at, old.task_link), (None, link("t1")));
    }

    #[test]
    fn an_event_of_a_later_version_is_skipped_and_keeps_its_number() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        store.append_event(ID, &SavedEvent { seq: 1, event: SessionEvent::TurnStarted }).unwrap();
        let path = store.transcript_path(ID).unwrap();
        let later = r#"{"seq":2,"event":{"type":"fromALaterVersion","id":"x"}}"#;
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("{text}{later}\n")).unwrap();
        assert_eq!(store.last_seq(ID).unwrap(), 2);
        let seen: Vec<_> = store.read_events(ID).unwrap().into_iter().map(|saved| saved.event).collect();
        assert_eq!(seen, [SessionEvent::TurnStarted]);
    }
}
