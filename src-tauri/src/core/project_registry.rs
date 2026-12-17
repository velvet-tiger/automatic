//! Project registry resolver: maps a project name to its registry file.
//!
//! Stage 3a of the project identity plan
//! (`automatic-meta/general/plans/projects/project-identity.md`). Registry
//! files live in `~/.automatic/projects/`. Two layouts exist side by side
//! until the startup migration has renamed every file:
//!
//! - **Keyed:** `<local_key>.json`. The entry's `name` field is the name.
//! - **Legacy:** `<name>.json`. The file stem is the name, as it always was.
//!   A legacy pointer's `name` field can disagree with its stem, and callers
//!   have only ever seen the stem, so the stem wins. The migration writes the
//!   stem into the `name` field before it renames the file.
//!
//! An entry counts as keyed only when its `local_key` field equals its stem.
//! An entry whose JSON cannot be read or parsed is named by its stem, so a
//! damaged legacy file still resolves as it did before. A damaged keyed file
//! therefore shows up under its key until it is repaired.
//!
//! Names compare case-insensitively (Unicode lowercase), matching the Add
//! Project wizard and the default macOS filesystem. Two projects may share a
//! name (stage 6), so a name that matches several entries is ambiguous: the
//! lookup is an error listing each candidate's folder and `local_key`, and
//! the resolver never guesses between them. A `local_key` is always unique.
//!
//! Cost: every lookup reads and parses every registry file. Entries are
//! small and a user has tens of projects, not thousands.
//!
//! **Identifiers (stage 3b, step 1).** Commands accept a project
//! *identifier*: a `local_key` or a name. [`resolve_entry_index`] tries the
//! `local_key` first, as an exact match against each entry's pointer field
//! (a keyed entry's stem is its `local_key`, and a legacy entry may already
//! carry one). Only then does it fall back to the case-insensitive name
//! lookup. A string that is one project's `local_key` and another project's
//! name therefore resolves to the key's project. Keys are UUID v4 strings,
//! so this does not collide with human-chosen names in practice.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::paths::{get_projects_dir, is_valid_name};

/// One registry file and the project name it holds.
#[derive(Debug)]
pub(crate) struct RegistryEntry {
    pub name: String,
    pub path: PathBuf,
    /// True when the file is named by the entry's `local_key`.
    pub keyed: bool,
    /// The parsed file, or why it could not be read or parsed.
    pub contents: Result<serde_json::Value, String>,
}

impl RegistryEntry {
    /// The `local_key` the entry's file carries, if any. `None` for an
    /// entry that could not be parsed or has no key yet.
    pub fn local_key(&self) -> Option<&str> {
        self.string_field("local_key")
    }

