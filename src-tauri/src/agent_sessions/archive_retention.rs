//! Deletes archived sessions the user has not used for a period they chose.
//!
//! Off unless the user picks a period in Settings > Workspace. A deleted
//! session cannot be brought back, so every rule here keeps a session it is
//! not sure about: one whose age cannot be read, one that still has a
//! worktree, one linked to a session that is not archived, and one an
//! orchestrator still counts as work in flight.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;

use crate::agent_sessions::attachments;
use crate::agent_sessions::next_step;
use crate::agent_sessions::transcript::{SessionRecord, TranscriptStore};
use crate::orchestrators::ledger::LedgerStore;
use crate::orchestrators::record::OrchestratorStore;

/// How many sessions are deleted before every rule is checked again.
const DELETE_BATCH: usize = 25;

/// What a clean-up would delete now, for the user to confirm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetentionPreview {
    pub sessions: usize,
    /// The size of their transcripts and attachments, in bytes.
    pub bytes: u64,
}

/// The files a clean-up reads and deletes.
#[derive(Debug, Clone)]
pub struct ArchiveFiles {
    pub transcripts: TranscriptStore,
    pub attachments: PathBuf,
    pub orchestrators: OrchestratorStore,
}

impl ArchiveFiles {
    pub fn default_location() -> Result<Self, String> {
        Ok(Self {
            transcripts: TranscriptStore::default_location()?,
            attachments: attachments::default_root()?,
            orchestrators: OrchestratorStore::default_location()?,
        })
    }

    /// The sessions a clean-up with a limit of `days` would delete at `now`,
    /// and their size. Deletes nothing. Blocks.
    pub fn preview(&self, days: u32, now: DateTime<Utc>, in_use: impl Fn(&str) -> bool) -> Result<RetentionPreview, String> {
        let mut preview = RetentionPreview::default();
        for id in self.due(days, now, in_use, None)? {
            preview.sessions += 1;
            preview.bytes += self.transcripts.size(&id) + folder_size(&attachments::session_dir(&self.attachments, &id)?);
        }
        Ok(preview)
    }

    /// Delete the archived sessions unused for `days` at `now`: attachments,
    /// transcript, then record. Every rule is checked again for each batch,
    /// because the user may have unarchived a linked session meanwhile. Right
    /// before a session goes, whether it is archived, unused and not in use
    /// is checked once more under the record lock. One that fails is logged
    /// and stays listed, so the next clean-up tries it again. Returns how
    /// many were deleted. Blocks.
    pub fn delete_due(&self, days: u32, now: DateTime<Utc>, in_use: impl Fn(&str) -> bool) -> Result<usize, String> {
        let mut deleted = 0;
        for batch in self.due(days, now, &in_use, None)?.chunks(DELETE_BATCH) {
            let still_due = self.due(days, now, &in_use, Some(batch))?;
            for id in batch.iter().filter(|id| still_due.contains(id)) {
                match self.delete_if(id, |record| !in_use(id) && self.is_expired(record, days, now)) {
                    Ok(true) => deleted += 1,
                    Ok(false) => {}
                    Err(e) => eprintln!("[automatic] could not delete archived agent session {}: {}", id, e),
                }
            }
        }
        Ok(deleted)
    }

    /// Delete session `id`, which the user chose, unless it is no longer
    /// archived or is in use. Returns whether it was deleted. Blocks.
    pub fn delete_archived(&self, id: &str, in_use: impl Fn(&str) -> bool) -> Result<bool, String> {
        self.delete_if(id, |record| record.archived && !in_use(id))
    }

    /// Delete session `id` and its attachments when its saved record passes `due`.
    fn delete_if(&self, id: &str, due: impl FnOnce(&SessionRecord) -> bool) -> Result<bool, String> {
        self.transcripts.delete_if(id, due, || attachments::remove_session(&self.attachments, id))
    }

