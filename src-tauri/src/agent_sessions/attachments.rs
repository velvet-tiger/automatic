//! Files the user attaches to a message.
//!
//! When the user sends a message, each attached file is copied into
//! `<automatic dir>/agent-sessions/attachments/<session id>/`. The agent
//! gets the copy's path in the message text, and images also go to it as
//! image input. Copying at send time means the agent reads the file as it
//! was sent, even if the original later changes or moves.
//!
//! Only files the user offered can be attached: files dropped on the
//! window or picked in the file dialog. [`OfferedFiles`] keeps those
//! paths, so script in the page cannot attach a file the user never chose.
//! The Context Rail can also offer a file from the project's docs, after
//! the backend resolved it; such a file is resolved again when it is sent.
//!
//! Claude asks before it reads a file outside its project folder. Its
//! protocol answers those requests by itself when the path is inside this
//! session's attachments folder, using [`resolve_inside`].
//!
//! Every function takes the root folder as a parameter, so tests run
//! against a temporary folder.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;

/// The largest file that can be attached.
pub const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;
/// The largest image sent as image input, measured as base64. It is the
/// lowest limit among the services Claude runs on. A larger image is still
/// attached, but the agent gets only its path and opens the copy itself.
/// Every agent gets the same limit, to keep one rule.
pub const MAX_IMAGE_BASE64_BYTES: u64 = 5 * 1024 * 1024;
/// The most files one message can carry.
pub const MAX_FILES: usize = 20;
/// The most bytes all of one message's files can add up to.
pub const MAX_TOTAL_BYTES: u64 = 250 * 1024 * 1024;
/// The most file bytes one message sends as image input, which keeps the
/// request to the agent small enough. Images past it go by path only.
const MAX_INLINE_IMAGE_BYTES: u64 = 50 * 1024 * 1024;
/// The longest copy name kept from the original file name, in characters.
const NAME_CHARS: usize = 120;
/// How many random prefixes to try before giving up on a free copy name.
const NAME_ATTEMPTS: usize = 8;
/// Enough leading bytes to tell each image type apart.
const SNIFF_BYTES: usize = 12;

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
    /// Set when the file is a PNG, JPEG, GIF or WebP image small enough to
    /// send as image input.
    pub image: Option<Image>,
}

/// The files the user offered in this run of the app, by dropping them on
/// the window or picking them in the file dialog, and the project files the
/// Context Rail offered. Held in Tauri state.
#[derive(Debug, Default)]
pub struct OfferedFiles {
    paths: Mutex<HashSet<PathBuf>>,
    /// Files the rail offered from a project's docs, each with the canonical
    /// project folder it was resolved in. The folder can change after the
    /// offer, so these are resolved again when the message is sent.
    project_docs: Mutex<HashMap<PathBuf, PathBuf>>,
}

impl OfferedFiles {
    /// Remember `paths` as offered by the user.
    pub fn offer<I: IntoIterator<Item = PathBuf>>(&self, paths: I) {
        self.paths.lock().unwrap().extend(paths);
    }

    /// Remember `path`, which the rail resolved inside `project_root`. It is
    /// kept apart from user-offered files, so it is checked again with
    /// [`recheck_project_docs`] before it is copied.
    pub fn offer_project_doc(&self, path: PathBuf, project_root: PathBuf) {
        self.project_docs.lock().unwrap().insert(path, project_root);
    }

    /// The project folder each of `sources` was offered from by the rail.
    /// Sources the user offered themselves are left out.
    pub fn project_doc_roots(&self, sources: &[String]) -> Vec<(String, PathBuf)> {
        let docs = self.project_docs.lock().unwrap();
        sources
            .iter()
            .filter_map(|s| docs.get(Path::new(s.as_str())).map(|root| (s.clone(), root.clone())))
            .collect()
    }