    /// Whether this machine treats the entry's project as read-only. An
    /// entry that could not be parsed reports `false`; callers that write
    /// re-read it through [`super::ensure_project_writable`].
    pub fn local_read_only(&self) -> bool {
        self.contents
            .as_ref()
            .ok()
            .and_then(|v| v.get("local_read_only"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    /// Whether this machine has archived the entry's project. An entry that
    /// could not be parsed reports `false`; sync re-reads it through
    /// [`super::ensure_project_syncable`].
    pub fn local_archived(&self) -> bool {
        self.contents
            .as_ref()
            .ok()
            .is_some_and(super::pointer_is_archived)
    }

    /// Whether the entry's project waits for the user to keep it. An entry
    /// that could not be parsed reports `false`, and reads as nothing anyway.
    pub fn awaiting_confirmation(&self) -> bool {
        self.contents
            .as_ref()
            .ok()
            .and_then(|v| v.get("local_awaiting_confirmation"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    /// The `id` cached in the entry's file, if any.
    pub fn cached_id(&self) -> Option<&str> {
        self.string_field("id")
    }

    fn string_field(&self, key: &str) -> Option<&str> {
        self.contents
            .as_ref()
            .ok()
            .and_then(|v| string_field(v, key))
            .filter(|s| !s.is_empty())
    }

    /// The entry as an ambiguity-error candidate: its name, folder and
    /// cached keys, without reading the folder. See
    /// [`super::ambiguous_name_error`].
    pub fn candidate(&self) -> super::ProjectSummary {
        super::ProjectSummary {
            local_key: self.local_key().unwrap_or_default().to_string(),
            id: self.cached_id().unwrap_or_default().to_string(),
            name: self.name.clone(),
            directory: self.directory().ok().flatten().unwrap_or_default(),
            read_only: self.local_read_only(),
            archived: self.local_archived(),
            awaiting_confirmation: self.awaiting_confirmation(),
        }
    }

    /// The entry's `directory`, or `None` when it has none. An entry that
    /// could not be parsed is an error, so a caller cannot mistake a damaged
    /// entry for one without a directory.
    pub fn directory(&self) -> Result<Option<String>, String> {
        let value = self
            .contents
            .as_ref()
            .map_err(|e| format!("Invalid project registry data: {}", e))?;
        Ok(value
            .get("directory")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string))
    }
}

/// Write a registry file so a concurrent reader sees the old content or the
/// new content, never a partly written file. The GUI and every `mcp-serve`
/// process read and write the registry at the same time, and a reader that
/// caught a half-written file would report the entry as unparseable. The
/// content goes to a temporary file in the same directory, which `fs::rename`
/// then moves over `path` in one step. The temporary name does not end in
/// `.json`, so a registry scan never lists it.
pub(crate) fn write_registry_file(path: &std::path::Path, contents: &str) -> Result<(), String> {
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("{} has no file name", path.display()))?;
    let sequence = SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temp = path.with_file_name(format!(
        ".{}.{}.{}.tmp",
        file_name,
        std::process::id(),
        sequence
    ));
    // `create_new` refuses an existing path, so a file or symlink already at
    // the temporary name is never written through.
    let written = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .and_then(|mut file| {
            use std::io::Write;
            file.write_all(contents.as_bytes())?;
            file.sync_all()
        });
    if let Err(e) = written {
        // Remove only a file this call created. An existing path at the
        // temporary name is not ours to delete.
        if e.kind() != ErrorKind::AlreadyExists {
            let _ = fs::remove_file(&temp);
        }
        return Err(format!("Failed to write {}: {}", temp.display(), e));
    }
    fs::rename(&temp, path).map_err(|e| {
        let _ = fs::remove_file(&temp);
        format!("Failed to replace {}: {}", path.display(), e)
    })?;
    sync_parent_dir(path)
}

/// Flush the directory entry the rename changed, so a power loss right after
/// `write_registry_file` returns cannot bring back the old file. Only unix
/// can open and fsync a directory. Best effort: the rename has already
/// succeeded and readers see the new file, so a failed flush is logged and
/// the save still counts as done.
#[cfg(unix)]
fn sync_parent_dir(path: &Path) -> Result<(), String> {
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    if let Err(e) = fs::File::open(parent).and_then(|dir| dir.sync_all()) {
        eprintln!(
            "warning: replaced {} but could not flush its folder {}: {}",
            path.display(),
            parent.display(),
            e
        );
    }
    Ok(())
}

#[cfg(not(unix))]
fn sync_parent_dir(_path: &Path) -> Result<(), String> {
    Ok(())
}

/// Whether two project names are the same name. Ignores case.
pub(crate) fn same_project_name(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

fn string_field<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(|v| v.as_str())
}

/// Whether a registry file with this stem and contents uses the keyed
/// layout. Does no I/O.
pub(crate) fn is_keyed_entry(stem: &str, contents: Option<&serde_json::Value>) -> bool {
    contents
        .and_then(|v| string_field(v, "local_key"))
        .is_some_and(|key| !key.is_empty() && key == stem)
}

/// The project name a registry file holds. See the module docs for the
/// rules. Does no I/O.
pub(crate) fn registry_entry_name(stem: &str, contents: Option<&serde_json::Value>) -> String {
    if is_keyed_entry(stem, contents) {
        if let Some(name) = contents
            .and_then(|v| string_field(v, "name"))
            .filter(|n| is_valid_name(n))
        {
            return name.to_string();
        }
    }
    stem.to_string()
}

/// Read every registry file in `projects_dir`. A missing directory holds no
/// entries. A file removed while the scan runs (another process renaming it)
/// is skipped.
pub(crate) fn scan_registry_in(projects_dir: &Path) -> Result<Vec<RegistryEntry>, String> {
    if !projects_dir.exists() {
        return Ok(Vec::new());
    }
    let dir_entries = fs::read_dir(projects_dir)
        .map_err(|e| format!("Failed to read {}: {}", projects_dir.display(), e))?;

    let mut entries = Vec::new();
    for dir_entry in dir_entries.flatten() {
        let path = dir_entry.path();
        if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()).map(str::to_string) else {
            continue;
        };
        if !is_valid_name(&stem) {
            continue;
        }
        let contents = match fs::read_to_string(&path) {
            Ok(raw) => serde_json::from_str::<serde_json::Value>(&raw)
                .map_err(|e| format!("Failed to parse {}: {}", path.display(), e)),
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => Err(format!("Failed to read {}: {}", path.display(), e)),
        };
        let name = registry_entry_name(&stem, contents.as_ref().ok());
        let keyed = is_keyed_entry(&stem, contents.as_ref().ok());
        entries.push(RegistryEntry {
            name,
            path,
            keyed,
            contents,
        });
    }
    // Directory order is arbitrary. Sorting keeps errors and lists stable.
    entries.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.path.cmp(&b.path)));
    Ok(entries)
}

/// Every project name in `entries`, sorted, each name once.
pub(crate) fn registry_names(entries: &[RegistryEntry]) -> Vec<String> {
    let mut names: Vec<String> = entries.iter().map(|e| e.name.clone()).collect();
    names.sort();
    names.dedup();
    names
}

/// Index of the entry named `name` in `entries`, ignoring case. Two or more
/// matches are an ambiguity error listing each candidate's folder and
/// `local_key` (see [`super::ambiguous_name_error`]). Does no I/O.
pub(crate) fn find_entry_index(entries: &[RegistryEntry], name: &str) -> Result<Option<usize>, String> {
    let matches: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| same_project_name(&e.name, name))
        .map(|(i, _)| i)
        .collect();
    match matches.as_slice() {
        [] => Ok(None),
        [only] => Ok(Some(*only)),
        many => {
            let candidates: Vec<super::ProjectSummary> =
                many.iter().map(|&i| entries[i].candidate()).collect();
            Err(super::ambiguous_name_error(name, &candidates))
        }
    }
}

