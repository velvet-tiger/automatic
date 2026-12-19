//! What a repository would run if Automatic ran git there with the user's
//! own config: the repository-scope settings that can start a program or
//! send traffic elsewhere, and the hook files git would run. Its fingerprint
//! goes into the folder's trust record, so a change to any of them asks for
//! trust again before the next git action.
//!
//! The scan only reads. Settings come from `git config` through the read
//! builder, which runs no program, and hooks are listed and hashed as files.
//! Parsing and hashing are pure.

use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::GitRepo;

/// The settings the scan reports, as `git config --get-regexp` matches
/// them: section and variable names in lower case. Each can run a program,
/// point git at other files, or send traffic to another host.
const RISKY_KEYS: &str = r"^(core\.(sshcommand|hookspath|fsmonitor|worktree|askpass)|credential\..*helper|remote\..*\.(uploadpack|receivepack)|url\..*\.(insteadof|pushinsteadof)|filter\..*|diff\.external|diff\..*\.(textconv|command)|merge\..*\.driver|gpg\.program|gpg\..*\.program|gpg\.ssh\.defaultkeycommand|hook\..*)$";

/// Hook files a trusted hooks folder may hold. A folder with more cannot be
/// trusted: a partial hash would let a change hide.
pub const MAX_HOOK_FILES: usize = 200;
/// The largest hook file a trusted folder may hold. Each hook is hashed in
/// full, so a larger one makes the folder one that cannot be trusted.
pub const MAX_HOOK_BYTES: u64 = 4 * 1024 * 1024;
/// Changes when the fingerprint's form changes, so an old record never
/// matches a new form by chance.
const FINGERPRINT_VERSION: &[u8] = b"automatic-git-trust-v1";

/// One thing the repository would run or redirect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitTrustItem {
    pub kind: GitTrustKind,
    /// The setting, such as `core.sshCommand`, or the hook's file name.
    pub name: String,
    /// The setting's value, or the hook file's path. Passwords in
    /// addresses are hidden.
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GitTrustKind {
    /// A repository-scope git setting.
    Setting,
    /// A hook file git runs.
    Hook,
}

/// What git actions would run in the repository, and a fingerprint of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitTrustScan {
    pub items: Vec<GitTrustItem>,
    /// The hooks folder held more than [`MAX_HOOK_FILES`] files, so the
    /// list shows only some.
    pub hooks_truncated: bool,
    /// Why this repository cannot be trusted for git actions at all, such
    /// as a hook file too large to hash. Git actions are refused while set.
    pub untrustable: Option<String>,
    /// The folder git looks in for hooks.
    pub hooks_path: String,
    /// Sent back to trust the folder, and kept in its trust record.
    pub fingerprint: String,
}

/// A setting as `git config --show-scope -z` printed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScopedSetting {
    pub(crate) scope: String,
    pub(crate) key: String,
    pub(crate) value: String,
}

/// Parse `git config --show-scope -z --get-regexp` output: records of
/// `scope NUL key LF value NUL`, where a key with no value has no LF.
pub(crate) fn parse_scoped_settings(output: &[u8]) -> Vec<ScopedSetting> {
    let text = String::from_utf8_lossy(output);
    let mut parts = text.split('\0');
    let mut settings = Vec::new();
    while let (Some(scope), Some(entry)) = (parts.next(), parts.next()) {
        if scope.is_empty() {
            break;
        }
        let (key, value) = entry.split_once('\n').unwrap_or((entry, ""));
        settings.push(ScopedSetting {
            scope: scope.to_string(),
            key: key.to_string(),
            value: value.to_string(),
        });
    }
    settings
}

/// Whether a setting comes from the repository: its own config file, its
/// worktree config, or a file either includes. User, system and command
/// line settings are the user's own.
fn from_repository(setting: &ScopedSetting) -> bool {
    setting.scope == "local" || setting.scope == "worktree"
}

/// A hook file: its name, path and a hash of its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HookFile {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) digest: String,
}

/// The fingerprint of `settings` (repository scope only) and `hooks`. The
/// order of either list does not change it.
pub(crate) fn fingerprint(
    settings: &[ScopedSetting],
    hooks: &[HookFile],
    hooks_truncated: bool,
) -> String {
    let mut records: Vec<String> = settings
        .iter()
        .filter(|s| from_repository(s))
        .map(|s| format!("setting\0{}\0{}\0{}", s.scope, s.key, s.value))
        .collect();
    records.extend(
        hooks
            .iter()
            .map(|h| format!("hook\0{}\0{}\0{}", h.name, h.path, h.digest)),
    );
    records.sort();
    let mut hash = Sha256::new();
    hash.update(FINGERPRINT_VERSION);
    for record in &records {
        hash.update(record.as_bytes());
        hash.update([0xff]);
    }
    hash.update(if hooks_truncated { b"more" } else { b"done" });
    hex::encode(hash.finalize())
}

