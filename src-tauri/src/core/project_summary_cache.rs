//! A cache of each registry entry's [`ProjectSummary`].
//!
//! Building a summary reads and parses the project's config and state files.
//! The full summary list is rebuilt by every group lookup, every drift check
//! and every read of a project in a group, so the Projects page used to parse
//! every project's files once per project it showed.
//!
//! A cached summary is reused only while its inputs are unchanged: the
//! registry entry's name and parsed contents, and the file stamps of the
//! folder's config files (normal and silent) and state file. Project writers
//! rewrite these files in place, so a stamp holds the change time as well as
//! the length and modification time. A summary is not cached while any of
//! its files changed within [`RACY_WINDOW`], because two writes inside one
//! timestamp tick (coarse on some Linux filesystems) can leave the same
//! stamp. Git guards its index the same way.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use super::project_registry::RegistryEntry;
use super::*;

/// How recent a file change must be for its summary to stay uncached.
const RACY_WINDOW: Duration = Duration::from_secs(2);

/// What a file looked like when a summary was built from it. `None` means
/// the file did not exist.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: SystemTime,
    /// Change time in nanoseconds, on Unix. Every write and rename sets it,
    /// and unlike the modification time it cannot be set back by a tool.
    changed: Option<i128>,
    inode: Option<u64>,
}

impl FileStamp {
    /// The stamp of `path`, following links as the readers do. `Ok(None)`
    /// when nothing is there. `Err` when the file cannot be inspected, which
    /// leaves the summary uncached.
    fn of(path: &Path) -> Result<Option<Self>, ()> {
        match fs::metadata(path) {
            Ok(meta) => Ok(Some(Self {
                len: meta.len(),
                modified: meta.modified().map_err(|_| ())?,
                changed: change_time(&meta),
                inode: inode(&meta),
            })),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(()),
        }
    }

    /// The latest time this stamp records.
    fn latest(&self) -> SystemTime {
        let changed = self
            .changed
            .and_then(|ns| u64::try_from(ns).ok())
            .map(|ns| SystemTime::UNIX_EPOCH + Duration::from_nanos(ns));
        changed.map_or(self.modified, |c| c.max(self.modified))
    }
}

#[cfg(unix)]
fn change_time(meta: &fs::Metadata) -> Option<i128> {
    use std::os::unix::fs::MetadataExt;
    Some(i128::from(meta.ctime()) * 1_000_000_000 + i128::from(meta.ctime_nsec()))
}

#[cfg(not(unix))]
fn change_time(_meta: &fs::Metadata) -> Option<i128> {
    None
}

#[cfg(unix)]
fn inode(meta: &fs::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(meta.ino())
}

#[cfg(not(unix))]
fn inode(_meta: &fs::Metadata) -> Option<u64> {
    None
}

/// Everything [`project_summary`] reads for one registry entry.
#[derive(Debug, Clone, PartialEq)]
struct SummaryInputs {
    name: String,
    contents: Result<serde_json::Value, String>,
    files: Vec<Option<FileStamp>>,
}

impl SummaryInputs {
    /// The inputs of `entry` as they are now. `None` when a file cannot be
    /// inspected, so the summary is built fresh and not cached.
    fn of(entry: &RegistryEntry) -> Option<Self> {
        let directory = entry.directory().ok().flatten().unwrap_or_default();
        let files = if directory.is_empty() {
            Vec::new()
        } else {
            summary_source_paths(&directory)
                .iter()
                .map(|path| FileStamp::of(path))
                .collect::<Result<Vec<_>, ()>>()
                .ok()?
        };
        Some(Self {
            name: entry.name.clone(),
            contents: entry.contents.clone(),
            files,
        })
    }

    /// True when no file changed within `window` of `now`.
    fn settled(&self, now: SystemTime, window: Duration) -> bool {
        let cutoff = now.checked_sub(window).unwrap_or(SystemTime::UNIX_EPOCH);
        self.files.iter().flatten().all(|stamp| stamp.latest() < cutoff)
    }
}

struct CachedSummary {
    inputs: SummaryInputs,
    summary: ProjectSummary,
}

/// Cached summaries keyed by registry file path. Paths from every projects
/// directory share the map, so test homes never see each other's entries.
static CACHE: Mutex<Option<HashMap<PathBuf, CachedSummary>>> = Mutex::new(None);

/// [`project_summary`] for every entry in `entries`, reusing each cached
/// summary whose inputs are unchanged. Drops cached summaries for entries in
/// `projects_dir` that are no longer registered.
pub(crate) fn cached_project_summaries(
    projects_dir: &Path,
    entries: &[RegistryEntry],
) -> Vec<ProjectSummary> {
    cached_project_summaries_with(projects_dir, entries, SystemTime::now(), RACY_WINDOW)
}

