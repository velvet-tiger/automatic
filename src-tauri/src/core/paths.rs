use std::fs;
use std::path::{Path, PathBuf};

#[cfg(test)]
use std::cell::RefCell;

// ── Path Helpers ─────────────────────────────────────────────────────────────

pub(crate) fn home_dir() -> Result<PathBuf, String> {
    #[cfg(test)]
    return Ok(test_home_override().unwrap_or_else(default_test_home));

    #[cfg(not(test))]
    dirs::home_dir().ok_or("Could not find home directory".to_string())
}

/// A temp file name beside `path` that no other write shares, for writes
/// that go through a temp file and a rename. Two writers with one fixed
/// temp name could rename each other's half-written file into place.
pub fn unique_temp_path(path: &Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{}.{}.tmp", name, uuid::Uuid::new_v4().simple()))
}

/// Replace `path` with `text` through a [`unique_temp_path`] and a rename,
/// so a reader sees the old file or the new one, never a part. The folder
/// must already exist. On failure the temp file is removed, so a failed
/// write leaves nothing behind.
pub fn replace_via_temp(path: &Path, text: &str) -> Result<(), String> {
    replace_through(path, |tmp| fs::write(tmp, text))
}

/// [`replace_via_temp`] for a file that can hold secrets. On Unix the result
/// is for the user only: a new file is 0600, and an existing one keeps its
/// mode for the user and loses every right of the group and of others.
pub(crate) fn replace_private_via_temp(path: &Path, text: &str) -> Result<(), String> {
    #[cfg(unix)]
    return replace_through(path, |tmp| write_for_user_only(path, tmp, text));
    // Windows keeps the user's profile folder closed to other accounts.
    #[cfg(not(unix))]
    replace_via_temp(path, text)
}

/// Write `text` to the new file `tmp`, with the user's part of the mode
/// `path` has, or 0600 when there is no such file.
#[cfg(unix)]
fn write_for_user_only(path: &Path, tmp: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let mode = match fs::metadata(path) {
        Ok(existing) => existing.permissions().mode() & 0o700,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0o600,
        Err(e) => return Err(e),
    };
    let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(tmp)?;
    file.write_all(text.as_bytes())?;
    file.set_permissions(fs::Permissions::from_mode(mode))
}

/// Create the folder `path`, or take the one there, and leave it to the user
/// only. The folder above it must exist. Refuses a symlink, which could lead
/// to a folder others can use.
pub(crate) fn private_folder(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
        match fs::DirBuilder::new().mode(0o700).create(path) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        // Set through the open folder, so a swapped path changes nothing.
        let opened = fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY).open(path)?;
        opened.set_permissions(fs::Permissions::from_mode(0o700))
    }
    // Windows keeps the user's profile folder closed to other accounts.
    #[cfg(not(unix))]
    fs::create_dir_all(path)
}

/// Open the file `path` for writing, or create it, for the user only. Its
/// content is kept. Refuses a symlink.
pub(crate) fn private_file(path: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.create(true).truncate(false).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let file = options.mode(0o600).custom_flags(libc::O_NOFOLLOW).open(path)?;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        Ok(file)
    }
    #[cfg(not(unix))]
    options.open(path)
}

