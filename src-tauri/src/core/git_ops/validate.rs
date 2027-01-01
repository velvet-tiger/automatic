//! Checks for the hashes, refs and paths a caller hands to git.
//!
//! Each check refuses anything git could read as an option or as a revision
//! expression. Callers still pass every checked value after
//! `--end-of-options` or `--`.

use std::path::{Component, Path};

/// The longest find text the history search takes.
pub const MAX_FIND_CHARS: usize = 200;

/// A branch name safe to put in a ref: no leading `-`, no spaces, no `..`,
/// no control characters.
pub fn check_branch(name: &str) -> Result<(), String> {
    let bad = name.is_empty()
        || name.starts_with('-')
        || name.contains("..")
        || name
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "~^:?*[\\".contains(c));
    if bad {
        return Err(format!(
            "'{}' is not a branch name Automatic will use",
            name
        ));
    }
    Ok(())
}

/// The longest commit or tag message the Git area writes, in bytes.
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;
/// The longest stash message, in characters.
pub const MAX_STASH_MESSAGE_CHARS: usize = 200;

/// A name for a new branch or tag. On top of [`check_branch`], refuses what
/// git would refuse or read as something else: `@{` (a reflog expression),
/// `@` alone, a part that starts with `.`, and a name that ends with `/`,
/// `.` or `.lock`. `what` is "branch" or "tag", for the message.
fn check_new_ref_name(name: &str, what: &str) -> Result<(), String> {
    let refused = || format!("'{}' is not a {} name git can use", name, what);
    if name.is_empty()
        || name.starts_with('-')
        || name.contains("..")
        || name.contains("@{")
        || name == "@"
        || name.ends_with('/')
        || name.ends_with('.')
        || name.ends_with(".lock")
        || name.chars().any(|c| c.is_whitespace() || c.is_control() || "~^:?*[\\".contains(c))
        || name.split('/').any(|part| part.is_empty() || part.starts_with('.') || part.ends_with(".lock"))
    {
        return Err(refused());
    }
    Ok(())
}

/// A name for a new or renamed branch. See [`check_new_ref_name`].
pub fn check_new_branch(name: &str) -> Result<(), String> {
    check_new_ref_name(name, "branch")
}

/// A tag name, for a new tag or one to delete. See [`check_new_ref_name`].
pub fn check_tag(name: &str) -> Result<(), String> {
    check_new_ref_name(name, "tag")
}

/// A remote's name, for a new remote or one to change. git takes a name
/// that makes a valid ref under `refs/remotes/`, so the rules are the same
/// as for a branch. See [`check_new_ref_name`].
pub fn check_remote_name(name: &str) -> Result<(), String> {
    if name.chars().count() > 100 {
        return Err("A remote's name must be at most 100 characters".into());
    }
    check_new_ref_name(name, "remote")
}

/// The longest remote address the Git area takes, in characters.
pub const MAX_URL_CHARS: usize = 2048;

/// The schemes a remote address may use. They match the transports
/// network actions allow (`git_guard::NETWORK_PROTOCOLS`).
const URL_SCHEMES: [&str; 7] = ["https", "http", "ssh", "git", "file", "git+ssh", "ssh+git"];

/// A remote address the user typed, trimmed. Refuses:
///
/// - anything git could read as an option (a leading `-`), and control
///   characters;
/// - a remote helper address (`<helper>::<address>`), which runs a program,
///   such as `ext::sh -c ...` or `fd::`. Network actions refuse those
///   transports too;
/// - a scheme other than https, http, ssh, git and file;
/// - an address with a password in it, or with any user name for http and
///   https, where the name is often a token. A credential helper keeps
///   those safely instead.
///
/// Plain paths and the scp-like `user@host:path` form are taken.
pub fn check_remote_url(url: &str) -> Result<String, String> {
    let url = url.trim();
    if url.is_empty() {
        return Err("Enter the remote's address".into());
    }
    if url.chars().count() > MAX_URL_CHARS {
        return Err(format!("A remote address must be at most {MAX_URL_CHARS} characters"));
    }
    if url.starts_with('-') || url.chars().any(|c| c.is_control()) {
        return Err("That address is not one git can use safely".into());
    }
    let scheme_end = url.find("://");
    let helper = url.find("::");
    if helper.is_some() && scheme_end.map_or(true, |s| helper < Some(s)) {
        return Err(
            "Automatic does not use remote helper addresses (name::address), because they run a program. \
             Use an https, ssh or file address."
                .into(),
        );
    }
    let Some(scheme_end) = scheme_end else {
        return Ok(url.to_string());
    };
    let scheme = url[..scheme_end].to_ascii_lowercase();
    if !URL_SCHEMES.contains(&scheme.as_str()) {
        return Err(format!(
            "Automatic uses https, http, ssh, git and file addresses, not {scheme}://"
        ));
    }
    let rest = &url[scheme_end + 3..];
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if let Some((userinfo, _)) = authority.rsplit_once('@') {
        if userinfo.contains(':') || scheme == "https" || scheme == "http" {
            return Err(
                "This address has a user name or password in it. Remove them and use a credential helper, \
                 which keeps them safely, such as the one Git for Windows or your keychain provides."
                    .into(),
            );
        }
    }
    Ok(url.to_string())
}

