//! Files the user attaches to a message.
//!
//! When the user sends a message, each attached file is copied into
//! `<automatic dir>/agent-sessions/attachments/<session id>/`. The agent
//! gets the copy's path in the message text, and images also go to it as
//! image input. Copying at send time means the agent reads the file as it
//! was sent, even if the original later changes or moves.
//!
//! Claude asks before it reads a file outside its project folder. Its
//! protocol answers those requests by itself when the path is inside this
//! session's attachments folder, using [`is_inside`].
//!
//! Every function takes the root folder as a parameter, so tests run
//! against a temporary folder.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;

/// The largest file that can be attached.
pub const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
/// The largest image that can be attached. Claude's API refuses larger
/// images. Codex gets the same limit, to keep one rule.
pub const MAX_IMAGE_BYTES: u64 = 5 * 1024 * 1024;
/// The longest copy name kept from the original file name, in characters.
const NAME_CHARS: usize = 120;
/// How many random prefixes to try before giving up on a free copy name.
const NAME_ATTEMPTS: usize = 8;

/// An image the agent gets as image input as well as a path.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    /// The MIME type, such as `image/png`.
    pub media_type: &'static str,
    /// The file's bytes in standard base64, for Claude's image blocks.
    pub data: String,
}

impl std::fmt::Debug for Image {
    // The data can be megabytes long, so it is never printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Image")
            .field("media_type", &self.media_type)
            .field("data_len", &self.data.len())
            .finish()
    }
}

/// One attached file, already copied into the session's folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    /// The original file name, shown to the user.
    pub name: String,
    /// The absolute path of the copy, given to the agent.
    pub path: PathBuf,
    /// Set when the file is a PNG, JPEG, GIF or WebP image.
    pub image: Option<Image>,
}

/// `<automatic dir>/agent-sessions/attachments`.
pub fn default_root() -> Result<PathBuf, String> {
    Ok(crate::core::get_automatic_dir()?.join("agent-sessions").join("attachments"))
}

/// The attachments folder of one session: `<root>/<session id>`. Refuses
/// an id that is not a UUID, so an id from the GUI cannot name a folder
/// outside `root`. Does not create the folder.
pub fn session_dir(root: &Path, session_id: &str) -> Result<PathBuf, String> {
    uuid::Uuid::parse_str(session_id).map_err(|_| format!("'{}' is not a session id", session_id))?;
    Ok(root.join(session_id))
}

/// The image type of `bytes`, from their first bytes, as a MIME type.
/// `None` for anything that is not a PNG, JPEG, GIF or WebP image.
pub fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// A file name that is safe to use inside the attachments folder. Path
/// separators, control characters and characters Windows refuses become
/// `_`. A leading dot becomes `_`, so the copy is never hidden and never
/// `.` or `..`. Long names are cut. An empty result becomes `file`.
pub fn sanitize_name(name: &str) -> String {
    let mut clean: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .take(NAME_CHARS)
        .collect();
    if clean.starts_with('.') {
        clean.replace_range(0..1, "_");
    }
    let clean = clean.trim().to_string();
    if clean.is_empty() {
        "file".to_string()
    } else {
        clean
    }
}

/// A file read from its source and checked, not yet copied.
struct Loaded {
    name: String,
    bytes: Vec<u8>,
    media_type: Option<&'static str>,
}

/// The name to show for `path` in messages: its last part, or the whole
/// path when it has none.
fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Read one source file and check it can be attached. Refuses a path
/// that is not absolute, a missing file, a folder, a link, a file over
/// [`MAX_FILE_BYTES`] and an image over [`MAX_IMAGE_BYTES`].
fn load(source: &str) -> Result<Loaded, String> {
    let path = Path::new(source);
    let name = display_name(path);
    if !path.is_absolute() {
        return Err(format!("Could not attach {}. Attach a file by its full path.", source));
    }
    let meta = fs::symlink_metadata(path).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => format!("Could not attach {}. The file no longer exists.", name),
        _ => format!("Could not attach {}: {}", name, e),
    })?;
    if meta.file_type().is_symlink() {
        return Err(format!("Could not attach {}. It is a link. Attach the file it points to instead.", name));
    }
    if meta.is_dir() {
        return Err(format!("Could not attach {}. It is a folder. Attach files only.", name));
    }
    if !meta.is_file() {
        return Err(format!("Could not attach {}. It is not an ordinary file.", name));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!("Could not attach {}. Files must be 20 MB or smaller.", name));
    }
    let file = File::open(path).map_err(|e| format!("Could not open {}: {}", name, e))?;
    if !same_file(&meta, &file) {
        return Err(format!("Could not attach {}. The file changed while it was being read.", name));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read {}: {}", name, e))?;
    // The file can grow between the size check and the read.
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("Could not attach {}. Files must be 20 MB or smaller.", name));
    }
    let media_type = sniff_image(&bytes);
    if media_type.is_some() && bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err(format!("Could not attach {}. Images must be 5 MB or smaller.", name));
    }
    Ok(Loaded { name, bytes, media_type })
}