/// Let `write` fill a [`unique_temp_path`] and rename it to `path`. Removes
/// the temp file when either step fails.
fn replace_through(path: &Path, write: impl FnOnce(&Path) -> std::io::Result<()>) -> Result<(), String> {
    let tmp = unique_temp_path(path);
    let written = write(&tmp)
        .map_err(|e| format!("Could not write {}: {}", tmp.display(), e))
        .and_then(|()| fs::rename(&tmp, path).map_err(|e| format!("Could not save {}: {}", path.display(), e)));
    if written.is_err() {
        // The temp file may not exist (the write itself failed). Either way
        // the original error is the one to report.
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// The canonical path of the running Automatic binary. Unlike
/// [`super::automatic_binary_path`], it never swaps in a CLI symlink, which
/// can point at another, older install: a child that must run this very
/// build, such as `mcp-env-exec`, gets this path. An error when the path
/// cannot be read, never a bare `automatic` resolved on `PATH`.
pub fn running_binary_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Could not find the running Automatic binary: {}", e))?;
    std::fs::canonicalize(&exe).map_err(|e| format!("Could not find {}: {}", exe.display(), e))
}

#[cfg(test)]
mod write_helper_tests {
    use super::*;

    #[test]
    fn temp_names_are_unique_and_beside_the_file() {
        let path = Path::new("/data/record.json");
        let (a, b) = (unique_temp_path(path), unique_temp_path(path));
        assert_ne!(a, b);
        assert_eq!(a.parent(), path.parent());
        assert!(a.file_name().unwrap().to_string_lossy().starts_with(".record.json."));
    }

    #[test]
    fn a_replace_writes_the_file_and_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("record.json");
        replace_via_temp(&path, "one").unwrap();
        replace_via_temp(&path, "two").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "two");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1, "only the file itself");
    }

    #[cfg(unix)]
    #[test]
    fn a_private_replace_leaves_the_file_to_the_user_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("record.json");
        let mode = || fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        replace_private_via_temp(&path, "one").unwrap();
        assert_eq!(mode(), 0o600, "a new file");
        for (before, after) in [(0o644, 0o600), (0o640, 0o600), (0o600, 0o600), (0o400, 0o400)] {
            fs::set_permissions(&path, fs::Permissions::from_mode(before)).unwrap();
            replace_private_via_temp(&path, "two").unwrap();
            assert_eq!(mode(), after);
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), "two");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1, "only the file itself");
    }

    #[test]
    fn a_failed_replace_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        // A non-empty folder in the way makes the rename fail after the temp file is written.
        let path = dir.path().join("record.json");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("inside"), "x").unwrap();
        assert!(replace_via_temp(&path, "text").is_err());
        let names: Vec<_> = fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, vec![std::ffi::OsString::from("record.json")]);
    }

    #[test]
    fn the_running_binary_path_is_the_real_file() {
        let path = running_binary_path().unwrap();
        assert!(path.is_absolute() && path.is_file());
        assert_eq!(std::fs::canonicalize(&path).unwrap(), path, "never a symlink to another install");
    }
}

/// Returns the root Automatic data directory.
///
/// - **Debug builds** (`cargo tauri dev`, `cargo test`, etc.): `~/.automatic-dev`
/// - **Release builds**: `~/.automatic`
///
/// All other path helpers call this function so that dev and production data
/// are always kept separate.
pub fn get_automatic_dir() -> Result<PathBuf, String> {
    let home = home_dir()?;
    #[cfg(debug_assertions)]
    let dir = home.join(".automatic-dev");
    #[cfg(not(debug_assertions))]
    let dir = home.join(".automatic");
    Ok(dir)
}

/// The folder `CLAUDE_CONFIG_DIR` names, when it is set to an absolute path.
/// Claude Code then keeps its user settings and `.claude.json` there instead
/// of `~/.claude` and `~/.claude.json`, so Automatic reads, writes and
/// guards them there too. Tests never see the real variable: they set a
/// value for their thread with [`with_test_claude_config_dir`].
pub(crate) fn claude_config_dir_override() -> Option<PathBuf> {
    #[cfg(test)]
    let value: Option<std::ffi::OsString> =
        TEST_CLAUDE_CONFIG_DIR.with(|dir| dir.borrow().clone().map(PathBuf::into_os_string));
    #[cfg(not(test))]
    let value = std::env::var_os("CLAUDE_CONFIG_DIR");
    value.map(PathBuf::from).filter(|path| path.is_absolute())
}

/// Claude Code's user settings folder: `CLAUDE_CONFIG_DIR`, or `~/.claude`.
pub(crate) fn claude_config_dir() -> Result<PathBuf, String> {
    match claude_config_dir_override() {
        Some(dir) => Ok(dir),
        None => Ok(home_dir()?.join(".claude")),
    }
}

