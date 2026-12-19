//! Editing the `.gitignore` at the top of the repository, from the Tools
//! tab.
//!
//! Automatic keeps its own block in that file, between
//! `# BEGIN Automatic-managed` and `# END Automatic-managed`, and rewrites
//! it on every sync. The editor shows the block but never changes it: the
//! user edits the text before and after it, and the save puts the block
//! back byte for byte. The save reads the file again first and refuses
//! when the block changed meanwhile, as when a sync ran.
//!
//! The file is never followed through a link, and the save writes a new
//! file beside it and renames it into place, so a reader sees the old file
//! or the new one, never a part.

use std::io::{Read, Write};
use std::path::Path;

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::WriteRepo;
use crate::core::gitignore::{BEGIN_MARKER, END_MARKER};
use crate::core::git_ops::GitRepo;

/// The largest `.gitignore` the editor reads or writes.
pub const MAX_GITIGNORE_BYTES: usize = 1024 * 1024;

/// The `.gitignore` as the editor shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitignoreView {
    pub exists: bool,
    /// The text before Automatic's block, or the whole file when it has
    /// none.
    pub before: String,
    /// Automatic's block, markers included, exactly as in the file.
    pub block: Option<String>,
    /// The text after the block.
    pub after: String,
    /// Why the editor cannot change this file, or `None` when it can.
    pub problem: Option<String>,
    /// The SHA-256 of the file as read, in hex; empty when there is none.
    /// The save passes it back, so an edit made meanwhile is never lost.
    pub hash: String,
}

/// Whether a line, without its line ending, is one of the block's markers.
fn is_marker(line: &str) -> bool {
    line.starts_with(BEGIN_MARKER) || line.starts_with(END_MARKER)
}

/// Split `text` around Automatic's block. A begin marker with no end, or
/// a second block, makes the file one the editor will not change: which
/// lines are the user's is then a guess.
pub(crate) fn split_gitignore(text: &str) -> GitignoreView {
    let mut view = GitignoreView {
        exists: true,
        before: text.to_string(),
        block: None,
        after: String::new(),
        problem: None,
        hash: hex::encode(Sha256::digest(text.as_bytes())),
    };
    let mut offset = 0;
    let mut begin: Option<usize> = None;
    let mut end: Option<usize> = None;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\n', '\r']);
        let start = offset;
        offset += line.len();
        if bare.starts_with(BEGIN_MARKER) {
            if begin.is_some() {
                view.problem = Some(
                    "This .gitignore has more than one block that Automatic manages. Sync the project to fix it, then edit it here."
                        .into(),
                );
                return view;
            }
            begin = Some(start);
        } else if bare.starts_with(END_MARKER) {
            match (begin, end) {
                (Some(_), None) => end = Some(offset),
                _ => {
                    view.problem = Some(
                        "This .gitignore has an end marker for Automatic's block in the wrong place. Sync the project to fix it, then edit it here."
                            .into(),
                    );
                    return view;
                }
            }
        }
    }
    match (begin, end) {
        (None, _) => {}
        (Some(_), None) => {
            view.problem = Some(
                "Automatic's block in this .gitignore has no end marker. Sync the project to fix it, then edit it here.".into(),
            );
        }
        (Some(b), Some(e)) => {
            view.before = text[..b].to_string();
            view.block = Some(text[b..e].to_string());
            view.after = text[e..].to_string();
        }
    }
    view
}

/// Read `<top>/.gitignore` for the editor. A link, a folder, a file past
/// [`MAX_GITIGNORE_BYTES`] and one that is not UTF-8 come back with a
/// `problem`.
pub(crate) fn read_gitignore(top: &Path) -> Result<GitignoreView, String> {
    let path = top.join(".gitignore");
    let problem = |why: String| GitignoreView {
        exists: true,
        before: String::new(),
        block: None,
        after: String::new(),
        problem: Some(why),
        hash: String::new(),
    };
    let meta = match std::fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(GitignoreView {
                exists: false,
                before: String::new(),
                block: None,
                after: String::new(),
                problem: None,
                hash: String::new(),
            })
        }
        Err(e) => return Err(format!("Could not read {}: {}", path.display(), e)),
    };
    if meta.file_type().is_symlink() {
        return Ok(problem("This .gitignore is a link. Automatic does not edit a file through a link.".into()));
    }
    if !meta.is_file() {
        return Ok(problem("This .gitignore is not a file.".into()));
    }
    let file = std::fs::File::open(&path).map_err(|e| format!("Could not read {}: {}", path.display(), e))?;
    let mut bytes = Vec::new();
    file.take(MAX_GITIGNORE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read {}: {}", path.display(), e))?;
    if bytes.len() > MAX_GITIGNORE_BYTES {
        return Ok(problem(format!(
            "This .gitignore is larger than {} KB. Edit it in your editor.",
            MAX_GITIGNORE_BYTES / 1024
        )));
    }
    match String::from_utf8(bytes) {
        Ok(text) => Ok(split_gitignore(&text)),
        Err(_) => Ok(problem("This .gitignore is not UTF-8 text. Edit it in your editor.".into())),
    }
}