/// A commit or tag message: some text that is not only white space, at
/// most [`MAX_MESSAGE_BYTES`], with no NUL. Lines may start with `-` and
/// the text may hold line breaks: it goes to git in a file, never as an
/// argument.
pub fn check_message(message: &str) -> Result<(), String> {
    if message.trim().is_empty() {
        return Err("Write a message first".into());
    }
    if message.len() > MAX_MESSAGE_BYTES || message.contains('\0') {
        return Err(format!(
            "A message must be text of at most {} KB",
            MAX_MESSAGE_BYTES / 1024
        ));
    }
    Ok(())
}

/// A stash message, trimmed: one line of at most
/// [`MAX_STASH_MESSAGE_CHARS`]. `None` when it is empty.
pub fn check_stash_message(message: &str) -> Result<Option<String>, String> {
    let message = message.trim();
    if message.is_empty() {
        return Ok(None);
    }
    if message.chars().count() > MAX_STASH_MESSAGE_CHARS || message.chars().any(char::is_control) {
        return Err(format!(
            "A stash message must be one line of at most {MAX_STASH_MESSAGE_CHARS} characters"
        ));
    }
    Ok(Some(message.to_string()))
}

/// A commit hash, full or abbreviated: 4 to 64 hex digits. Returned in
/// lower case, the form git prints.
pub fn check_hash(hash: &str) -> Result<String, String> {
    let ok = (4..=64).contains(&hash.len()) && hash.bytes().all(|b| b.is_ascii_hexdigit());
    if !ok {
        return Err(format!("'{}' is not a commit hash", hash));
    }
    Ok(hash.to_ascii_lowercase())
}

/// A full local or remote branch ref, `refs/heads/<name>` or
/// `refs/remotes/<remote>/<name>`, whose name passes [`check_branch`] and
/// holds no `@{`, which git reads as a reflog expression.
pub fn check_branch_ref(reference: &str) -> Result<(), String> {
    let name = reference
        .strip_prefix("refs/heads/")
        .or_else(|| reference.strip_prefix("refs/remotes/"))
        .ok_or_else(|| format!("'{}' is not a branch Automatic will read", reference))?;
    check_branch(name)?;
    if name.contains("@{") || name.ends_with('/') || name.ends_with(".lock") {
        return Err(format!(
            "'{}' is not a branch Automatic will read",
            reference
        ));
    }
    Ok(())
}

/// A full tag ref, `refs/tags/<name>`, whose name passes [`check_tag`].
pub fn check_tag_ref(reference: &str) -> Result<(), String> {
    let name = reference
        .strip_prefix("refs/tags/")
        .ok_or_else(|| format!("'{}' is not a tag Automatic will read", reference))?;
    check_tag(name)
}

/// A path inside the repository, relative to its top, with `/` separators:
/// no empty, `.` or `..` parts, not absolute, and no control characters.
pub fn check_repo_path(path: &str) -> Result<(), String> {
    let refused = || format!("'{}' is not a path inside the repository", path);
    if path.is_empty()
        || path.chars().any(char::is_control)
        || path.starts_with('/')
        || path.contains('\\')
    {
        return Err(refused());
    }
    if path
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(refused());
    }
    if !Path::new(path)
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(refused());
    }
    Ok(())
}

/// The pathspec that names exactly `path` from the top of the repository,
/// never as a pattern. Check `path` with [`check_repo_path`] first.
pub fn literal_pathspec(path: &str) -> String {
    format!(":(top,literal){path}")
}