/// The items the GUI lists: repository-scope settings in the order git
/// printed them, then hooks by name.
pub(crate) fn trust_items(settings: &[ScopedSetting], hooks: &[HookFile]) -> Vec<GitTrustItem> {
    let mut items: Vec<GitTrustItem> = settings
        .iter()
        .filter(|s| from_repository(s))
        .map(|s| GitTrustItem {
            kind: GitTrustKind::Setting,
            name: hide_userinfo(&s.key),
            detail: hide_userinfo(&s.value),
        })
        .collect();
    items.extend(hooks.iter().map(|h| GitTrustItem {
        kind: GitTrustKind::Hook,
        name: h.name.clone(),
        detail: h.path.clone(),
    }));
    items
}

/// `text` with the user name and password of any `scheme://user:pass@`
/// address replaced by `***`. A `url.<base>.insteadOf` key can hold one.
pub(crate) fn hide_userinfo(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (head, tail) = rest.split_at(at + 3);
        out.push_str(head);
        let end = tail.find(['/', ' ', '\t']).unwrap_or(tail.len());
        match tail[..end].rfind('@') {
            Some(sign) => {
                out.push_str("***");
                out.push_str(&tail[sign..end]);
            }
            None => out.push_str(&tail[..end]),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// Every file in `dir` that git could run as a hook: any file not named
/// `*.sample`, sorted by name, each hashed in full. A missing folder has
/// none. The reason is set, and the folder cannot be trusted, when it holds
/// more than [`MAX_HOOK_FILES`] such files or one larger than
/// [`MAX_HOOK_BYTES`]. The list then holds the first [`MAX_HOOK_FILES`],
/// for display only.
pub(crate) fn list_hooks(dir: &Path) -> Result<(Vec<HookFile>, Option<String>), String> {
    list_hooks_capped(dir, MAX_HOOK_FILES, MAX_HOOK_BYTES)
}

/// [`list_hooks`] with the caps passed in, for tests.
pub(crate) fn list_hooks_capped(
    dir: &Path,
    max_files: usize,
    max_bytes: u64,
) -> Result<(Vec<HookFile>, Option<String>), String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                || e.kind() == std::io::ErrorKind::NotADirectory =>
        {
            return Ok((Vec::new(), None))
        }
        Err(e) => {
            return Err(format!(
                "Could not read the hooks folder {}: {}",
                dir.display(),
                e
            ))
        }
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| p.is_file())
        .filter(|p| {
            !p.file_name()
                .is_some_and(|n| n.to_string_lossy().ends_with(".sample"))
        })
        .collect();
    paths.sort();
    let mut untrustable = (paths.len() > max_files).then(|| {
        format!(
            "The hooks folder {} holds {} files, more than the {} Automatic checks, so git \
             actions cannot run here. Use a terminal for git in this repository.",
            dir.display(),
            paths.len(),
            max_files
        )
    });
    paths.truncate(max_files);
    let mut hooks = Vec::with_capacity(paths.len());
    for path in &paths {
        let digest = match hash_file(path, max_bytes)? {
            Some(digest) => digest,
            None => {
                untrustable.get_or_insert_with(|| {
                    format!(
                        "The hook {} is larger than {} KB, too large for Automatic to check, so \
                         git actions cannot run here. Use a terminal for git in this repository.",
                        path.display(),
                        max_bytes / 1024
                    )
                });
                "too-large".to_string()
            }
        };
        hooks.push(HookFile {
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            path: path.to_string_lossy().into_owned(),
            digest,
        });
    }
    Ok((hooks, untrustable))
}

/// A hash of the whole file. `None` when it is larger than `max_bytes`,
/// judged by what was read, so a file that grows while read still counts.
fn hash_file(path: &Path, max_bytes: u64) -> Result<Option<String>, String> {
    use std::io::Read;
    let file = std::fs::File::open(path)
        .map_err(|e| format!("Could not read the hook {}: {}", path.display(), e))?;
    let mut hash = Sha256::new();
    let mut limited = file.take(max_bytes + 1);
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let read = limited
            .read(&mut buf)
            .map_err(|e| format!("Could not read the hook {}: {}", path.display(), e))?;
        if read == 0 {
            break;
        }
        total += read as u64;
        hash.update(&buf[..read]);
    }
    if total > max_bytes {
        return Ok(None);
    }
    Ok(Some(hex::encode(hash.finalize())))
}