/// The file the editor writes: `before`, the block, then `after`. Fails
/// when the user's text holds a marker line, which would make a second
/// block, or the result is too large.
pub(crate) fn compose_gitignore(before: &str, block: Option<&str>, after: &str) -> Result<String, String> {
    for part in [before, after] {
        if part.lines().any(is_marker) {
            return Err(format!(
                "Your text holds a line that starts with \"{BEGIN_MARKER}\" or \"{END_MARKER}\". Automatic uses those for its own block. Change that line."
            ));
        }
        if part.contains('\0') {
            return Err("A .gitignore cannot hold a NUL character.".into());
        }
    }
    let mut out = String::with_capacity(before.len() + after.len() + block.map_or(0, str::len) + 2);
    match block {
        Some(block) => {
            out.push_str(before);
            if !before.is_empty() && !before.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(block);
            if !after.is_empty() && !block.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(after);
        }
        None => {
            out.push_str(before);
            out.push_str(after);
        }
    }
    if out.len() > MAX_GITIGNORE_BYTES {
        return Err(format!("A .gitignore can be at most {} KB here.", MAX_GITIGNORE_BYTES / 1024));
    }
    Ok(out)
}

/// Write `text` to `path` through a new file beside it and a rename. The
/// new file is created fresh, so no link is followed, and takes the old
/// file's permissions.
fn replace_file(path: &Path, text: &str) -> Result<(), String> {
    let folder = path.parent().ok_or_else(|| format!("{} has no folder", path.display()))?;
    let temp = folder.join(format!(".gitignore.automatic-{}.tmp", uuid::Uuid::new_v4().simple()));
    let written = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|e| format!("Could not write {}: {}", temp.display(), e))?;
        file.write_all(text.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("Could not write {}: {}", temp.display(), e))?;
        if let Ok(meta) = std::fs::symlink_metadata(path) {
            if meta.is_file() {
                std::fs::set_permissions(&temp, meta.permissions())
                    .map_err(|e| format!("Could not set the permissions of {}: {}", temp.display(), e))?;
            }
        }
        std::fs::rename(&temp, path).map_err(|e| format!("Could not save {}: {}", path.display(), e))
    })();
    if written.is_err() {
        // The first error is the one to report; the new file may not exist.
        let _ = std::fs::remove_file(&temp);
    }
    written
}

impl GitRepo {
    /// The repository's top `.gitignore`, for the editor.
    pub fn gitignore(&self) -> Result<GitignoreView, String> {
        read_gitignore(&self.repo_paths()?.root)
    }
}

impl WriteRepo<'_> {
    /// Save the top `.gitignore` as `before`, Automatic's block, and
    /// `after`. `block` and `hash` are what the editor read: the save
    /// reads the file again and refuses when its block is no longer
    /// exactly that, when anything else in it changed, or when the file is
    /// one the editor will not change.
    pub fn save_gitignore(&self, before: &str, after: &str, block: Option<&str>, hash: &str) -> Result<(), String> {
        let top = self.top();
        let now = read_gitignore(top)?;
        if let Some(problem) = now.problem {
            return Err(problem);
        }
        if now.block.as_deref() != block {
            return Err(
                "Automatic's block in .gitignore changed while you were editing, so nothing was saved. Open the editor again."
                    .into(),
            );
        }
        if now.hash != hash {
            return Err(".gitignore changed while you were editing, so nothing was saved. Open the editor again.".into());
        }
        let text = compose_gitignore(before, block, after)?;
        replace_file(&top.join(".gitignore"), &text)
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    fn file(before: &str, after: &str) -> String {
        format!("{before}{BEGIN_MARKER}\r\n/CLAUDE.md\n{END_MARKER}\n{after}")
    }

    #[test]
    fn the_block_is_split_out_byte_for_byte() {
        let text = file("node_modules/\n\n", "\n*.log");
        let view = split_gitignore(&text);
        assert_eq!(view.problem, None);
        assert_eq!(view.before, "node_modules/\n\n");
        assert_eq!(view.block.as_deref(), Some(format!("{BEGIN_MARKER}\r\n/CLAUDE.md\n{END_MARKER}\n").as_str()));
        assert_eq!(view.after, "\n*.log");
        let back = compose_gitignore(&view.before, view.block.as_deref(), &view.after).unwrap();
        assert_eq!(back, text);
    }

    #[test]
    fn files_with_a_broken_block_are_not_edited() {
        assert!(split_gitignore(&format!("{BEGIN_MARKER}\nx\n")).problem.is_some());
        assert!(split_gitignore(&format!("{}{}", file("", ""), file("", ""))).problem.is_some());
        assert!(split_gitignore(&format!("{END_MARKER}\n")).problem.is_some());
        let plain = split_gitignore("a\nb\n");
        assert_eq!((plain.before.as_str(), plain.block, plain.problem), ("a\nb\n", None, None));
    }

    #[test]
    fn user_text_cannot_add_a_marker() {
        assert!(compose_gitignore(&format!("{BEGIN_MARKER}\n"), None, "").is_err());
        assert!(compose_gitignore("", Some("b\n"), &format!("x\n{END_MARKER}")).is_err());
        assert_eq!(compose_gitignore("a", Some("B\n"), "c").unwrap(), "a\nB\nc");
        assert_eq!(compose_gitignore("a", Some("B"), "c").unwrap(), "a\nB\nc");
    }
}