    /// The ids of the sessions to delete, of those in `only` when given.
    fn due(
        &self,
        days: u32,
        now: DateTime<Utc>,
        in_use: impl Fn(&str) -> bool,
        only: Option<&[String]>,
    ) -> Result<Vec<String>, String> {
        let records = self.transcripts.list_records()?;
        let linked = linked_to_open(&records);
        let in_flight = self.work_in_flight(&records);
        Ok(records
            .iter()
            .filter(|r| only.is_none_or(|only| only.contains(&r.id)))
            .filter(|r| !in_use(&r.id) && !linked.contains(r.id.as_str()) && !in_flight.contains(&r.id))
            .filter(|r| self.is_expired(r, days, now) && !self.may_have_worktree(r))
            .map(|r| r.id.clone())
            .collect())
    }

    /// Whether `record` is archived and was last used more than `days` ago.
    fn is_expired(&self, record: &SessionRecord, days: u32, now: DateTime<Utc>) -> bool {
        if !record.archived || record.live || record.orchestrator_run.is_some() {
            return false;
        }
        match self.last_used(record) {
            Ok(last_used) => now - last_used > Duration::days(i64::from(days)),
            Err(e) => {
                eprintln!("[automatic] keeping an archived agent session: {}", e);
                false
            }
        }
    }

    /// When `record`'s session was last used: the user's last message, or
    /// when its files last changed, whichever is later. Archiving changes
    /// them, so an old session archived today gets the whole period from today.
    fn last_used(&self, record: &SessionRecord) -> Result<DateTime<Utc>, String> {
        let messaged = DateTime::parse_from_rfc3339(&record.updated_at)
            .map_err(|e| format!("The session {} has no readable date: {}", record.id, e))?
            .to_utc();
        Ok(self.transcripts.last_written(&record.id)?.map_or(messaged, |written| written.max(messaged)))
    }

    /// Whether the session's work may still sit in a worktree: one Automatic
    /// made that it ran in, or one its agent made. The chat is what says
    /// where such work came from. True as well when that cannot be told,
    /// such as while the project is on a drive that is not connected. The
    /// exception is a record saved before `worktrees_at_start` existed: which
    /// worktrees its agent made is not known, and none is looked for.
    fn may_have_worktree(&self, record: &SessionRecord) -> bool {
        if record.repositories.iter().any(|r| r.branch.is_some() && !is_gone(Path::new(&r.folder))) {
            return true;
        }
        let folder = Path::new(&record.folder);
        // A review runs in its author's worktree, with no branch of its own.
        if record.worktree_branch.is_some() || main_folder(folder) != folder {
            return !is_gone(folder);
        }
        if !folder.is_dir() || !can_list_worktrees(folder) {
            return true;
        }
        let made = next_step::new_worktrees_of(record, folder).and_then(|found| Ok((found, self.last_used(record)?)));
        match made {
            // One made after the session was last used is not its agent's.
            Ok((found, last_used)) => found.iter().any(|worktree| {
                let created = std::fs::metadata(worktree).and_then(|found| found.created());
                created.map_or(true, |created| DateTime::<Utc>::from(created) <= last_used)
            }),
            Err(e) => {
                eprintln!("[automatic] keeping archived agent session {}: {}", record.id, e);
                true
            }
        }
    }