/// The folder git looks in for hooks: `core.hooksPath` when set, from the
/// top of the work tree when relative, else `hooks` in the common git
/// folder. `configured` is the setting's value with `~` expanded.
pub(crate) fn hooks_dir(configured: Option<&str>, top: &Path, common_dir: &Path) -> PathBuf {
    match configured.filter(|v| !v.is_empty()) {
        Some(value) => {
            let path = PathBuf::from(value);
            if path.is_absolute() {
                path
            } else {
                top.join(path)
            }
        }
        None => common_dir.join("hooks"),
    }
}

/// The work tree's top and the git folders, as absolute paths.
#[derive(Debug, Clone)]
pub(crate) struct WritePaths {
    pub(crate) top: PathBuf,
    /// This checkout's own git folder, which holds its index.
    pub(crate) git_dir: PathBuf,
    /// The folder every worktree shares, which holds hooks and refs.
    pub(crate) common_dir: PathBuf,
}

impl GitRepo {
    /// The work tree's top and git folders. Needs git 2.31.
    pub(crate) fn write_paths(&self) -> Result<WritePaths, String> {
        let out = self.output(
            &[
                "rev-parse",
                "--path-format=absolute",
                "--show-toplevel",
                "--absolute-git-dir",
                "--git-common-dir",
            ],
            "rev-parse",
        )?;
        let text = String::from_utf8_lossy(&out);
        let lines: Vec<&str> = text.lines().collect();
        let [top, git_dir, common_dir] = lines.as_slice() else {
            return Err(format!(
                "git printed paths for {} that Automatic cannot read",
                self.dir.display()
            ));
        };
        Ok(WritePaths {
            top: PathBuf::from(top),
            git_dir: PathBuf::from(git_dir),
            common_dir: PathBuf::from(common_dir),
        })
    }