fn cached_project_summaries_with(
    projects_dir: &Path,
    entries: &[RegistryEntry],
    now: SystemTime,
    window: Duration,
) -> Vec<ProjectSummary> {
    let inputs: Vec<Option<SummaryInputs>> = entries.iter().map(SummaryInputs::of).collect();

    // Look up hits, then build misses without holding the lock: a miss reads
    // project files, and other commands may want the cache meanwhile.
    let hits: Vec<Option<ProjectSummary>> = {
        let guard = CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        entries
            .iter()
            .zip(&inputs)
            .map(|(entry, inputs)| {
                let cached = guard.as_ref()?.get(&entry.path)?;
                (Some(&cached.inputs) == inputs.as_ref()).then(|| cached.summary.clone())
            })
            .collect()
    };

    let mut fresh: Vec<(PathBuf, CachedSummary)> = Vec::new();
    let summaries = entries
        .iter()
        .zip(inputs)
        .zip(hits)
        .map(|((entry, inputs), hit)| {
            if let Some(summary) = hit {
                return summary;
            }
            let summary = project_summary(entry);
            if let Some(inputs) = inputs.filter(|i| i.settled(now, window)) {
                fresh.push((
                    entry.path.clone(),
                    CachedSummary {
                        inputs,
                        summary: summary.clone(),
                    },
                ));
            }
            summary
        })
        .collect();

    let mut guard = CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let cache = guard.get_or_insert_with(HashMap::new);
    cache.retain(|path, _| {
        path.parent() != Some(projects_dir) || entries.iter().any(|e| &e.path == path)
    });
    cache.extend(fresh);
    summaries
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    /// Write a registry pointer, keyed `key`, for project `name` at `directory`.
    fn pointer(projects_dir: &Path, key: &str, name: &str, directory: &Path) {
        fs::create_dir_all(projects_dir).unwrap();
        let body = serde_json::json!({
            "name": name,
            "local_key": key,
            "directory": directory.to_string_lossy(),
        });
        fs::write(projects_dir.join(format!("{key}.json")), body.to_string()).unwrap();
    }

    fn write_config(directory: &Path, id: &str) {
        fs::create_dir_all(directory).unwrap();
        let body = serde_json::json!({ "name": "alpha", "id": id });
        fs::write(directory.join(CONFIG_FILE_NAME), body.to_string()).unwrap();
    }

    /// Summaries as the cache returns them, with every file treated as
    /// settled so the cache is used.
    fn load(projects_dir: &Path) -> Vec<ProjectSummary> {
        let entries = scan_registry_in(projects_dir).unwrap();
        cached_project_summaries_with(projects_dir, &entries, SystemTime::now(), Duration::ZERO)
    }

    fn is_cached(path: &Path) -> bool {
        CACHE
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|cache| cache.contains_key(path))
    }

    #[test]
    fn a_changed_config_id_is_read_again() {
        let tmp = tempdir().unwrap();
        let projects_dir = tmp.path().join("projects");
        let folder = tmp.path().join("alpha");
        write_config(&folder, "id-one");
        pointer(&projects_dir, "key-a", "alpha", &folder);

        assert_eq!(load(&projects_dir)[0].id, "id-one");
        assert!(is_cached(&projects_dir.join("key-a.json")));

        // A different length, so the stamp differs even where timestamps
        // are coarse.
        write_config(&folder, "id-number-two");
        assert_eq!(load(&projects_dir)[0].id, "id-number-two");
    }

    #[test]
    fn a_changed_pointer_is_read_again() {
        let tmp = tempdir().unwrap();
        let projects_dir = tmp.path().join("projects");
        let folder = tmp.path().join("alpha");
        write_config(&folder, "id-one");
        pointer(&projects_dir, "key-a", "alpha", &folder);
        assert_eq!(load(&projects_dir)[0].name, "alpha");

        pointer(&projects_dir, "key-a", "renamed", &folder);
        assert_eq!(load(&projects_dir)[0].name, "renamed");
    }

    #[test]
    fn a_created_state_file_is_read_again() {
        let tmp = tempdir().unwrap();
        let projects_dir = tmp.path().join("projects");
        let folder = tmp.path().join("alpha");
        fs::create_dir_all(&folder).unwrap();
        // The pointer has no key, so the state file supplies it.
        fs::create_dir_all(&projects_dir).unwrap();
        let body = serde_json::json!({ "name": "alpha", "directory": folder.to_string_lossy() });
        fs::write(projects_dir.join("alpha.json"), body.to_string()).unwrap();
        assert_eq!(load(&projects_dir)[0].local_key, "");

        fs::create_dir_all(folder.join(".automatic")).unwrap();
        fs::write(
            folder.join(".automatic").join("project.json"),
            serde_json::json!({ "local_key": "key-from-state" }).to_string(),
        )
        .unwrap();
        assert_eq!(load(&projects_dir)[0].local_key, "key-from-state");
    }

    #[test]
    fn removed_entries_leave_the_cache() {
        let tmp = tempdir().unwrap();
        let projects_dir = tmp.path().join("projects");
        let folder = tmp.path().join("alpha");
        write_config(&folder, "id-one");
        pointer(&projects_dir, "key-a", "alpha", &folder);
        pointer(&projects_dir, "key-b", "beta", &folder);
        assert_eq!(load(&projects_dir).len(), 2);

        fs::remove_file(projects_dir.join("key-b.json")).unwrap();
        assert_eq!(load(&projects_dir).len(), 1);
        assert!(!is_cached(&projects_dir.join("key-b.json")));
        assert!(is_cached(&projects_dir.join("key-a.json")));
    }

    #[test]
    fn recently_changed_files_are_not_cached() {
        let tmp = tempdir().unwrap();
        let projects_dir = tmp.path().join("projects");
        let folder = tmp.path().join("alpha");
        write_config(&folder, "id-one");
        pointer(&projects_dir, "key-a", "alpha", &folder);

        let entries = scan_registry_in(&projects_dir).unwrap();
        let summaries = cached_project_summaries(&projects_dir, &entries);
        assert_eq!(summaries[0].id, "id-one");
        assert!(!is_cached(&projects_dir.join("key-a.json")));
    }
}