/// Claude Code's own state file: `.claude.json` in `CLAUDE_CONFIG_DIR`, or
/// `~/.claude.json`. Claude Code 2.1.319 joins the variable, or else the home
/// folder, with `.claude.json`.
pub(crate) fn claude_state_file() -> Result<PathBuf, String> {
    match claude_config_dir_override() {
        Some(dir) => Ok(dir.join(".claude.json")),
        None => Ok(home_dir()?.join(".claude.json")),
    }
}

#[cfg(test)]
thread_local! {
    static TEST_CLAUDE_CONFIG_DIR: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Run `test` with `CLAUDE_CONFIG_DIR` set to `dir` for this thread only.
#[cfg(test)]
pub(crate) fn with_test_claude_config_dir<T>(dir: PathBuf, test: impl FnOnce() -> T) -> T {
    let previous = TEST_CLAUDE_CONFIG_DIR.with(|current| current.replace(Some(dir)));
    let result = test();
    TEST_CLAUDE_CONFIG_DIR.with(|current| *current.borrow_mut() = previous);
    result
}

/// True when `make fresh` started this process in a throwaway home folder.
///
/// A fresh run must not reach real services or find the developer's tools.
/// Release builds ignore the variable, so it can never switch off a real
/// user's newsletter sign-up or PATH setup.
pub fn is_fresh_run() -> bool {
    cfg!(debug_assertions) && std::env::var_os("AUTOMATIC_FRESH_RUN").is_some()
}

/// Root of Automatic's managed library — the single namespace under which
/// all reusable assets (skills, rules, instructions, templates, sub-agents,
/// commands, MCP servers, tools) live. Per-project sync copies items from
/// here into each project's agent-specific directory on demand; nothing in
/// the library is auto-loaded globally.
pub fn get_library_dir() -> Result<PathBuf, String> {
    Ok(get_automatic_dir()?.join("library"))
}

/// Primary skills directory — Automatic's managed library.
///
/// This is the only location Automatic creates or updates skills in. Per-project
/// sync copies skills from here into each project's agent-specific skill
/// directory on demand; nothing is auto-loaded globally.
pub fn get_library_skills_dir() -> Result<PathBuf, String> {
    Ok(get_library_dir()?.join("skills"))
}

/// External skill directory — the agentskills.io standard location.
///
/// Scanned so that skills installed here by other tools (e.g. `npx skills
/// add`) are visible in the UI. Automatic never creates skills here. It
/// removes a copy when the user deletes that skill, and at startup it cleans
/// up legacy copies it installed earlier (see
/// `skills::migrate_agents_skills_to_library`). Some agents (notably OpenCode)
/// auto-load from this directory globally — anything here applies to every
/// project that uses such agents, which is why Automatic's managed library
/// lives elsewhere.
pub fn get_agents_skills_dir() -> Result<PathBuf, String> {
    let home = home_dir()?;
    Ok(home.join(".agents/skills"))
}

/// External skill directory — Claude Code's location. Read-only for
/// Automatic; same rationale as [`get_agents_skills_dir`].
pub fn get_claude_skills_dir() -> Result<PathBuf, String> {
    let home = home_dir()?;
    Ok(home.join(".claude/skills"))
}

pub fn get_projects_dir() -> Result<PathBuf, String> {
    Ok(get_automatic_dir()?.join("projects"))
}

pub fn get_commands_dir() -> Result<PathBuf, String> {
    Ok(get_library_dir()?.join("commands"))
}

pub fn get_groups_dir() -> Result<PathBuf, String> {
    Ok(get_automatic_dir()?.join("groups"))
}

// ── Library Layout Migration ────────────────────────────────────────────────

/// Mapping from legacy top-level directory names to the new library layout.
///
/// Some entries also rename the directory (e.g. on-disk `templates/` is the
/// old home of the UI's "Instructions" page; on-disk `project_templates/` is
/// the old home of the UI's "Templates" page).
const LEGACY_LAYOUT: &[(&str, &str)] = &[
    ("rules", "rules"),
    ("templates", "instructions"),
    ("project_templates", "templates"),
    ("agents", "subagents"),
    ("commands", "commands"),
    ("mcp_servers", "mcp_servers"),
    ("tools", "tools"),
];

/// One-off, idempotent migration that moves legacy top-level library
/// directories under `~/.automatic/library/` and renames the three that
/// historically used names that didn't match the user-facing UI labels
/// (templates → instructions, project_templates → templates, agents →
/// subagents).
///
/// Safe to re-run: once a legacy directory no longer exists at the top
/// level, that pair is skipped. If both a legacy directory and its target
/// exist, entries the target does not yet have are merged in and the legacy
/// directory is removed. Returns the list of `(legacy, new)` pairs that
/// were migrated.
pub fn migrate_top_level_to_library() -> Result<Vec<(&'static str, &'static str)>, String> {
    let automatic = get_automatic_dir()?;
    let library = get_library_dir()?;
    let mut migrated = Vec::new();

    for (legacy_name, new_name) in LEGACY_LAYOUT {
        let legacy = automatic.join(legacy_name);
        let target = library.join(new_name);

        if !legacy.exists() {
            continue;
        }

        fs::create_dir_all(&library)
            .map_err(|e| format!("Failed to create library dir {}: {}", library.display(), e))?;

        if target.exists() {
            // Target already owns this kind. Merge any legacy entries the
            // target does not yet have (so a partial earlier run cannot
            // lose data), then drop the legacy dir.
            merge_dir_into(&legacy, &target)?;
            fs::remove_dir_all(&legacy).map_err(|e| {
                format!(
                    "Failed to remove legacy dir {} after merge: {}",
                    legacy.display(),
                    e
                )
            })?;
        } else if fs::rename(&legacy, &target).is_err() {
            // Cross-filesystem fallback.
            copy_dir_recursive(&legacy, &target)?;
            fs::remove_dir_all(&legacy).map_err(|e| {
                format!(
                    "Failed to remove legacy dir {} after copy: {}",
                    legacy.display(),
                    e
                )
            })?;
        }

        migrated.push((*legacy_name, *new_name));
    }

    Ok(migrated)
}

/// Recursive directory copy. Used by migrations that need a cross-filesystem
/// fallback when `fs::rename` cannot move a directory between mount points.
pub(crate) fn copy_dir_recursive(src: &Path, dest: &Path) -> Result<(), String> {
    if !dest.exists() {
        fs::create_dir_all(dest)
            .map_err(|e| format!("Failed to create {}: {}", dest.display(), e))?;
    }
    for entry in
        fs::read_dir(src).map_err(|e| format!("Failed to read {}: {}", src.display(), e))?
    {
        let entry = entry.map_err(|e| format!("Failed to read entry: {}", e))?;
        let path = entry.path();
        let dest_path = dest.join(entry.file_name());
        if path.is_dir() {
            copy_dir_recursive(&path, &dest_path)?;
        } else {
            fs::copy(&path, &dest_path)
                .map_err(|e| format!("Failed to copy {}: {}", path.display(), e))?;
        }
    }
    Ok(())
}

/// Merge entries from `src` into `dest`, only copying entries `dest` does
/// not already contain. Used by the migration so that running it after a
/// partial earlier attempt cannot drop data that has already been copied.
fn merge_dir_into(src: &Path, dest: &Path) -> Result<(), String> {
    if !dest.exists() {
        fs::create_dir_all(dest)
            .map_err(|e| format!("Failed to create {}: {}", dest.display(), e))?;
    }
    for entry in
        fs::read_dir(src).map_err(|e| format!("Failed to read {}: {}", src.display(), e))?
    {
        let entry = entry.map_err(|e| format!("Failed to read entry: {}", e))?;
        let src_path = entry.path();
        let dest_path = dest.join(entry.file_name());
        if dest_path.exists() {
            // Target wins: the existing entry stays untouched.
            continue;
        }
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dest_path)?;
        } else {
            fs::copy(&src_path, &dest_path)
                .map_err(|e| format!("Failed to copy {}: {}", src_path.display(), e))?;
        }
    }
    Ok(())
}