    /// Refuses the first of `sources` the user or the rail did not offer.
    pub fn check(&self, sources: &[String]) -> Result<(), String> {
        let offered = self.paths.lock().unwrap();
        let docs = self.project_docs.lock().unwrap();
        match sources
            .iter()
            .find(|s| !offered.contains(Path::new(s.as_str())) && !docs.contains_key(Path::new(s.as_str())))
        {
            Some(source) => Err(format!(
                "Could not attach {}. Drop the file on the window or pick it with Attach.",
                display_name(Path::new(source))
            )),
            None => Ok(()),
        }
    }
}

/// Resolve each rail-offered file again in the project folder recorded with
/// its offer, with the same rules as when it was offered: no link in any
/// part of the path, and inside the canonical project folder. Refuses a file
/// that no longer resolves to the same path, for example because a folder on
/// its path was swapped for a link after the offer. Reads the file system.
pub fn recheck_project_docs(docs: &[(String, PathBuf)]) -> Result<(), String> {
    for (source, root) in docs {
        let path = Path::new(source);
        let relative = path
            .strip_prefix(root)
            .map_err(|_| format!("Could not attach {}. It is no longer inside its project folder.", display_name(path)))?;
        let relative = relative
            .to_str()
            .ok_or_else(|| format!("Could not attach {}. Its path is not valid text.", display_name(path)))?;
        let resolved = crate::agent_sessions::rail::resolve_project_doc(root, relative)?;
        if resolved != path {
            return Err(format!("Could not attach {}. It changed after it was attached.", display_name(path)));
        }
    }
    Ok(())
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

/// Delete one session's attachment copies. A folder that is already gone
/// is not an error. The folder is removed without following links in it.
pub fn remove_session(root: &Path, session_id: &str) -> Result<(), String> {
    let dir = session_dir(root, session_id)?;
    match fs::remove_dir_all(&dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Could not delete {}: {}", dir.display(), e)),
    }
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
    } else if bytes.len() >= SNIFF_BYTES && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Whether an image of `len` bytes is within [`MAX_IMAGE_BASE64_BYTES`]
/// once base64 encoded, which makes it about a third larger.
pub fn image_fits(len: u64) -> bool {
    len.div_ceil(3) * 4 <= MAX_IMAGE_BASE64_BYTES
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

/// The name to show for `path` in messages: its last part, or the whole
/// path when it has none.
fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

const FILE_TOO_LARGE: &str = "Files must be 100 MB or smaller.";
const TOTAL_TOO_LARGE: &str = "The attached files add up to more than 250 MB. Attach fewer files.";

/// The checks that need only the file's metadata: an absolute path to an
/// ordinary file, not a link or a folder, within [`MAX_FILE_BYTES`].
/// Returns the metadata and the name to show.
fn check_metadata(source: &str) -> Result<(fs::Metadata, String), String> {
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
        return Err(format!("Could not attach {}. {}", name, FILE_TOO_LARGE));
    }
    Ok((meta, name))
}

/// Open `source` and check it is the file `meta` describes.
fn open_checked(source: &str, meta: &fs::Metadata, name: &str) -> Result<File, String> {
    let file = File::open(source).map_err(|e| format!("Could not open {}: {}", name, e))?;
    if !same_file(meta, &file) {
        return Err(format!("Could not attach {}. The file changed while it was being read.", name));
    }
    Ok(file)
}

/// Check that `sources` can be attached, without copying them. Refuses
/// more than [`MAX_FILES`] files and more than [`MAX_TOTAL_BYTES`] in all
/// before opening any file. Then refuses a path that is not absolute, a
/// missing file, a folder, a link, a file over [`MAX_FILE_BYTES`] and a
/// file that cannot be opened.
pub fn check_sources(sources: &[String]) -> Result<(), String> {
    if sources.len() > MAX_FILES {
        return Err(format!("Attach at most {} files to one message.", MAX_FILES));
    }
    let checked = sources
        .iter()
        .map(|s| check_metadata(s))
        .collect::<Result<Vec<_>, _>>()?;
    if checked.iter().map(|(meta, _)| meta.len()).sum::<u64>() > MAX_TOTAL_BYTES {
        return Err(TOTAL_TOO_LARGE.into());
    }
    for (source, (meta, name)) in sources.iter().zip(&checked) {
        open_checked(source, meta, name)?;
    }
    Ok(())
}

/// A file read from its source and checked, not yet copied.
struct Loaded {
    name: String,
    bytes: Vec<u8>,
    media_type: Option<&'static str>,
}

/// Read one source file, checking it again as it is read: the file can
/// change after [`check_sources`].
fn load(source: &str) -> Result<Loaded, String> {
    let (meta, name) = check_metadata(source)?;
    let file = open_checked(source, &meta, &name)?;
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read {}: {}", name, e))?;
    // The file can grow between the size check and the read.
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("Could not attach {}. {}", name, FILE_TOO_LARGE));
    }
    let media_type = sniff_image(&bytes);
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