    /// The workers whose orchestrator still counts their work as unfinished
    /// or waits on the user about them. An orchestrator finds out that such a
    /// worker is archived from its record. Without the record it would take
    /// the work as started, and never start it again. When a ledger cannot be
    /// read, all of that orchestrator's workers are kept.
    fn work_in_flight(&self, records: &[SessionRecord]) -> HashSet<String> {
        let mut workers: HashMap<&str, Vec<&str>> = HashMap::new();
        for record in records {
            if let Some(orchestrator) = record.orchestrator_id.as_deref() {
                workers.entry(orchestrator).or_default().push(&record.id);
            }
        }
        let ledgers = LedgerStore::new(self.orchestrators.clone());
        let mut kept = HashSet::new();
        for (orchestrator, ids) in workers {
            // A deleted orchestrator starts no work.
            if !self.orchestrators.exists(orchestrator) {
                continue;
            }
            match ledgers.read(orchestrator) {
                Ok(ledger) => {
                    kept.extend(ledger.work.into_iter().filter(|w| !w.stage.finished()).map(|w| w.session_id));
                    kept.extend(ledger.approvals.into_iter().filter_map(|a| a.session_id));
                }
                Err(e) => {
                    eprintln!("[automatic] keeping the archived sessions of an orchestrator: {}", e);
                    kept.extend(ids.into_iter().map(str::to_string));
                }
            }
        }
        kept
    }
}

/// The ids of sessions linked to one that is not archived: the author of
/// work it reviews, a review of its work, or either side of a session
/// request. Pure.
fn linked_to_open(records: &[SessionRecord]) -> HashSet<&str> {
    let open: HashSet<&str> = records.iter().filter(|r| !r.archived).map(|r| r.id.as_str()).collect();
    let mut linked = HashSet::new();
    for record in records {
        for other in [record.reviews.as_deref(), record.requested_by.as_deref()].into_iter().flatten() {
            if open.contains(other) {
                linked.insert(record.id.as_str());
            }
            if open.contains(record.id.as_str()) {
                linked.insert(other);
            }
        }
    }
    linked
}

/// The project folder that holds session worktree `folder`, or `folder`
/// itself when it is not in the folder Automatic makes them in.
fn main_folder(folder: &Path) -> &Path {
    let worktrees = Path::new(crate::core::SESSION_WORKTREE_DIR);
    folder
        .ancestors()
        .skip(1)
        .find(|parent| parent.ends_with(worktrees))
        .and_then(|parent| parent.ancestors().nth(worktrees.components().count()))
        .unwrap_or(folder)
}