pub fn is_valid_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('/') && !name.contains('\\') && name != "." && name != ".."
}

#[cfg(test)]
thread_local! {
    static TEST_HOME_OVERRIDE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Return the active per-thread home override, if any.
///
/// Read by [`crate::agent::home_dir`] so that agent-level global writes and
/// discovery redirect into a test tempdir instead of the developer's real
/// `~`.  Only present under `cfg(test)`; production builds inline
/// [`dirs::home_dir`] directly.
///
/// The override is thread-local (see [`TEST_HOME_OVERRIDE`]), so any code that
/// reads it must run on the same thread that installed it via
/// [`with_test_home`] or [`temp_test_home`].  Cargo's default one-test-per-thread model satisfies
/// this without extra care.
#[cfg(test)]
pub(crate) fn test_home_override() -> Option<PathBuf> {
    TEST_HOME_OVERRIDE.with(|override_path| override_path.borrow().clone())
}

/// Home directory for a test that installed no override.
///
/// Tests must never see the developer's real `~`. A test that saves a
/// project without [`with_test_home`] used to write it into the real
/// `~/.automatic-dev/projects/`, where it showed up in `make dev` as a
/// project pointing at a deleted temp folder. This folder is shared by the
/// whole test process, so such tests stay isolated from the real home but
/// not from each other.
#[cfg(test)]
pub(crate) fn default_test_home() -> PathBuf {
    static DEFAULT_TEST_HOME: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DEFAULT_TEST_HOME
        .get_or_init(|| {
            let dir = std::env::temp_dir()
                .join(format!("automatic-test-home-{}", std::process::id()));
            fs::create_dir_all(&dir).unwrap_or_else(|e| {
                panic!("could not create the default test home {}: {}", dir.display(), e)
            });
            dir
        })
        .clone()
}

#[cfg(test)]
struct RestoreHome(Option<PathBuf>);

#[cfg(test)]
impl RestoreHome {
    fn install(path: PathBuf) -> Self {
        Self(TEST_HOME_OVERRIDE.with(|override_path| override_path.replace(Some(path))))
    }
}

#[cfg(test)]
impl Drop for RestoreHome {
    fn drop(&mut self) {
        TEST_HOME_OVERRIDE.with(|override_path| {
            *override_path.borrow_mut() = self.0.take();
        });
    }
}

#[cfg(test)]
pub(crate) fn with_test_home<T>(path: PathBuf, test: impl FnOnce() -> T) -> T {
    let _restore = RestoreHome::install(path);
    test()
}

/// A temporary home for the calling thread, removed when this guard drops.
#[cfg(test)]
pub(crate) struct TempTestHome {
    _restore: RestoreHome,
    _dir: tempfile::TempDir,
}

/// Give a whole test its own home without wrapping its body in
/// [`with_test_home`]: `let _home = temp_test_home();`. Bind it to a name, as
/// `let _ = ...` would drop the guard at once.
#[cfg(test)]
#[must_use = "the test loses its home when this guard drops"]
pub(crate) fn temp_test_home() -> TempTestHome {
    let dir = tempfile::tempdir().expect("temp home");
    TempTestHome {
        _restore: RestoreHome::install(dir.path().to_path_buf()),
        _dir: dir,
    }
}

#[cfg(test)]
mod migration_tests {
    use super::*;
    use tempfile::TempDir;

    fn write_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    fn read_file(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    #[test]
    fn migrate_empty_home_does_nothing() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            let migrated = migrate_top_level_to_library().unwrap();
            assert!(migrated.is_empty());
        });
    }

    #[test]
    fn migrate_moves_legacy_dir_with_rename() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            let automatic = get_automatic_dir().unwrap();
            // Legacy `templates/` (UI Instructions) and `project_templates/`
            // (UI Templates) — distinct content, must each land in the
            // correct new slot.
            write_file(&automatic.join("templates/Brief.md"), "hello brief");
            write_file(&automatic.join("project_templates/foo.json"), "{}");
            write_file(&automatic.join("agents/qa.md"), "qa agent");
            write_file(&automatic.join("rules/style.md"), "rule");

            let migrated = migrate_top_level_to_library().unwrap();
            let names: Vec<_> = migrated.iter().map(|(l, _)| *l).collect();
            assert!(names.contains(&"templates"));
            assert!(names.contains(&"project_templates"));
            assert!(names.contains(&"agents"));
            assert!(names.contains(&"rules"));

            let library = get_library_dir().unwrap();
            assert_eq!(
                read_file(&library.join("instructions/Brief.md")),
                "hello brief"
            );
            assert_eq!(read_file(&library.join("templates/foo.json")), "{}");
            assert_eq!(read_file(&library.join("subagents/qa.md")), "qa agent");
            assert_eq!(read_file(&library.join("rules/style.md")), "rule");

            // Legacy directories must be gone.
            assert!(!automatic.join("templates").exists());
            assert!(!automatic.join("project_templates").exists());
            assert!(!automatic.join("agents").exists());
            assert!(!automatic.join("rules").exists());
        });
    }

    #[test]
    fn migrate_does_not_swap_templates_and_instructions() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            let automatic = get_automatic_dir().unwrap();
            // The two distinct shapes — markdown vs JSON — must end up
            // in the correct new home and never trade places.
            write_file(
                &automatic.join("templates/AgentBrief.md"),
                "INSTRUCTIONS_BODY",
            );
            write_file(
                &automatic.join("project_templates/starter.json"),
                "TEMPLATES_BODY",
            );

            migrate_top_level_to_library().unwrap();

            let library = get_library_dir().unwrap();
            assert_eq!(
                read_file(&library.join("instructions/AgentBrief.md")),
                "INSTRUCTIONS_BODY"
            );
            assert_eq!(
                read_file(&library.join("templates/starter.json")),
                "TEMPLATES_BODY"
            );
        });
    }

    #[test]
    fn migrate_merges_disjoint_existing_target() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            let automatic = get_automatic_dir().unwrap();
            // Library already has rule_b.md; legacy has rule_a.md. Both
            // should survive, and the legacy dir must be removed.
            write_file(&automatic.join("library/rules/rule_b.md"), "in library");
            write_file(&automatic.join("rules/rule_a.md"), "in legacy");

            migrate_top_level_to_library().unwrap();

            let library_rules = automatic.join("library/rules");
            assert_eq!(read_file(&library_rules.join("rule_a.md")), "in legacy");
            assert_eq!(read_file(&library_rules.join("rule_b.md")), "in library");
            assert!(!automatic.join("rules").exists());
        });
    }

    #[test]
    fn migrate_target_wins_on_collision() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            let automatic = get_automatic_dir().unwrap();
            // Same filename in legacy and target — target's content
            // is kept, legacy is dropped.
            write_file(&automatic.join("library/rules/style.md"), "library wins");
            write_file(&automatic.join("rules/style.md"), "legacy loses");

            migrate_top_level_to_library().unwrap();

            assert_eq!(
                read_file(&automatic.join("library/rules/style.md")),
                "library wins"
            );
            assert!(!automatic.join("rules").exists());
        });
    }

    #[test]
    fn migrate_is_idempotent() {
        let tmp = TempDir::new().unwrap();
        with_test_home(tmp.path().to_path_buf(), || {
            let automatic = get_automatic_dir().unwrap();
            write_file(&automatic.join("rules/rule.md"), "x");
            write_file(&automatic.join("agents/agent.md"), "y");

            let first = migrate_top_level_to_library().unwrap();
            assert!(!first.is_empty());

            let second = migrate_top_level_to_library().unwrap();
            assert!(second.is_empty());

            assert_eq!(read_file(&automatic.join("library/rules/rule.md")), "x");
            assert_eq!(
                read_file(&automatic.join("library/subagents/agent.md")),
                "y"
            );
        });
    }
}