/// Find text for the history search, trimmed. `None` when it is empty.
pub fn check_find(text: &str) -> Result<Option<String>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if text.chars().count() > MAX_FIND_CHARS || text.chars().any(char::is_control) {
        return Err(format!(
            "Find text must be one line of at most {MAX_FIND_CHARS} characters"
        ));
    }
    Ok(Some(text.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_names_that_could_be_options_are_refused() {
        for bad in ["-x", "a b", "a..b", "a:b", ""] {
            assert!(check_branch(bad).is_err(), "{}", bad);
        }
        assert!(check_branch("session/20261212-ab12").is_ok());
    }

    #[test]
    fn new_branch_and_tag_names_that_look_like_options_are_refused() {
        for bad in [
            "-x", "--force", "a b", "a..b", "a@{1}", "@", "a/", "a.", "a.lock", ".a", "a/.b", "a//b",
            "a~1", "a^", "a:b", "", "a\nb",
        ] {
            assert!(check_new_branch(bad).is_err(), "{:?}", bad);
            assert!(check_tag(bad).is_err(), "{:?}", bad);
        }
        assert!(check_new_branch("feature/x-1").is_ok());
        assert!(check_tag("v1.2.0").is_ok());
    }

    #[test]
    fn remote_names_follow_the_ref_rules() {
        for bad in ["-x", "a b", "a..b", "", "a:b", ".a", "a/", "a.lock"] {
            assert!(check_remote_name(bad).is_err(), "{:?}", bad);
        }
        assert!(check_remote_name("upstream").is_ok());
        assert!(check_remote_name("team/fork").is_ok());
        assert!(check_remote_name(&"a".repeat(101)).is_err());
    }

    #[test]
    fn remote_addresses_that_run_programs_or_hold_credentials_are_refused() {
        for good in [
            "git@github.com:o/r.git",
            "https://github.com/o/r.git",
            "ssh://git@host:22/r.git",
            "file:///srv/r.git",
            "/srv/r.git",
            "../sibling",
            "C:\\repos\\r",
        ] {
            assert!(check_remote_url(good).is_ok(), "{:?}", good);
        }
        assert_eq!(check_remote_url("  /srv/r.git ").unwrap(), "/srv/r.git");
        for bad in [
            "ext::sh -c touch% /tmp/x",
            "EXT::sh",
            "fd::7",
            "codecommit::us-east-1://r",
            "-uhelp",
            "--upload-pack=touch /tmp/x",
            "https://github.com/o/r\nx",
            "ftp://host/r",
            "javascript://x",
            "https://user:token@github.com/o/r.git",
            "https://ghp_token@github.com/o/r.git",
            "ssh://git:pass@host/r",
            "",
        ] {
            assert!(check_remote_url(bad).is_err(), "{:?}", bad);
        }
        let err = check_remote_url("https://me:tok@github.com/o/r").unwrap_err();
        assert!(err.contains("credential helper"), "{}", err);
        assert!(!err.contains("tok"), "the error never repeats the secret");
    }

    #[test]
    fn messages_may_start_with_dashes_and_hold_line_breaks() {
        assert!(check_message("--amend\n\n-x body").is_ok());
        assert!(check_message("  \n ").is_err());
        assert!(check_message("a\0b").is_err());
        assert!(check_message(&"x".repeat(MAX_MESSAGE_BYTES + 1)).is_err());
        assert_eq!(check_stash_message("  wip ").unwrap().as_deref(), Some("wip"));
        assert_eq!(check_stash_message(" ").unwrap(), None);
        assert!(check_stash_message("a\nb").is_err());
    }

    #[test]
    fn hashes_are_hex_of_a_sane_length() {
        assert_eq!(check_hash("ABCD").unwrap(), "abcd");
        assert!(check_hash(&"a".repeat(64)).is_ok());
        for bad in ["abc", "--all", "HEAD", "abcg", &"a".repeat(65), "abcd^", ""] {
            assert!(check_hash(bad).is_err(), "{}", bad);
        }
    }

    #[test]
    fn only_full_branch_refs_are_taken() {
        assert!(check_branch_ref("refs/heads/main").is_ok());
        assert!(check_branch_ref("refs/remotes/origin/feature/x").is_ok());
        for bad in [
            "main",
            "refs/tags/v1",
            "refs/heads/-x",
            "refs/heads/a@{1}",
            "refs/heads/",
            "refs/heads/a..b",
            "--all",
        ] {
            assert!(check_branch_ref(bad).is_err(), "{}", bad);
        }
    }

    #[test]
    fn paths_must_stay_inside_the_repository() {
        assert!(check_repo_path("src/a b.rs").is_ok());
        assert!(
            check_repo_path(":(glob)*").is_ok(),
            "a literal pathspec makes this a name"
        );
        for bad in [
            "",
            "/etc/passwd",
            "../x",
            "a/../b",
            "a//b",
            "./a",
            "a/",
            "a\\b",
            "a\nb",
        ] {
            assert!(check_repo_path(bad).is_err(), "{:?}", bad);
        }
        assert_eq!(literal_pathspec("a/b"), ":(top,literal)a/b");
    }

    #[test]
    fn find_text_is_trimmed_and_bounded() {
        assert_eq!(check_find("  fix  ").unwrap().as_deref(), Some("fix"));
        assert_eq!(check_find("   ").unwrap(), None);
        assert!(check_find(&"x".repeat(MAX_FIND_CHARS + 1)).is_err());
        assert!(check_find("a\nb").is_err());
    }
}