/// Create the session's folder, readable by this user only, under a root
/// that other users cannot change.
fn create_private_dir(root: &Path, dir: &Path) -> Result<(), String> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        builder.mode(0o700);
        builder.create(dir).map_err(|e| format!("Could not create {}: {}", dir.display(), e))?;
        // An existing folder keeps its mode, so set it.
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("Could not protect {}: {}", dir.display(), e))?;
        let root_mode = fs::metadata(root)
            .map_err(|e| format!("Could not read {}: {}", root.display(), e))?
            .permissions()
            .mode();
        if root_mode & 0o022 != 0 {
            return Err(format!(
                "Other users can change {}. Remove their write access, then send again.",
                root.display()
            ));
        }
    }
    #[cfg(not(unix))]
    {
        let _ = root;
        builder.create(dir).map_err(|e| format!("Could not create {}: {}", dir.display(), e))?;
    }
    Ok(())
}

/// Write `bytes` to a new file in `dir` named `<random>-<name>`, readable
/// by this user only. Never replaces an existing file: a taken name gets
/// a new prefix.
fn write_copy(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let clean = sanitize_name(name);
    for _ in 0..NAME_ATTEMPTS {
        let prefix = &uuid::Uuid::new_v4().simple().to_string()[..8];
        let path = dir.join(format!("{}-{}", prefix, clean));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(mut file) => {
                if let Err(e) = file.write_all(bytes) {
                    let _ = fs::remove_file(&path);
                    return Err(format!("Could not copy {}: {}", name, e));
                }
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
/// checked with [`check_sources`] and read first, so one bad file copies
/// nothing. Returns the copies in the order given. A copy that fails
/// removes the copies made before it.
pub fn copy_into_session(root: &Path, session_id: &str, sources: &[String]) -> Result<Vec<Attachment>, String> {
    if sources.is_empty() {
        return Ok(Vec::new());
    }
    let dir = session_dir(root, session_id)?;
    check_sources(sources)?;
    let loaded = sources.iter().map(|s| load(s)).collect::<Result<Vec<_>, _>>()?;
    if loaded.iter().map(|f| f.bytes.len() as u64).sum::<u64>() > MAX_TOTAL_BYTES {
        return Err(TOTAL_TOO_LARGE.into());
    }
    create_private_dir(root, &dir)?;
    let mut copies = Vec::with_capacity(loaded.len());
    let mut inline_bytes = 0;
    for file in loaded {
        let path = match write_copy(&dir, &file.name, &file.bytes) {
            Ok(path) => path,
            Err(e) => {
                remove_copies(&copies);
                return Err(e);
            }
        };
        let len = file.bytes.len() as u64;
        let inline = image_fits(len) && inline_bytes + len <= MAX_INLINE_IMAGE_BYTES;
        let image = file.media_type.filter(|_| inline).map(|media_type| Image {
            media_type,
            data: STANDARD.encode(&file.bytes),
        });
        if image.is_some() {
            inline_bytes += len;
        }
        copies.push(Attachment { name: file.name, path, image });
    }
    Ok(copies)
}

/// Delete the copies of `attachments`, for a message that was not sent.
/// A copy that cannot be deleted is logged and left.
pub fn remove_copies(attachments: &[Attachment]) {
    for attachment in attachments {
        match fs::remove_file(&attachment.path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => eprintln!(
                "[automatic] could not delete the attachment copy {}: {}",
                attachment.path.display(),
                e
            ),
        }
    }
}

/// `text` followed by the path of each attachment's copy, so the agent
/// can open files it cannot take as image input. `text` alone when there
/// are none, and the list alone when `text` is blank.
pub fn text_with_paths(text: &str, attachments: &[Attachment]) -> String {
    if attachments.is_empty() {
        return text.to_string();
    }
    let list = attachments
        .iter()
        .map(|a| format!("- {}", a.path.display()))
        .collect::<Vec<_>>()
        .join("\n");
    if text.trim().is_empty() {
        return format!("The user attached these files:\n{}", list);
    }
    format!("{}\n\nThe user attached these files:\n{}", text, list)
}

/// The resolved form of `target` when it is `dir` or inside it, else
/// `None`. Links are resolved, so none can lead out. A `..` part is
/// refused outright, because tools fold it as text while the system
/// resolves links first, and the two can disagree. Components are
/// compared, so `<dir>-other` is not inside `<dir>`. A relative or
/// missing `target`, or a missing `dir`, is not inside.
pub fn resolve_inside(dir: &Path, target: &Path) -> Option<PathBuf> {
    if !target.is_absolute() || target.components().any(|c| c == Component::ParentDir) {
        return None;
    }
    let (Ok(dir), Ok(target)) = (dir.canonicalize(), target.canonicalize()) else {
        return None;
    };
    target.starts_with(&dir).then_some(target)
}

/// The bytes of a sent message's copy at `path`. Refuses a path that is not
/// inside the attachments folder `root`, so the page cannot read any other
/// file through it.
pub fn read_copy(root: &Path, path: &str) -> Result<Vec<u8>, String> {
    Ok(load_copy(root, path)?.bytes)
}

/// The image at `path` as a `data:` URL, or `None` when the file is not a
/// PNG, JPEG, GIF or WebP image. `path` is a copy inside `root`, or any file
/// when `offered` says the user or the rail offered it.
pub fn preview(root: &Path, path: &str, offered: bool) -> Result<Option<String>, String> {
    let file = if offered { load(path)? } else { load_copy(root, path)? };
    Ok(file
        .media_type
        .map(|media_type| format!("data:{};base64,{}", media_type, STANDARD.encode(&file.bytes))))
}

/// Read the copy at `path`, which must be inside `root`.
fn load_copy(root: &Path, path: &str) -> Result<Loaded, String> {
    let name = display_name(Path::new(path));
    let resolved = resolve_inside(root, Path::new(path))
        .ok_or_else(|| format!("Could not open {}. Automatic no longer has a copy of it.", name))?;
    let resolved = resolved
        .to_str()
        .ok_or_else(|| format!("Could not open {}. Its path is not valid text.", name))?;
    load(resolved)
}

/// Whether a glob `pattern` stays inside the folder it is applied to. Only
/// plain patterns pass: letters, digits, spaces and `* . - _ /`, relative,
/// with no `..` part. Braces, classes, `!` and `~` are refused, because
/// how the agent expands them is not known.
pub fn is_contained_pattern(pattern: &str) -> bool {
    !pattern.is_empty()
        && !pattern.starts_with('/')
        && pattern
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '*' | '.' | '-' | '_' | '/' | ' '))
        && !pattern.split('/').any(|part| part == "..")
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
    fn previews_and_reads_only_copies_or_offered_files() {
        let sources = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let shot = write(sources.path(), "shot.png", PNG);
        let notes = write(sources.path(), "notes.txt", b"one");
        let copies = copy_into_session(root.path(), SESSION, &[shot.clone(), notes]).unwrap();
        let copy = |i: usize| copies[i].path.to_str().unwrap();
        let url = format!("data:image/png;base64,{}", STANDARD.encode(PNG));

        assert_eq!(preview(root.path(), copy(0), false).unwrap(), Some(url.clone()));
        assert_eq!(preview(root.path(), copy(1), false).unwrap(), None);
        assert_eq!(read_copy(root.path(), copy(1)).unwrap(), b"one");

        // A file outside the folder needs an offer, and can never be saved.
        assert!(preview(root.path(), &shot, false).is_err());
        assert_eq!(preview(root.path(), &shot, true).unwrap(), Some(url));
        assert!(read_copy(root.path(), &shot).is_err());
        let climb = format!("{}/../{}", root.path().display(), "x.png");
        assert!(read_copy(root.path(), &climb).is_err());
        #[cfg(unix)]
        {
            let link = root.path().join(SESSION).join("link.png");
            std::os::unix::fs::symlink(&shot, &link).unwrap();
            assert!(read_copy(root.path(), link.to_str().unwrap()).is_err());
        }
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
        // Standard base64, as the Claude image block takes it.
        assert_eq!(image.data, "iVBORw0KGgpyZXN0");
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
    fn refuses_a_file_over_100_mb() {
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        let path = sources.path().join("big.bin");
        File::create(&path).unwrap().set_len(MAX_FILE_BYTES + 1).unwrap();
        assert!(refusal(root.path(), path.to_string_lossy().into_owned()).contains("100 MB"));
    }

    #[test]
    fn the_image_limit_is_5_mb_of_base64() {
        // 3,932,160 bytes encode to exactly 5 MB of base64.
        assert!(image_fits(3_932_160));
        assert!(!image_fits(3_932_161));
    }

    #[test]
    fn sends_an_image_over_the_inline_limit_by_path_only() {
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        let mut big = PNG.to_vec();
        big.resize(3_932_160, 0);
        let fits = write(sources.path(), "fits.png", &big);
        let copies = copy_into_session(root.path(), SESSION, &[fits]).unwrap();
        assert_eq!(copies[0].image.as_ref().unwrap().data.len() as u64, MAX_IMAGE_BASE64_BYTES);
        fs::remove_dir_all(root.path().join(SESSION)).unwrap();

        big.push(0);
        let image = write(sources.path(), "big.png", &big);
        let copies = copy_into_session(root.path(), SESSION, &[image]).unwrap();
        assert_eq!(copies[0].image, None);
        assert_eq!(fs::read(&copies[0].path).unwrap(), big);
        assert!(text_with_paths("look", &copies).contains(copies[0].path.to_str().unwrap()));
    }

    #[test]
    fn images_past_the_inline_total_go_by_path_only() {
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        let mut big = PNG.to_vec();
        big.resize(3_932_160, 0);
        let files: Vec<String> = (0..14).map(|i| write(sources.path(), &format!("{}.png", i), &big)).collect();
        let copies = copy_into_session(root.path(), SESSION, &files).unwrap();
        // 13 images of 3.75 MB come to 48.75 MB. The next one passes 50 MB.
        assert!(copies[..13].iter().all(|c| c.image.is_some()));
        assert_eq!(copies[13].image, None);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_rail_file_whose_parent_folder_became_a_link_after_the_offer() {
        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::create_dir_all(project.path().join("docs")).unwrap();
        fs::write(project.path().join("docs/plan.md"), "plan").unwrap();
        fs::write(outside.path().join("plan.md"), "secret").unwrap();
        let root = fs::canonicalize(project.path()).unwrap();
        let path = crate::agent_sessions::rail::resolve_project_doc(&root, "docs/plan.md").unwrap();
        let source = path.to_string_lossy().into_owned();

        let offered = OfferedFiles::default();
        offered.offer_project_doc(path.clone(), root.clone());
        offered.check(std::slice::from_ref(&source)).unwrap();
        let docs = offered.project_doc_roots(std::slice::from_ref(&source));
        assert_eq!(docs, vec![(source.clone(), root.clone())]);
        recheck_project_docs(&docs).unwrap();

        // The same path now leads through a link to a file outside the project.
        fs::remove_dir_all(root.join("docs")).unwrap();
        std::os::unix::fs::symlink(outside.path(), root.join("docs")).unwrap();
        let err = recheck_project_docs(&docs).unwrap_err();
        assert!(err.contains("link"), "{}", err);
    }

    #[test]
    fn a_rail_offer_is_not_a_user_offer() {
        let offered = OfferedFiles::default();
        offered.offer([PathBuf::from("/dropped/a.txt")]);
        offered.offer_project_doc(PathBuf::from("/proj/docs/b.md"), PathBuf::from("/proj"));
        let sources = vec!["/dropped/a.txt".to_string(), "/proj/docs/b.md".to_string()];
        assert!(offered.check(&sources).is_ok());
        // Only the rail's file is resolved again before sending.
        assert_eq!(
            offered.project_doc_roots(&sources),
            vec![("/proj/docs/b.md".to_string(), PathBuf::from("/proj"))]
        );
    }

    #[test]
    fn refuses_more_than_20_files_before_reading_any() {
        let root = tempfile::tempdir().unwrap();
        // None of these exist: the count is checked first.
        let sources: Vec<String> = (0..=MAX_FILES).map(|i| format!("/nowhere/{}.txt", i)).collect();
        let err = copy_into_session(root.path(), SESSION, &sources).unwrap_err();
        assert!(err.contains("at most 20 files"), "{}", err);
    }

    #[test]
    fn refuses_more_than_250_mb_in_all() {
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        let files: Vec<String> = (0..3)
            .map(|i| {
                let path = sources.path().join(format!("{}.bin", i));
                File::create(&path).unwrap().set_len(90 * 1024 * 1024).unwrap();
                path.to_string_lossy().into_owned()
            })
            .collect();
        let err = copy_into_session(root.path(), SESSION, &files).unwrap_err();
        assert!(err.contains("250 MB"), "{}", err);
        assert!(!root.path().join(SESSION).exists());
    }

    #[test]
    fn check_sources_copies_nothing() {
        let sources = tempfile::tempdir().unwrap();
        let ok = write(sources.path(), "ok.txt", b"x");
        assert!(check_sources(std::slice::from_ref(&ok)).is_ok());
        assert!(check_sources(&[sources.path().to_string_lossy().into_owned()]).is_err());
    }

    #[test]
    fn only_offered_files_pass() {
        let offered = OfferedFiles::default();
        offered.offer([PathBuf::from("/a/x.txt")]);
        assert!(offered.check(&["/a/x.txt".into()]).is_ok());
        assert!(offered.check(&[]).is_ok());
        let err = offered.check(&["/a/x.txt".into(), "/Users/me/.ssh/id_rsa".into()]).unwrap_err();
        assert!(err.contains("id_rsa") && err.contains("Attach"), "{}", err);
    }

    #[cfg(unix)]
    #[test]
    fn copies_are_private_to_the_user() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        let file = write(sources.path(), "key.txt", b"x");
        let copies = copy_into_session(root.path(), SESSION, &[file]).unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&root.path().join(SESSION)), 0o700);
        assert_eq!(mode(&copies[0].path), 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_root_other_users_can_change() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o777)).unwrap();
        let sources = tempfile::tempdir().unwrap();
        let file = write(sources.path(), "a.txt", b"x");
        let err = copy_into_session(root.path(), SESSION, &[file]).unwrap_err();
        assert!(err.contains("Other users"), "{}", err);
    }

    #[test]
    fn remove_copies_deletes_the_files() {
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        let file = write(sources.path(), "a.txt", b"x");
        let copies = copy_into_session(root.path(), SESSION, &[file]).unwrap();
        remove_copies(&copies);
        assert!(!copies[0].path.exists());
        // A second call finds nothing to delete and is fine.
        remove_copies(&copies);
    }

    #[test]
    fn remove_session_deletes_its_folder_and_accepts_a_missing_one() {
        let root = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        let file = write(sources.path(), "a.txt", b"x");
        let copies = copy_into_session(root.path(), SESSION, &[file]).unwrap();
        remove_session(root.path(), SESSION).unwrap();
        assert!(!copies[0].path.exists());
        assert!(!root.path().join(SESSION).exists());
        remove_session(root.path(), SESSION).unwrap();
        assert!(remove_session(root.path(), "../x").is_err());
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
        assert_eq!(
            text_with_paths("  ", &attachments),
            "The user attached these files:\n- /x/1-a.txt\n- /x/2-b.png"
        );
    }

    #[test]
    fn resolve_inside_accepts_files_in_the_folder_only() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(SESSION);
        fs::create_dir_all(&dir).unwrap();
        let inside = write(&dir, "a.txt", b"x");
        let outside = write(root.path(), "b.txt", b"x");

        let resolved = resolve_inside(&dir, Path::new(&inside)).unwrap();
        assert_eq!(resolved, Path::new(&inside).canonicalize().unwrap());
        assert!(resolve_inside(&dir, &dir).is_some());
        assert!(resolve_inside(&dir, Path::new(&outside)).is_none());
        // Any `..` part, even one that stays inside.
        assert!(resolve_inside(&dir, &dir.join("..").join("b.txt")).is_none());
        assert!(resolve_inside(&dir, &dir.join("..").join(SESSION).join("a.txt")).is_none());
        // A missing file or a relative path.
        assert!(resolve_inside(&dir, &dir.join("missing.txt")).is_none());
        assert!(resolve_inside(&dir, Path::new("a.txt")).is_none());
        // A missing folder holds nothing.
        assert!(resolve_inside(&root.path().join("nope"), Path::new(&inside)).is_none());
    }

    #[test]
    fn resolve_inside_refuses_a_sibling_folder_with_the_same_prefix() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("abc");
        let evil = root.path().join("abc-evil");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&evil).unwrap();
        let file = write(&evil, "x.txt", b"x");
        assert!(resolve_inside(&dir, Path::new(&file)).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn resolve_inside_refuses_a_link_that_points_out() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(SESSION);
        fs::create_dir_all(&dir).unwrap();
        let secret = write(root.path(), "secret.txt", b"x");
        let link = dir.join("link.txt");
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        assert!(resolve_inside(&dir, &link).is_none());
        let folder_link = dir.join("up");
        std::os::unix::fs::symlink(root.path(), &folder_link).unwrap();
        assert!(resolve_inside(&dir, &folder_link.join("secret.txt")).is_none());
    }

    #[test]
    fn contained_patterns_are_plain_relative_and_without_parent_parts() {
        assert!(is_contained_pattern("*.txt"));
        assert!(is_contained_pattern("**/*.rs"));
        assert!(is_contained_pattern("a..b/*"));
        assert!(is_contained_pattern("my notes-1_a.md"));
        assert!(!is_contained_pattern(""));
        // Braces, classes and negation could expand to paths outside.
        assert!(!is_contained_pattern("{..,x}/*"));
        assert!(!is_contained_pattern("{/Users/me/.ssh/*,x}"));
        assert!(!is_contained_pattern("[.][.]/*"));
        assert!(!is_contained_pattern("!x"));
        assert!(!is_contained_pattern("C:\\x"));
        assert!(!is_contained_pattern("../*"));
        assert!(!is_contained_pattern("a/../../*"));
        assert!(!is_contained_pattern("..\\*"));
        assert!(!is_contained_pattern("/etc/*"));
        assert!(!is_contained_pattern("~/x"));
    }
}