/// Whether git's list of the worktrees of the main checkout `folder` can be
/// read. True when it has none, or is not a main checkout.
fn can_list_worktrees(folder: &Path) -> bool {
    let git = folder.join(".git");
    if !git.is_dir() {
        return true;
    }
    match std::fs::read_dir(git.join("worktrees")) {
        Ok(_) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Whether worktree `folder` was removed. False when its project folder is
/// not there either: the drive may only be disconnected.
fn is_gone(folder: &Path) -> bool {
    let missing = matches!(folder.try_exists(), Ok(false)) || crate::sync::holds_only_ds_store(folder);
    let main = main_folder(folder);
    let project = if main == folder { folder.parent().unwrap_or(folder) } else { main };
    missing && project.is_dir()
}

/// The size of the files in `folder`, in bytes. Attachments sit directly in
/// their session's folder or one level down. A file that cannot be read
/// counts as 0, since the size is only shown to the user. Links are not
/// followed.
fn folder_size(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else { return 0 };
    entries
        .filter_map(Result::ok)
        .map(|entry| match entry.metadata() {
            Ok(found) if found.is_dir() => folder_size(&entry.path()),
            Ok(found) => found.len(),
            Err(_) => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_sessions::choice::ModelChoice;
    use crate::agent_sessions::mode::PermissionMode;
    use crate::agent_sessions::transcript::SessionRepository;
    use crate::agent_sessions::AgentKind;
    use std::fs;
    use std::time::SystemTime;

    const OLD: &str = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";
    const OTHER: &str = "7b1c0f2e-9a4d-4c3e-8f21-5d6e7a8b9c0d";
    const ORCHESTRATOR: &str = "2f6a9d1c-3b8e-4f70-a2c5-8e1d4b7f6a90";

    fn files(dir: &tempfile::TempDir) -> ArchiveFiles {
        ArchiveFiles {
            transcripts: TranscriptStore::at(dir.path().join("transcripts")),
            attachments: dir.path().join("attachments"),
            orchestrators: OrchestratorStore::at(dir.path().join("orchestrators")),
        }
    }

    fn archived(id: &str) -> SessionRecord {
        // A folder that exists and is no session worktree, unlike this repository in one.
        let folder = std::env::temp_dir();
        let mut record =
            SessionRecord::new(id, AgentKind::Claude, "app", folder.to_str().unwrap(), &ModelChoice::default(), PermissionMode::Ask, "2026-01-01T00:00:00Z");
        record.archived = true;
        record
    }

    /// Save `record` with a transcript and an attachment, last written `days_ago`.
    fn save(files: &ArchiveFiles, record: &SessionRecord, days_ago: u64) {
        files.transcripts.save_record(record).unwrap();
        let transcript = files.transcripts.transcript_path(&record.id).unwrap();
        fs::write(&transcript, "12345").unwrap();
        let written = SystemTime::now() - std::time::Duration::from_secs(days_ago * 24 * 60 * 60 + 60);
        for path in [transcript, files.transcripts.record_path(&record.id).unwrap()] {
            fs::File::options().write(true).open(path).unwrap().set_modified(written).unwrap();
        }
        let folder = files.attachments.join(&record.id);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.txt"), "123").unwrap();
    }

    fn delete(files: &ArchiveFiles, days: u32) -> usize {
        files.delete_due(days, Utc::now(), |_| false).unwrap()
    }

    fn is_saved(files: &ArchiveFiles, id: &str) -> bool {
        files.transcripts.find_record(id).unwrap().is_some()
    }

    #[test]
    fn an_expired_session_goes_with_its_transcript_and_attachments() {
        let dir = tempfile::tempdir().unwrap();
        let files = files(&dir);
        save(&files, &archived(OLD), 30);
        save(&files, &archived(OTHER), 29);

        let preview = files.preview(30, Utc::now(), |_| false).unwrap();
        let record_size = fs::metadata(files.transcripts.record_path(OLD).unwrap()).unwrap().len();
        assert_eq!(preview, RetentionPreview { sessions: 1, bytes: record_size + 5 + 3 });
        assert!(is_saved(&files, OLD), "a preview deletes nothing");

        assert_eq!(delete(&files, 30), 1);
        assert!(!is_saved(&files, OLD));
        assert!(!files.transcripts.transcript_path(OLD).unwrap().exists());
        assert!(!files.attachments.join(OLD).exists());
        assert!(is_saved(&files, OTHER));
        assert!(files.attachments.join(OTHER).exists());
        assert_eq!(delete(&files, 30), 0);
    }

    #[test]
    fn an_old_session_archived_today_gets_the_whole_period() {
        let dir = tempfile::tempdir().unwrap();
        let files = files(&dir);
        save(&files, &archived(OLD), 0);
        assert_eq!(delete(&files, 14), 0);
    }

    #[test]
    fn sessions_still_in_use_or_of_unknown_age_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let files = files(&dir);
        for keep in [
            SessionRecord { archived: false, ..archived(OLD) },
            SessionRecord { live: true, ..archived(OLD) },
            SessionRecord { orchestrator_run: Some(ORCHESTRATOR.into()), ..archived(OLD) },
            SessionRecord { updated_at: "t0".into(), ..archived(OLD) },
        ] {
            save(&files, &keep, 90);
            assert_eq!(delete(&files, 14), 0, "{:?}", keep);
        }
        save(&files, &archived(OLD), 90);
        assert_eq!(files.delete_due(14, Utc::now(), |id| id == OLD).unwrap(), 0, "it is running");
        assert!(is_saved(&files, OLD));
    }

    #[test]
    fn either_file_or_a_late_message_starts_the_period_again() {
        let dir = tempfile::tempdir().unwrap();
        let files = files(&dir);
        save(&files, &SessionRecord { updated_at: Utc::now().to_rfc3339(), ..archived(OLD) }, 90);
        assert_eq!(delete(&files, 14), 0, "a recent message");

        save(&files, &archived(OLD), 90);
        // The archive was saved, but its event did not reach the transcript.
        files.transcripts.save_record(&archived(OLD)).unwrap();
        assert_eq!(delete(&files, 14), 0, "a record saved just now");
    }

    #[test]
    fn a_session_picked_up_after_the_check_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let files = files(&dir);
        save(&files, &archived(OLD), 90);
        // In use from the check under the lock on: the two listings pass.
        let asked = std::cell::Cell::new(0);
        let in_use = |_: &str| {
            asked.set(asked.get() + 1);
            asked.get() > 2
        };
        assert_eq!(files.delete_due(14, Utc::now(), in_use).unwrap(), 0);
        assert_eq!(asked.get(), 3);
        assert!(is_saved(&files, OLD));
        assert!(files.attachments.join(OLD).exists());
    }

    #[test]
    fn a_chosen_session_is_deleted_only_while_archived_and_not_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let files = files(&dir);
        save(&files, &SessionRecord { archived: false, ..archived(OLD) }, 0);
        assert!(!files.delete_archived(OLD, |_| false).unwrap());
        save(&files, &archived(OLD), 0);
        assert!(!files.delete_archived(OLD, |_| true).unwrap());
        assert!(is_saved(&files, OLD));
        assert!(files.delete_archived(OLD, |_| false).unwrap());
        assert!(!is_saved(&files, OLD));
        assert!(!files.attachments.join(OLD).exists());
        assert!(!files.delete_archived(OLD, |_| false).unwrap(), "already gone");
    }

    #[test]
    fn a_session_whose_worktree_may_be_on_disk_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        let worktree = project.join(crate::core::SESSION_WORKTREE_DIR).join("session-x");
        let folder = worktree.to_string_lossy().into_owned();
        let own = SessionRecord { worktree_branch: Some("session/x".into()), folder: folder.clone(), ..archived(OLD) };
        let review = SessionRecord { folder: folder.clone(), ..archived(OLD) };
        let set = SessionRecord {
            repositories: vec![SessionRepository {
                name: "api".into(),
                folder,
                branch: Some("session/x".into()),
                start_branch: None,
                other_branch: None,
                head_at_start: None,
                dirty_at_start: None,
            }],
            ..archived(OLD)
        };
        for record in [own, review, set] {
            let files = files(&dir);
            save(&files, &record, 90);
            fs::create_dir_all(&worktree).unwrap();
            assert_eq!(delete(&files, 14), 0, "the worktree is there");
            fs::remove_dir_all(&project).unwrap();
            assert_eq!(delete(&files, 14), 0, "the whole project is out of reach");
            fs::create_dir_all(&project).unwrap();
            assert_eq!(delete(&files, 14), 1, "only the worktree is gone");
        }
    }

    #[test]
    fn a_session_in_a_project_folder_out_of_reach_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let files = files(&dir);
        let folder = dir.path().join("unplugged").to_string_lossy().into_owned();
        save(&files, &SessionRecord { folder, ..archived(OLD) }, 90);
        assert_eq!(delete(&files, 14), 0);
    }

    #[test]
    fn a_session_is_kept_when_the_worktrees_cannot_be_listed() {
        let dir = tempfile::tempdir().unwrap();
        let files = files(&dir);
        let project = dir.path().join("project");
        fs::create_dir_all(project.join(".git")).unwrap();
        // A file where the folder belongs, so reading it fails.
        fs::write(project.join(".git/worktrees"), "x").unwrap();
        save(&files, &SessionRecord { folder: project.to_string_lossy().into_owned(), ..archived(OLD) }, 90);
        assert_eq!(delete(&files, 14), 0);
        fs::remove_file(project.join(".git/worktrees")).unwrap();
        assert_eq!(delete(&files, 14), 1);
    }

    #[test]
    fn a_session_whose_agent_made_a_worktree_is_kept_until_it_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let files = files(&dir);
        let project = dir.path().join("project");
        let worktree = dir.path().join("agent-made");
        fs::create_dir_all(&project).unwrap();
        let git = |args: &[&str]| {
            let done = std::process::Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
                .args(args)
                .current_dir(&project)
                .output()
                .unwrap();
            assert!(done.status.success(), "{:?}", done);
        };
        git(&["init", "-q"]);
        git(&["commit", "-q", "--allow-empty", "-m", "init"]);
        git(&["worktree", "add", "-q", worktree.to_str().unwrap()]);
        let record = SessionRecord {
            folder: project.to_string_lossy().into_owned(),
            worktrees_at_start: Some(Vec::new()),
            ..archived(OLD)
        };
        // Judged 90 days from now: the worktree was made while the session ran.
        let later = Utc::now() + Duration::days(90);
        save(&files, &SessionRecord { updated_at: (Utc::now() + Duration::minutes(1)).to_rfc3339(), ..record.clone() }, 0);
        assert_eq!(files.delete_due(14, later, |_| false).unwrap(), 0);

        // Last used 90 days before the worktree was made, so it is not its agent's.
        save(&files, &record, 90);
        assert_eq!(delete(&files, 14), 1);
    }

    #[test]
    fn a_session_linked_to_an_open_one_is_kept_from_either_side() {
        let link = |reviews: bool, from: SessionRecord, to: &str| match reviews {
            true => SessionRecord { reviews: Some(to.into()), ..from },
            false => SessionRecord { requested_by: Some(to.into()), ..from },
        };
        for reviews in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let files = files(&dir);
            let open = SessionRecord { archived: false, ..archived(OTHER) };
            save(&files, &link(reviews, archived(OLD), OTHER), 90);
            save(&files, &open, 90);
            assert_eq!(delete(&files, 14), 0);

            save(&files, &archived(OLD), 90);
            save(&files, &link(reviews, open, OLD), 90);
            assert_eq!(delete(&files, 14), 0);

            save(&files, &archived(OTHER), 90);
            assert_eq!(delete(&files, 14), 2, "nothing open is linked any more");
        }
    }

    #[test]
    fn a_worker_is_kept_while_its_orchestrator_counts_it_unfinished() {
        let dir = tempfile::tempdir().unwrap();
        let files = files(&dir);
        save(&files, &SessionRecord { orchestrator_id: Some(ORCHESTRATOR.into()), ..archived(OLD) }, 90);
        let folder = dir.path().join("orchestrators").join(ORCHESTRATOR);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("orchestrator.json"), "{}").unwrap();

        fs::write(folder.join("ledger.json"), "damaged").unwrap();
        assert_eq!(delete(&files, 14), 0, "an unreadable ledger keeps its workers");

        let ledger = |stage: &str| {
            let item = serde_json::json!({
                "sessionId": OLD, "project": "app", "title": "Work", "stage": stage,
                "startedAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z",
            });
            let mut ledger = serde_json::to_value(crate::orchestrators::ledger::Ledger::default()).unwrap();
            ledger["work"] = serde_json::json!([item]);
            fs::write(folder.join("ledger.json"), ledger.to_string()).unwrap();
        };
        ledger("working");
        assert_eq!(delete(&files, 14), 0);
        ledger("done");
        let path = folder.join("ledger.json");
        let mut asking: crate::orchestrators::ledger::Ledger = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let done = asking.clone();
        asking.upsert_approval("key", "Needs you", None, Some(OLD), &[], "2026-01-01T00:00:00Z");
        fs::write(&path, serde_json::to_string(&asking).unwrap()).unwrap();
        assert_eq!(delete(&files, 14), 0, "it waits on the user about the worker");
        fs::write(&path, serde_json::to_string(&done).unwrap()).unwrap();
        assert_eq!(delete(&files, 14), 1);
    }
}