    /// What git actions would run in this repository, and its fingerprint.
    /// Runs no program from the repository.
    pub fn trust_scan(&self) -> Result<GitTrustScan, String> {
        let paths = self.write_paths()?;
        // `git config --get-regexp` exits 1 when nothing matches.
        let out = self.output_allowing(
            &["config", "--show-scope", "-z", "--get-regexp", RISKY_KEYS],
            "config",
            Some(1),
        )?;
        let settings = parse_scoped_settings(&out);
        // The value git uses, from any scope, with `~` expanded.
        let configured = self.output_allowing(
            &["config", "--type=path", "--get", "core.hooksPath"],
            "config",
            Some(1),
        )?;
        let configured = String::from_utf8_lossy(&configured)
            .trim_end_matches(['\n', '\r'])
            .to_string();
        let dir = hooks_dir(Some(&configured), &paths.top, &paths.common_dir);
        let (hooks, untrustable) = list_hooks(&dir)?;
        let hooks_truncated = untrustable.is_some() && hooks.len() >= MAX_HOOK_FILES;
        Ok(GitTrustScan {
            items: trust_items(&settings, &hooks),
            hooks_truncated,
            untrustable,
            hooks_path: dir.to_string_lossy().into_owned(),
            fingerprint: fingerprint(&settings, &hooks, hooks_truncated),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setting(scope: &str, key: &str, value: &str) -> ScopedSetting {
        ScopedSetting {
            scope: scope.into(),
            key: key.into(),
            value: value.into(),
        }
    }

    #[test]
    fn scoped_settings_parse_with_and_without_values() {
        let out = b"local\0core.sshcommand\nssh -i x\0global\0credential.helper\nosxkeychain\0local\0core.fsmonitor\0";
        assert_eq!(
            parse_scoped_settings(out),
            [
                setting("local", "core.sshcommand", "ssh -i x"),
                setting("global", "credential.helper", "osxkeychain"),
                setting("local", "core.fsmonitor", ""),
            ]
        );
    }

    #[test]
    fn only_repository_settings_count() {
        let settings = [
            setting("global", "credential.helper", "osxkeychain"),
            setting("command", "core.sshcommand", "false"),
            setting("local", "core.hookspath", "hooks"),
        ];
        let items = trust_items(&settings, &[]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "core.hookspath");
        // The user's own settings do not change the fingerprint.
        assert_eq!(
            fingerprint(&settings, &[], false),
            fingerprint(&settings[2..], &[], false)
        );
    }

    #[test]
    fn the_fingerprint_follows_values_and_hooks_not_order() {
        let a = setting("local", "core.sshcommand", "ssh");
        let b = setting("local", "filter.x.clean", "cat");
        let hook = HookFile {
            name: "pre-commit".into(),
            path: "/r/.git/hooks/pre-commit".into(),
            digest: "1".into(),
        };
        let base = fingerprint(&[a.clone(), b.clone()], std::slice::from_ref(&hook), false);
        assert_eq!(
            base,
            fingerprint(&[b.clone(), a.clone()], std::slice::from_ref(&hook), false)
        );
        assert_ne!(base, fingerprint(&[a.clone(), b.clone()], &[], false));
        assert_ne!(
            base,
            fingerprint(
                &[a.clone(), b.clone()],
                &[HookFile {
                    digest: "2".into(),
                    ..hook.clone()
                }],
                false
            )
        );
        assert_ne!(
            base,
            fingerprint(
                &[a.clone(), setting("local", "filter.x.clean", "sh")],
                std::slice::from_ref(&hook),
                false
            )
        );
        assert_ne!(base, fingerprint(&[a, b], &[hook], true));
    }

    #[test]
    fn passwords_in_addresses_are_hidden() {
        assert_eq!(
            hide_userinfo("url.https://me:tok@host/x.insteadof"),
            "url.https://***@host/x.insteadof"
        );
        assert_eq!(hide_userinfo("git@github.com:o/r"), "git@github.com:o/r");
        assert_eq!(hide_userinfo("https://host/x"), "https://host/x");
    }

    #[test]
    fn hooks_path_is_from_the_top_when_relative() {
        let top = Path::new("/r");
        let common = Path::new("/r/.git");
        assert_eq!(
            hooks_dir(Some(".githooks"), top, common),
            PathBuf::from("/r/.githooks")
        );
        assert_eq!(
            hooks_dir(Some("/abs/hooks"), top, common),
            PathBuf::from("/abs/hooks")
        );
        assert_eq!(
            hooks_dir(Some(""), top, common),
            PathBuf::from("/r/.git/hooks")
        );
        assert_eq!(hooks_dir(None, top, common), PathBuf::from("/r/.git/hooks"));
    }

    #[test]
    fn a_change_past_the_start_of_a_hook_changes_its_hash() {
        let tmp = tempfile::tempdir().unwrap();
        let hook = tmp.path().join("pre-commit");
        let start = "x".repeat(100_000);
        std::fs::write(&hook, format!("{start}a")).unwrap();
        let (one, _) = list_hooks(tmp.path()).unwrap();
        std::fs::write(&hook, format!("{start}b")).unwrap();
        let (two, _) = list_hooks(tmp.path()).unwrap();
        assert_ne!(one[0].digest, two[0].digest);
    }

    #[test]
    fn too_many_or_too_large_hooks_cannot_be_trusted() {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["a", "b", "c"] {
            std::fs::write(tmp.path().join(name), "#!/bin/sh\n").unwrap();
        }
        let (listed, untrustable) = list_hooks_capped(tmp.path(), 2, 1024).unwrap();
        assert_eq!(listed.len(), 2);
        assert!(untrustable.unwrap().contains("holds 3 files"));
        assert_eq!(list_hooks_capped(tmp.path(), 3, 1024).unwrap().1, None);
        std::fs::write(tmp.path().join("b"), "x".repeat(1025)).unwrap();
        let (_, large) = list_hooks_capped(tmp.path(), 3, 1024).unwrap();
        assert!(large.unwrap().contains("larger than"));
        std::fs::write(tmp.path().join("b"), "x".repeat(1024)).unwrap();
        assert_eq!(
            list_hooks_capped(tmp.path(), 3, 1024).unwrap().1,
            None,
            "exactly the cap is fine"
        );
    }

    #[test]
    fn sample_hooks_are_left_out() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("pre-commit.sample"), "x").unwrap();
        std::fs::write(tmp.path().join("pre-commit"), "#!/bin/sh\n").unwrap();
        let (hooks, untrustable) = list_hooks(tmp.path()).unwrap();
        assert_eq!(untrustable, None);
        assert_eq!(
            hooks.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(),
            ["pre-commit"]
        );
        assert_eq!(list_hooks(&tmp.path().join("missing")).unwrap().0, []);
    }
}
