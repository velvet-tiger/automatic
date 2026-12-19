//! Removing untracked files: a preview first, then deleting exactly the
//! files it listed.
//!
//! The list is git's own: files that are not tracked and not ignored
//! (`ls-files --others --exclude-standard`), from the whole repository.
//! Ignored files are never listed, and neither is a folder holding another
//! repository, which git shows as one `name/` entry. Only files go, never
//! a folder, so empty folders stay. The delete reads the list again and
//! fails when it differs from the preview, so nothing the user did not
//! see is deleted. Each path is checked to stay inside the repository
//! first, and a link is deleted itself, never what it points to.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::WriteRepo;
use crate::core::git_ops::validate::check_repo_path;
use crate::core::git_ops::GitRepo;

/// Files one clean deletes. A tree with more is left to the terminal.
pub const MAX_CLEAN_FILES: usize = 2000;

/// The untracked files a clean would delete.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanPreview {
    /// From the top of the repository, in git's order.
    pub files: Vec<String>,
    /// Folders holding another repository, which are kept.
    pub nested: Vec<String>,
    /// More than [`MAX_CLEAN_FILES`]: the clean is refused.
    pub too_many: bool,
}

/// Split `ls-files -z --others` output into files and nested
/// repositories (the entries git ends with `/`).
pub(crate) fn parse_untracked(output: &[u8]) -> (Vec<String>, Vec<String>) {
    let mut files = Vec::new();
    let mut nested = Vec::new();
    for entry in output.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        let entry = String::from_utf8_lossy(entry).into_owned();
        match entry.strip_suffix('/') {
            Some(folder) => nested.push(folder.to_string()),
            None => files.push(entry),
        }
    }
    (files, nested)
}

impl GitRepo {
    /// What a clean would delete now.
    pub fn clean_preview(&self) -> Result<CleanPreview, String> {
        let out = self.output(
            &["ls-files", "-z", "--full-name", "--others", "--exclude-standard", "--", ":(top)"],
            "ls-files",
        )?;
        let (files, nested) = parse_untracked(&out);
        Ok(CleanPreview {
            too_many: files.len() > MAX_CLEAN_FILES,
            files,
            nested,
        })
    }
}

/// The entry `path`, from the repository top `top`, reached only through
/// real folders inside `top`: no folder on the way is a link, so the path
/// cannot lead outside the repository. With `refuse_nested`, no folder on
/// the way may hold a `.git` entry either, so the path is not inside
/// another repository. The entry itself is not followed, and it may be
/// missing. `top` is canonical.
pub(crate) fn contained_entry(top: &Path, path: &str, refuse_nested: bool) -> Result<PathBuf, String> {
    check_repo_path(path)?;
    let parts: Vec<&str> = path.split('/').collect();
    let (name, folders) = parts.split_last().ok_or_else(|| format!("{path} has no name"))?;
    let mut folder = top.to_path_buf();
    for part in folders {
        folder = folder.join(part);
        let meta = std::fs::symlink_metadata(&folder).map_err(|e| format!("{}: {}", folder.display(), e))?;
        if !meta.is_dir() {
            return Err("a folder on its way is a link or not a folder".into());
        }
        if refuse_nested && std::fs::symlink_metadata(folder.join(".git")).is_ok() {
            return Err("it is inside another repository".into());
        }
    }
    Ok(folder.join(name))
}

/// The untracked file `path`, from the repository top `top`, when deleting
/// it touches nothing outside the repository and no other repository
/// ([`contained_entry`] with nested repositories refused), and the entry
/// itself is a file or a link (a link is deleted itself). `top` is
/// canonical.
pub(crate) fn clean_target(top: &Path, path: &str) -> Result<PathBuf, String> {
    let refused = |why: &str| format!("Automatic did not delete {path}: {why}");
    let file = contained_entry(top, path, true).map_err(|why| refused(&why))?;
    let meta = std::fs::symlink_metadata(&file).map_err(|e| refused(&e.to_string()))?;
    if !(meta.is_file() || meta.file_type().is_symlink()) {
        return Err(refused("it is not a file"));
    }
    Ok(file)
}

impl WriteRepo<'_> {
    /// Delete exactly `previewed`, the files [`GitRepo::clean_preview`]
    /// listed. Fails, deleting nothing, when the list now differs, or
    /// when any path fails [`clean_target`]. Returns how many went.
    pub fn clean(&self, previewed: &[String]) -> Result<usize, String> {
        if previewed.is_empty() {
            return Err("There are no untracked files to remove.".into());
        }
        if previewed.len() > MAX_CLEAN_FILES {
            return Err(format!(
                "There are more than {MAX_CLEAN_FILES} untracked files. Remove them in a terminal."
            ));
        }
        let now = self.repo.clean_preview()?;
        let mut a: Vec<&String> = now.files.iter().collect();
        let mut b: Vec<&String> = previewed.iter().collect();
        a.sort();
        b.sort();
        if a != b {
            return Err(
                "The untracked files changed since the preview, so nothing was deleted. Preview again.".into(),
            );
        }
        let top = std::fs::canonicalize(self.top())
            .map_err(|e| format!("Could not find {}: {}", self.top().display(), e))?;
        // Every path is checked before the first delete, so a refusal
        // deletes nothing, and each again right before its own delete, so
        // a folder swapped for a link meanwhile is caught. A swap in the
        // moment between that check and the delete is not: std has no
        // portable `unlinkat`, and the threat is the repository's content,
        // not a process racing the app.
        for p in previewed {
            clean_target(&top, p)?;
        }
        let mut deleted = 0;
        for p in previewed {
            let target = clean_target(&top, p)?;
            std::fs::remove_file(&target).map_err(|e| format!("Could not delete {}: {}", target.display(), e))?;
            deleted += 1;
        }
        Ok(deleted)
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn nested_repositories_are_told_apart_from_files() {
        let (files, nested) = parse_untracked(b"a.txt\0sub/b c.txt\0inner/\0");
        assert_eq!(files, ["a.txt", "sub/b c.txt"]);
        assert_eq!(nested, ["inner"]);
    }
}
