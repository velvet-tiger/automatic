//! Backend reads for a session's Context Rail.
//!
//! The rail attaches files listed in the project's `.automatic/docs.json`
//! and shows the git state of the session's worktree. Both take a session
//! and look everything else up here, so the page never names a path.
//! `docs.json` comes from the project's repository, which can be untrusted,
//! so a docs entry is attached only when it resolves to a regular file inside
//! the project folder with no link anywhere on the way.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use crate::agent_sessions::transcript::SessionRecord;
use crate::core::git_activity::GitActivity;

/// Resolve the docs entry path `entry_path` to a file in `project_dir` that
/// may be attached. Returns its canonical path.
///
/// Refuses an absolute path, a home (`~`) path, a drive prefix, any `..`, a
/// link in any part of the path, a folder, or anything else that is not a
/// regular file. The result is also checked to sit under the canonical
/// project folder.
pub fn resolve_project_doc(project_dir: &Path, entry_path: &str) -> Result<PathBuf, String> {
    let raw = entry_path.trim();
    let refuse = |why: &str| Err(format!("Could not attach {}. {}", raw, why));
    if raw.is_empty() || raw.contains('\0') {
        return refuse("The path is not valid.");
    }
    if raw.starts_with('~') {
        return refuse("Files in the home folder are not attached.");
    }
    let project = fs::canonicalize(project_dir)
        .map_err(|e| format!("Could not read the project folder {}: {}", project_dir.display(), e))?;
    let mut current = project.clone();
    let mut parts = 0;
    for component in Path::new(raw).components() {
        match component {
            Component::CurDir => continue,
            Component::Normal(part) => {
                current.push(part);
                parts += 1;
                let meta = match fs::symlink_metadata(&current) {
                    Ok(meta) => meta,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => return refuse("The file no longer exists."),
                    Err(e) => return Err(format!("Could not attach {}: {}", raw, e)),
                };
                if meta.file_type().is_symlink() {
                    return refuse("Part of the path is a link.");
                }
            }
            Component::ParentDir => return refuse("The path leads out of the project folder."),
            Component::RootDir | Component::Prefix(_) => return refuse("Only files inside the project folder are attached."),
        }
    }
    if parts == 0 {
        return refuse("The path is the project folder itself.");
    }
    let meta = fs::symlink_metadata(&current).map_err(|e| format!("Could not attach {}: {}", raw, e))?;
    if !meta.is_file() {
        return refuse("It is not a file.");
    }
    // No part was a link, so this changes nothing. It guards the rule above.
    let canonical = fs::canonicalize(&current).map_err(|e| format!("Could not attach {}: {}", raw, e))?;
    if !canonical.starts_with(&project) {
        return refuse("The path leads out of the project folder.");
    }
    Ok(canonical)
}

/// Refuse when `project` does not name the session's project. Both are
/// compared as the registry resolves them, so a key and a name match.
pub fn check_session_project(record: &SessionRecord, project: &str) -> Result<String, String> {
    let wanted = crate::core::canonical_project_ident(project)?;
    let own = crate::core::canonical_project_ident(&record.project)?;
    if wanted != own {
        return Err("The session does not belong to this project".into());
    }
    Ok(own)
}

/// Read a registered project by its canonical identifier.
pub(crate) fn read_project(ident: &str) -> Result<crate::core::Project, String> {
    let raw = crate::core::read_project(ident)?;
    serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))
}

/// The file the session's project lists as docs entry `doc_key`, resolved by
/// [`resolve_project_doc`], with the canonical project folder it was resolved
/// in. The send resolves it again in that folder. Reads `docs.json` again
/// here, so the page only names the entry. Reads files; changes nothing.
pub fn session_project_doc(
    record: &SessionRecord,
    project: &str,
    doc_key: &str,
) -> Result<(PathBuf, PathBuf), String> {
    let ident = check_session_project(record, project)?;
    let project = read_project(&ident)?;
    let docs = crate::context::get_project_docs(&project.directory)?;
    let entry = docs
        .get(doc_key)
        .ok_or_else(|| format!("The project has no note or file named '{}'", doc_key))?;
    let root = fs::canonicalize(&project.directory)
        .map_err(|e| format!("Could not read the project folder {}: {}", project.directory, e))?;
    let path = resolve_project_doc(&root, &entry.path)?;
    Ok((path, root))
}

/// The git state of the worktree Automatic made for this session. Refuses a
/// session that does not run in a worktree. The folder comes from the saved
/// session record, never from the page. Git runs through the same guarded
/// reader as the project's own history.
pub fn session_worktree_git(record: &SessionRecord) -> Result<Option<GitActivity>, String> {
    if record.worktree_branch.is_none() {
        return Err("This session does not run in a worktree".into());
    }
    let ident = crate::core::canonical_project_ident(&record.project)?;
    let project = read_project(&ident)?;
    crate::core::git_activity::read_git_activity(Path::new(&record.folder), &project)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("docs")).unwrap();
        fs::write(dir.path().join("docs/plan.md"), "plan").unwrap();
        dir
    }

    #[test]
    fn attaches_a_file_inside_the_project() {
        let dir = project();
        let path = resolve_project_doc(dir.path(), "./docs/plan.md").unwrap();
        assert_eq!(path, fs::canonicalize(dir.path().join("docs/plan.md")).unwrap());
    }

    #[test]
    fn refuses_parent_and_absolute_paths() {
        let dir = project();
        assert!(resolve_project_doc(dir.path(), "docs/../docs/plan.md").is_err());
        assert!(resolve_project_doc(dir.path(), "../outside.md").is_err());
        let absolute = dir.path().join("docs/plan.md");
        assert!(resolve_project_doc(dir.path(), absolute.to_str().unwrap()).is_err());
        assert!(resolve_project_doc(dir.path(), "~/.ssh/id_rsa").is_err());
    }

    #[test]
    fn refuses_a_folder_and_a_missing_entry() {
        let dir = project();
        assert!(resolve_project_doc(dir.path(), "docs").unwrap_err().contains("not a file"));
        assert!(resolve_project_doc(dir.path(), "docs/gone.md").unwrap_err().contains("no longer exists"));
        assert!(resolve_project_doc(dir.path(), ".").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_linked_folder_and_a_linked_file() {
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("id_rsa"), "key").unwrap();
        let dir = project();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("keys")).unwrap();
        assert!(resolve_project_doc(dir.path(), "keys/id_rsa").unwrap_err().contains("link"));
        std::os::unix::fs::symlink(outside.path().join("id_rsa"), dir.path().join("docs/key.md")).unwrap();
        assert!(resolve_project_doc(dir.path(), "docs/key.md").unwrap_err().contains("link"));
        // A link to a file inside the project is refused too: links are never followed.
        std::os::unix::fs::symlink(dir.path().join("docs/plan.md"), dir.path().join("docs/alias.md")).unwrap();
        assert!(resolve_project_doc(dir.path(), "docs/alias.md").is_err());
    }
}