/// Whether the opened `file` is the one `meta` describes. A link swapped
/// in after the check would open a different file.
#[cfg(unix)]
fn same_file(meta: &fs::Metadata, file: &File) -> bool {
    use std::os::unix::fs::MetadataExt;
    match file.metadata() {
        Ok(opened) => opened.is_file() && opened.dev() == meta.dev() && opened.ino() == meta.ino(),
        Err(_) => false,
    }
}

/// Whether the opened `file` is an ordinary file. Windows has no inode
/// number in std to compare.
#[cfg(not(unix))]
fn same_file(_meta: &fs::Metadata, file: &File) -> bool {
    file.metadata().map(|m| m.is_file()).unwrap_or(false)
}

/// Write `bytes` to a new file in `dir` named `<random>-<name>`. Never
/// replaces an existing file: a taken name gets a new prefix.
fn write_copy(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let clean = sanitize_name(name);
    for _ in 0..NAME_ATTEMPTS {
        let prefix = &uuid::Uuid::new_v4().simple().to_string()[..8];
        let path = dir.join(format!("{}-{}", prefix, clean));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(bytes)
                    .map_err(|e| format!("Could not copy {}: {}", name, e))?;
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Could not copy {}: {}", name, e)),
        }
    }
    Err(format!("Could not copy {}. No free file name was found.", name))
}

/// Copy each file in `sources` (absolute paths) into the session's
/// attachments folder under `root`, creating the folder. Every source is
/// read and checked first, so one bad file copies nothing. Returns the
/// copies in the order given.
pub fn copy_into_session(root: &Path, session_id: &str, sources: &[String]) -> Result<Vec<Attachment>, String> {
    if sources.is_empty() {
        return Ok(Vec::new());
    }
    let dir = session_dir(root, session_id)?;
    let loaded = sources.iter().map(|s| load(s)).collect::<Result<Vec<_>, _>>()?;
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create {}: {}", dir.display(), e))?;
    loaded
        .into_iter()
        .map(|file| {
            let path = write_copy(&dir, &file.name, &file.bytes)?;
            let image = file.media_type.map(|media_type| Image {
                media_type,
                data: STANDARD.encode(&file.bytes),
            });
            Ok(Attachment { name: file.name, path, image })
        })
        .collect()
}

/// `text` followed by the path of each attachment's copy, so the agent
/// can open files it cannot take as image input. `text` alone when there
/// are none.
pub fn text_with_paths(text: &str, attachments: &[Attachment]) -> String {
    if attachments.is_empty() {
        return text.to_string();
    }
    let list = attachments
        .iter()
        .map(|a| format!("- {}", a.path.display()))
        .collect::<Vec<_>>()
        .join("\n");
    format!("{}\n\nThe user attached these files:\n{}", text, list)
}

/// Whether `target` is `dir` or inside it, once both are resolved. Links
/// and `..` are resolved first, so neither can lead out. Components are
/// compared, so `<dir>-other` is not inside `<dir>`. A relative or missing
/// `target`, or a missing `dir`, is not inside.
pub fn is_inside(dir: &Path, target: &Path) -> bool {
    if !target.is_absolute() {
        return false;
    }
    let (Ok(dir), Ok(target)) = (dir.canonicalize(), target.canonicalize()) else {
        return false;
    };
    target.starts_with(&dir)
}