/// The handle that finds exactly one entry: its `local_key`, or its name
/// while it has no key. Use it to address a checkout whose name may repeat.
pub(crate) fn entry_ident(entry: &RegistryEntry) -> String {
    entry
        .local_key()
        .map_or_else(|| entry.name.clone(), str::to_string)
}

/// Index of the entry that `ident` identifies: the entry whose `local_key`
/// equals `ident` exactly, else the entry named `ident` (ignoring case). See
/// the module docs for why a key match wins. Two entries carrying the same
/// `local_key` are an error naming each file; two entries with the name are
/// an ambiguity error listing each candidate. Does no I/O.
pub(crate) fn resolve_entry_index(
    entries: &[RegistryEntry],
    ident: &str,
) -> Result<Option<usize>, String> {
    let key_matches: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.local_key() == Some(ident))
        .map(|(i, _)| i)
        .collect();
    match key_matches.as_slice() {
        [] => find_entry_index(entries, ident),
        [only] => Ok(Some(*only)),
        many => {
            let files: Vec<String> = many
                .iter()
                .map(|&i| entries[i].path.display().to_string())
                .collect();
            Err(format!(
                "More than one registry file carries the local key '{}': {}",
                ident,
                files.join(", ")
            ))
        }
    }
}

/// The registry entry that `ident` (a `local_key` or a name) identifies in
/// `projects_dir`, if any.
pub(crate) fn resolve_registry_entry_in(
    projects_dir: &Path,
    ident: &str,
) -> Result<Option<RegistryEntry>, String> {
    let mut entries = scan_registry_in(projects_dir)?;
    Ok(resolve_entry_index(&entries, ident)?.map(|i| entries.swap_remove(i)))
}

/// The registry entry that `ident` (a `local_key` or a name) identifies in
/// the user's projects directory, if any.
pub(crate) fn resolve_registry_entry(ident: &str) -> Result<Option<RegistryEntry>, String> {
    resolve_registry_entry_in(&get_projects_dir()?, ident)
}

/// The registry entry named `name` in `projects_dir`, if any. Test-only:
/// production code resolves an identifier with [`resolve_registry_entry`].
#[cfg(test)]
pub(crate) fn find_registry_entry_in(
    projects_dir: &Path,
    name: &str,
) -> Result<Option<RegistryEntry>, String> {
    let mut entries = scan_registry_in(projects_dir)?;
    Ok(find_entry_index(&entries, name)?.map(|i| entries.swap_remove(i)))
}