/// Whether a glob `pattern` stays inside the folder it is applied to: it
/// is relative and has no `..` part.
pub fn is_contained_pattern(pattern: &str) -> bool {
    if pattern.starts_with('/') || pattern.starts_with('\\') || pattern.starts_with('~') {
        return false;
    }
    if Path::new(pattern).is_absolute() || Path::new(pattern).has_root() {
        return false;
    }
    // Split on both separators: a pattern is text, not a native path.
    if pattern.split(['/', '\\']).any(|part| part == "..") {
        return false;
    }
    !Path::new(pattern)
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_) | Component::RootDir))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SESSION: &str = "0b5c2f9e-6a51-4d55-9f1a-0c2a4c8e9b11";
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

    fn write(dir: &Path, name: &str, bytes: &[u8]) -> String {
        let path = dir.join(name);
        fs::write(&path, bytes).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn sniffs_each_image_type_and_nothing_else() {
        assert_eq!(sniff_image(PNG), Some("image/png"));
        assert_eq!(sniff_image(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(sniff_image(b"GIF89a..."), Some("image/gif"));
        assert_eq!(sniff_image(b"GIF87a..."), Some("image/gif"));
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WAVEfmt "), None);
        assert_eq!(sniff_image(b"hello"), None);
        assert_eq!(sniff_image(b""), None);
    }

    #[test]
    fn session_dir_refuses_an_id_that_is_not_a_uuid() {
        let root = Path::new("/r");
        assert_eq!(session_dir(root, SESSION).unwrap(), root.join(SESSION));
        assert!(session_dir(root, "../x").is_err());
        assert!(session_dir(root, "").is_err());
    }

    #[test]
    fn sanitize_name_removes_separators_and_leading_dots() {
        assert_eq!(sanitize_name("notes.txt"), "notes.txt");
        assert_eq!(sanitize_name("a/b\\c:d"), "a_b_c_d");
        assert_eq!(sanitize_name(".env"), "_env");
        assert_eq!(sanitize_name(".."), "_.");
        assert_eq!(sanitize_name("line\nbreak"), "line_break");
        assert_eq!(sanitize_name(""), "file");
        assert_eq!(sanitize_name(&"x".repeat(500)).chars().count(), NAME_CHARS);
    }

    #[test]
    fn copies_files_with_a_prefix_and_keeps_same_names_apart() {
        let sources = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let a = write(sources.path(), "notes.txt", b"one");
        let b = write(other.path(), "notes.txt", b"two");
        let img = write(sources.path(), "shot.png", PNG);

        let copies = copy_into_session(root.path(), SESSION, &[a, b, img]).unwrap();

        assert_eq!(copies.len(), 3);
        let dir = root.path().join(SESSION);
        for copy in &copies {
            assert_eq!(copy.path.parent().unwrap(), dir);
            let file = copy.path.file_name().unwrap().to_str().unwrap();
            let (prefix, rest) = file.split_once('-').unwrap();
            assert_eq!(prefix.len(), 8);
            assert_eq!(rest, copy.name);
        }
        assert_ne!(copies[0].path, copies[1].path);
        assert_eq!(fs::read(&copies[0].path).unwrap(), b"one");
        assert_eq!(fs::read(&copies[1].path).unwrap(), b"two");
        assert_eq!(copies[0].image, None);
        let image = copies[2].image.as_ref().unwrap();
        assert_eq!(image.media_type, "image/png");
        assert_eq!(STANDARD.decode(&image.data).unwrap(), PNG);
    }

    #[test]
    fn no_sources_creates_nothing() {
        let root = tempfile::tempdir().unwrap();
        assert!(copy_into_session(root.path(), SESSION, &[]).unwrap().is_empty());
        assert!(!root.path().join(SESSION).exists());
    }

    fn refusal(root: &Path, source: String) -> String {
        let err = copy_into_session(root, SESSION, &[source]).unwrap_err();
        assert!(!root.join(SESSION).exists(), "nothing is copied on refusal");
        err
    }

    #[test]
    fn refuses_a_relative_path() {
        let root = tempfile::tempdir().unwrap();
        assert!(refusal(root.path(), "notes.txt".into()).contains("full path"));
    }

    #[test]
    fn refuses_a_missing_file() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("gone.txt").to_string_lossy().into_owned();
        assert!(refusal(root.path(), missing).contains("no longer exists"));
    }

    #[test]
    fn refuses_a_folder() {
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        assert!(refusal(root.path(), sources.path().to_string_lossy().into_owned()).contains("folder"));
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_link() {
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        let target = write(sources.path(), "real.txt", b"x");
        let link = sources.path().join("link.txt");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(refusal(root.path(), link.to_string_lossy().into_owned()).contains("link"));
    }

    #[test]
    fn refuses_a_file_over_20_mb() {
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        let path = sources.path().join("big.bin");
        File::create(&path).unwrap().set_len(MAX_FILE_BYTES + 1).unwrap();
        assert!(refusal(root.path(), path.to_string_lossy().into_owned()).contains("20 MB"));
    }

    #[test]
    fn refuses_an_image_over_5_mb_but_not_a_plain_file() {
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        let mut big = PNG.to_vec();
        big.resize(MAX_IMAGE_BYTES as usize + 1, 0);
        let image = write(sources.path(), "big.png", &big);
        assert!(refusal(root.path(), image).contains("5 MB"));

        big[0] = b'x';
        let plain = write(sources.path(), "big.dat", &big);
        assert!(copy_into_session(root.path(), SESSION, &[plain]).is_ok());
    }

    #[test]
    fn one_bad_file_copies_none() {
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        let good = write(sources.path(), "ok.txt", b"x");
        let err = copy_into_session(root.path(), SESSION, &[good, "relative.txt".into()]).unwrap_err();
        assert!(err.contains("relative.txt"));
        assert!(!root.path().join(SESSION).exists());
    }

    #[test]
    fn text_lists_the_copy_paths() {
        let attachments = vec![
            Attachment { name: "a.txt".into(), path: PathBuf::from("/x/1-a.txt"), image: None },
            Attachment { name: "b.png".into(), path: PathBuf::from("/x/2-b.png"), image: None },
        ];
        assert_eq!(text_with_paths("hi", &[]), "hi");
        assert_eq!(
            text_with_paths("hi", &attachments),
            "hi\n\nThe user attached these files:\n- /x/1-a.txt\n- /x/2-b.png"
        );
    }

    #[test]
    fn is_inside_accepts_files_in_the_folder_only() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(SESSION);
        fs::create_dir_all(&dir).unwrap();
        let inside = write(&dir, "a.txt", b"x");
        let outside = write(root.path(), "b.txt", b"x");

        assert!(is_inside(&dir, Path::new(&inside)));
        assert!(is_inside(&dir, &dir));
        assert!(!is_inside(&dir, Path::new(&outside)));
        // `..` that leads back out.
        assert!(!is_inside(&dir, &dir.join("..").join("b.txt")));
        // A missing file or a relative path.
        assert!(!is_inside(&dir, &dir.join("missing.txt")));
        assert!(!is_inside(&dir, Path::new("a.txt")));
        // A missing folder holds nothing.
        assert!(!is_inside(&root.path().join("nope"), Path::new(&inside)));
    }

    #[test]
    fn is_inside_refuses_a_sibling_folder_with_the_same_prefix() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("abc");
        let evil = root.path().join("abc-evil");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&evil).unwrap();
        let file = write(&evil, "x.txt", b"x");
        assert!(!is_inside(&dir, Path::new(&file)));
    }

    #[cfg(unix)]
    #[test]
    fn is_inside_refuses_a_link_that_points_out() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(SESSION);
        fs::create_dir_all(&dir).unwrap();
        let secret = write(root.path(), "secret.txt", b"x");
        let link = dir.join("link.txt");
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        assert!(!is_inside(&dir, &link));
        let folder_link = dir.join("up");
        std::os::unix::fs::symlink(root.path(), &folder_link).unwrap();
        assert!(!is_inside(&dir, &folder_link.join("secret.txt")));
    }

    #[test]
    fn contained_patterns_are_relative_without_parent_parts() {
        assert!(is_contained_pattern("*.txt"));
        assert!(is_contained_pattern("**/*.rs"));
        assert!(is_contained_pattern("a..b/*"));
        assert!(!is_contained_pattern("../*"));
        assert!(!is_contained_pattern("a/../../*"));
        assert!(!is_contained_pattern("..\\*"));
        assert!(!is_contained_pattern("/etc/*"));
        assert!(!is_contained_pattern("~/x"));
    }
}