/// Every registry entry in the user's projects directory.
pub(crate) fn scan_registry() -> Result<Vec<RegistryEntry>, String> {
    scan_registry_in(&get_projects_dir()?)
}


/// Path for a registry entry that does not exist yet. A project with a
/// `local_key` gets `<local_key>.json`. One without keeps the legacy
/// `<name>.json` until the startup backfill mints its keys and renames it:
/// ordinary saves never mint keys. A file already at the target belongs to
/// another project, so it is an error rather than an overwrite. Every create
/// path mints a `local_key` first, so a new project that shares a name with
/// an existing one never reaches the `<name>.json` branch.
pub(crate) fn new_registry_path(
    projects_dir: &Path,
    name: &str,
    local_key: &str,
) -> Result<PathBuf, String> {
    let stem = if local_key.is_empty() { name } else { local_key };
    if !is_valid_name(stem) {
        return Err(format!(
            "Cannot create a registry entry for project '{}': '{}' is not a valid file name",
            name, stem
        ));
    }
    let path = projects_dir.join(format!("{}.json", stem));
    if path.exists() {
        return Err(format!(
            "Cannot create a registry entry for project '{}': {} already belongs to another project",
            name,
            path.display()
        ));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_failed_replace_removes_its_temporary_file() {
        let tmp = tempfile::tempdir().expect("tempdir");
        // A non-empty directory at the target makes the rename fail.
        let target = tmp.path().join("entry.json");
        fs::create_dir_all(target.join("inside")).expect("create blocking dir");

        let err = write_registry_file(&target, "{}").expect_err("rename fails");

        assert!(err.contains("Failed to replace"), "unexpected error: {err}");
        let names: Vec<String> = fs::read_dir(tmp.path())
            .expect("list dir")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["entry.json".to_string()]);
    }

    #[test]
    fn a_replace_writes_the_new_content() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let target = tmp.path().join("entry.json");
        fs::write(&target, "old").expect("seed");

        write_registry_file(&target, "new").expect("replace");

        assert_eq!(fs::read_to_string(&target).expect("read"), "new");
    }

    fn write(dir: &Path, file: &str, value: &serde_json::Value) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(file), value.to_string()).unwrap();
    }

    #[test]
    fn keyed_entry_is_named_by_its_name_field() {
        let value = json!({"name": "site", "local_key": "k1"});
        assert_eq!(registry_entry_name("k1", Some(&value)), "site");
        assert!(is_keyed_entry("k1", Some(&value)));
    }

    #[test]
    fn legacy_entry_is_named_by_its_stem() {
        let divergent = json!({"name": "other", "directory": "/d"});
        assert_eq!(registry_entry_name("site", Some(&divergent)), "site");
        let keyed_elsewhere = json!({"name": "other", "local_key": "k1"});
        assert_eq!(
            registry_entry_name("site", Some(&keyed_elsewhere)),
            "site",
            "a key that is not the stem means the file was not renamed yet"
        );
        assert!(!is_keyed_entry("site", Some(&keyed_elsewhere)));
    }

    #[test]
    fn unparseable_or_nameless_entry_falls_back_to_its_stem() {
        assert_eq!(registry_entry_name("broken", None), "broken");
        let nameless = json!({"local_key": "k1"});
        assert_eq!(registry_entry_name("k1", Some(&nameless)), "k1");
        let bad_name = json!({"name": "../x", "local_key": "k1"});
        assert_eq!(registry_entry_name("k1", Some(&bad_name)), "k1");
    }

    #[test]
    fn scan_names_a_mix_of_layouts() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write(dir, "legacy.json", &json!({"name": "legacy", "directory": "/a"}));
        write(dir, "k1.json", &json!({"name": "keyed", "directory": "/b", "local_key": "k1"}));
        fs::write(dir.join("broken.json"), "{ not json").unwrap();
        fs::write(dir.join("notes.txt"), "ignored").unwrap();

        let entries = scan_registry_in(dir).unwrap();
        assert_eq!(registry_names(&entries), vec!["broken", "keyed", "legacy"]);
        let keyed = &entries[find_entry_index(&entries, "keyed").unwrap().unwrap()];
        assert!(keyed.keyed);
        assert_eq!(keyed.path, dir.join("k1.json"));
        assert_eq!(keyed.directory().unwrap().as_deref(), Some("/b"));
        let broken = &entries[find_entry_index(&entries, "broken").unwrap().unwrap()];
        assert!(broken.directory().is_err(), "a damaged entry is not directory-less");
    }

    #[test]
    fn scan_of_a_missing_directory_is_empty() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(scan_registry_in(&tmp.path().join("nope")).unwrap().is_empty());
    }

    #[test]
    fn find_ignores_case() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "k1.json", &json!({"name": "Website", "local_key": "k1"}));
        let entry = find_registry_entry_in(tmp.path(), "website")
            .unwrap()
            .expect("case-insensitive match");
        assert_eq!(entry.name, "Website");
        assert!(find_registry_entry_in(tmp.path(), "other").unwrap().is_none());
    }

    #[test]
    fn a_name_two_entries_share_is_ambiguous_and_lists_both() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "k1.json", &json!({"name": "site", "local_key": "k1", "directory": "/one/site"}));
        write(tmp.path(), "k2.json", &json!({"name": "SITE", "local_key": "k2", "directory": "/two/site"}));

        let err = find_registry_entry_in(tmp.path(), "site").unwrap_err();
        assert!(err.contains("More than one project is named 'site'"), "{err}");
        assert!(err.contains("site — /one/site (k1)"), "{err}");
        assert!(err.contains("SITE — /two/site (k2)"), "{err}");
        let entry = resolve_registry_entry_in(tmp.path(), "k2").unwrap().expect("a key stays unique");
        assert_eq!(entry.name, "SITE");
        assert_eq!(
            registry_names(&scan_registry_in(tmp.path()).unwrap()),
            vec!["SITE", "site"],
            "listing still shows both"
        );
    }

    #[test]
    fn resolve_matches_a_local_key_exactly() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "k1.json", &json!({"name": "site", "local_key": "k1"}));
        let entry = resolve_registry_entry_in(tmp.path(), "k1").unwrap().expect("key match");
        assert_eq!(entry.name, "site");
        assert!(
            resolve_registry_entry_in(tmp.path(), "K1").unwrap().is_none(),
            "keys compare exactly"
        );
    }

    #[test]
    fn resolve_matches_a_legacy_pointer_key() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "legacy.json", &json!({"name": "legacy", "local_key": "k9"}));
        let entry = resolve_registry_entry_in(tmp.path(), "k9").unwrap().expect("pointer key");
        assert_eq!(entry.name, "legacy");
        assert!(!entry.keyed);
    }

    #[test]
    fn resolve_falls_back_to_a_case_insensitive_name() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "k1.json", &json!({"name": "Website", "local_key": "k1"}));
        let entry = resolve_registry_entry_in(tmp.path(), "website").unwrap().expect("name");
        assert_eq!(entry.name, "Website");
    }

    #[test]
    fn resolve_prefers_a_key_over_a_name() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "k1.json", &json!({"name": "first", "local_key": "k1"}));
        write(tmp.path(), "k2.json", &json!({"name": "k1", "local_key": "k2"}));
        let entry = resolve_registry_entry_in(tmp.path(), "k1").unwrap().expect("match");
        assert_eq!(entry.name, "first", "the key wins over the other project's name");
        assert_eq!(entry.path, tmp.path().join("k1.json"));
    }

    #[test]
    fn resolve_of_an_unknown_identifier_is_none() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "k1.json", &json!({"name": "site", "local_key": "k1"}));
        assert!(resolve_registry_entry_in(tmp.path(), "nope").unwrap().is_none());
        assert!(resolve_registry_entry_in(tmp.path(), "").unwrap().is_none());
    }

    #[test]
    fn resolve_refuses_a_key_carried_by_two_files() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "k1.json", &json!({"name": "a", "local_key": "k1"}));
        write(tmp.path(), "b.json", &json!({"name": "b", "local_key": "k1"}));
        let err = resolve_registry_entry_in(tmp.path(), "k1").unwrap_err();
        assert!(err.contains("k1.json") && err.contains("b.json"), "{err}");
    }

    #[test]
    fn new_path_prefers_the_local_key_and_never_overwrites() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        assert_eq!(new_registry_path(dir, "site", "k1").unwrap(), dir.join("k1.json"));
        assert_eq!(new_registry_path(dir, "site", "").unwrap(), dir.join("site.json"));

        write(dir, "k1.json", &json!({"name": "taken", "local_key": "k1"}));
        assert!(new_registry_path(dir, "site", "k1").is_err());
        assert!(new_registry_path(dir, "site", "../escape").is_err());
    }
}
