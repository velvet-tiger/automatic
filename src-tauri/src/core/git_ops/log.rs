//! History in topological order, with parents and ref labels, for the
//! History list and tree. Also one commit's full detail.

use std::collections::HashSet;

use serde::Serialize;

use super::diff::CommitFile;
use super::validate::{
    check_branch_ref, check_find, check_hash, check_repo_path, check_tag_ref, literal_pathspec,
};
use super::GitRepo;
use crate::core::git_activity::MAX_COMMITS;

/// The most commits one page holds.
pub const MAX_PAGE: usize = 500;

/// The `--format` for [`parse_log`]. Fields are NUL-separated and, with
/// `-z`, so are records, so commit text cannot forge a field or a record:
/// NUL cannot appear in commit metadata.
const LOG_FORMAT: &str = "--format=%H%x00%P%x00%aN%x00%cI%x00%D%x00%s";
/// Fields per record in [`LOG_FORMAT`].
const LOG_FIELDS: usize = 6;
/// The options every history read shares.
const LOG_ARGS: [&str; 6] = [
    "log",
    "--topo-order",
    "-z",
    "--no-color",
    "--no-show-signature",
    "--decorate=full",
];

/// Which branches the history covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogScope {
    /// Every local and remote branch, every tag, and HEAD.
    All,
    /// HEAD's history.
    Current,
    /// One branch, given as a checked full ref, plus the main branch.
    Branch(String),
    /// One tag, given as a checked full ref, and nothing else.
    Tag(String),
}

impl LogScope {
    /// The scope a caller names: `all`, `current`, `branch` with a full
    /// `refs/heads/` or `refs/remotes/` ref, or `tag` with a full
    /// `refs/tags/` ref.
    pub fn parse(scope: &str, reference: Option<&str>) -> Result<Self, String> {
        match (scope, reference) {
            ("all", None) => Ok(LogScope::All),
            ("current", None) => Ok(LogScope::Current),
            ("branch", Some(reference)) => {
                check_branch_ref(reference)?;
                Ok(LogScope::Branch(reference.to_string()))
            }
            ("tag", Some(reference)) => {
                check_tag_ref(reference)?;
                Ok(LogScope::Tag(reference.to_string()))
            }
            ("tag", None) => Err("A tag history needs the tag".into()),
            ("branch", None) => Err("A branch history needs the branch".into()),
            (other, _) => Err(format!("'{}' is not a history Automatic can show", other)),
        }
    }
}

/// What a ref label names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RefKind {
    /// A detached HEAD.
    Head,
    Branch,
    Remote,
    Tag,
    Other,
}

/// A ref that points at a commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefLabel {
    pub kind: RefKind,
    /// The short name, such as `main`, `origin/main` or `v1.0`.
    pub name: String,
    /// The full ref, such as `refs/heads/main`. `HEAD` for a detached HEAD.
    pub full_ref: String,
    /// HEAD points at this branch.
    pub head: bool,
}

/// One commit in the history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogCommit {
    pub hash: String,
    /// First parent first. Empty for a root commit.
    pub parents: Vec<String>,
    pub author: String,
    /// Committer date, ISO 8601.
    pub timestamp: String,
    pub subject: String,
    pub refs: Vec<RefLabel>,
}

/// One page of history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogPage {
    pub commits: Vec<LogCommit>,
    /// Another page follows.
    pub has_more: bool,
    /// [`MAX_COMMITS`] stopped the history, so older commits are not shown.
    pub capped: bool,
}

/// A commit's full detail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitDetail {
    pub hash: String,
    pub parents: Vec<String>,
    pub author: String,
    pub author_email: String,
    /// Author date, ISO 8601.
    pub author_date: String,
    pub committer: String,
    pub commit_date: String,
    /// The whole message.
    pub message: String,
    /// Changed files against the first parent.
    pub files: Vec<CommitFile>,
    pub files_truncated: bool,
}

// ── Parsing ───────────────────────────────────────────────────────────────────

fn is_full_hash(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Parse `git log -z` output written with [`LOG_FORMAT`]. A record whose
/// first field is not a hash ends the parse, because the output is not
/// what was asked for.
pub(crate) fn parse_log(output: &[u8]) -> Vec<LogCommit> {
    let text = String::from_utf8_lossy(output);
    let fields: Vec<&str> = text.split('\0').collect();
    let mut commits = Vec::new();
    for record in fields.chunks(LOG_FIELDS) {
        let [hash, parents, author, timestamp, refs, subject] = record else {
            break;
        };
        // git may start a record with a line feed after the previous one.
        let hash = hash.trim();
        if !is_full_hash(hash) {
            break;
        }
        commits.push(LogCommit {
            hash: hash.to_string(),
            parents: parents
                .split(' ')
                .filter(|p| !p.is_empty())
                .map(str::to_string)
                .collect(),
            author: author.to_string(),
            timestamp: timestamp.to_string(),
            subject: subject.to_string(),
            refs: parse_decorations(refs),
        });
    }
    commits
}

/// Parse a `%D` field printed with `--decorate=full`, such as
/// `HEAD -> refs/heads/main, refs/remotes/origin/main, tag: refs/tags/v1`.
pub(crate) fn parse_decorations(text: &str) -> Vec<RefLabel> {
    let mut labels = Vec::new();
    for part in text.split(", ").map(str::trim).filter(|p| !p.is_empty()) {
        if part == "HEAD" {
            labels.push(RefLabel {
                kind: RefKind::Head,
                name: "HEAD".into(),
                full_ref: "HEAD".into(),
                head: true,
            });
            continue;
        }
        let (head, full) = match part.strip_prefix("HEAD -> ") {
            Some(rest) => (true, rest),
            None => (false, part),
        };
        let full = full.strip_prefix("tag: ").unwrap_or(full);
        let (kind, name) = if let Some(name) = full.strip_prefix("refs/heads/") {
            (RefKind::Branch, name)
        } else if let Some(name) = full.strip_prefix("refs/remotes/") {
            (RefKind::Remote, name)
        } else if let Some(name) = full.strip_prefix("refs/tags/") {
            (RefKind::Tag, name)
        } else {
            (RefKind::Other, full)
        };
        labels.push(RefLabel {
            kind,
            name: name.to_string(),
            full_ref: full.to_string(),
            head,
        });
    }
    labels
}

/// The commits whose subject, author or hash holds `find`, ignoring case,
/// or whose hash is in `by_path`. Order is kept.
pub(crate) fn filter_commits(
    commits: Vec<LogCommit>,
    find: &str,
    by_path: &HashSet<String>,
) -> Vec<LogCommit> {
    let needle = find.to_lowercase();
    commits
        .into_iter()
        .filter(|c| {
            c.subject.to_lowercase().contains(&needle)
                || c.author.to_lowercase().contains(&needle)
                || c.hash.starts_with(&needle)
                || by_path.contains(&c.hash)
        })
        .collect()
}

/// Whether find text could name a file or folder: one word that
/// [`check_repo_path`] accepts, such as `src/lib.rs`, `src/` or `Makefile`.
fn looks_like_path(find: &str) -> bool {
    !find.contains(' ') && check_repo_path(find.trim_end_matches('/')).is_ok()
}

/// Parse `git log -1 -z` output written with [`DETAIL_FORMAT`].
pub(crate) fn parse_detail(output: &[u8]) -> Option<CommitDetail> {
    let text = String::from_utf8_lossy(output);
    let mut fields = text.splitn(8, '\0');
    let hash = fields.next()?.trim().to_string();
    if !is_full_hash(&hash) {
        return None;
    }
    let parents = fields
        .next()?
        .split(' ')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect();
    let mut next = || fields.next().map(str::to_string);
    let (author, author_email, author_date, committer, commit_date) =
        (next()?, next()?, next()?, next()?, next()?);
    let message = next()?.trim_end_matches('\0').trim_end().to_string();
    Some(CommitDetail {
        hash,
        parents,
        author,
        author_email,
        author_date,
        committer,
        commit_date,
        message,
        files: Vec::new(),
        files_truncated: false,
    })
}

/// The `--format` for [`parse_detail`]. The message is last, so it may hold
/// anything but NUL.
const DETAIL_FORMAT: &str = "--format=%H%x00%P%x00%aN%x00%aE%x00%aI%x00%cN%x00%cI%x00%B";
/// [`DETAIL_FORMAT`] with the subject in place of the whole message.
const SUBJECT_DETAIL_FORMAT: &str = "--format=%H%x00%P%x00%aN%x00%aE%x00%aI%x00%cN%x00%cI%x00%s";
/// Bytes of a commit's detail read. A longer message shows its subject only.
pub const MAX_MESSAGE_BYTES: usize = 1024 * 1024;
/// Added after the subject of a message too long to show.
const MESSAGE_TOO_LARGE: &str = "(The rest of this message is too long to show here.)";

// ── Reading ───────────────────────────────────────────────────────────────────

impl GitRepo {
    /// The revision arguments for `scope`. Options come first, then
    /// `--end-of-options`, then the refs.
    /// A branch scope also shows the branch it merges into, picked with
    /// `merge_setting`, the project's "Merge into" branch.
    fn scope_args(&self, scope: &LogScope, merge_setting: Option<&str>) -> Result<Vec<String>, String> {
        let mut args: Vec<String> = Vec::new();
        match scope {
            LogScope::All => {
                args.extend(
                    [
                        "--branches",
                        "--remotes",
                        "--tags",
                        "--end-of-options",
                        "HEAD",
                    ]
                    .map(String::from),
                );
            }
            LogScope::Current => args.extend(["--end-of-options", "HEAD"].map(String::from)),
            LogScope::Tag(reference) => args.extend(["--end-of-options".to_string(), reference.clone()]),
            LogScope::Branch(reference) => {
                args.extend(["--end-of-options".to_string(), reference.clone()]);
                if let Some(main) = self.merge_branch(super::branches::MergeHints::setting(merge_setting))?.found() {
                    let main_ref = format!("refs/heads/{main}");
                    if &main_ref != reference {
                        args.push(main_ref);
                    }
                }
            }
        }
        Ok(args)
    }

    /// Whether HEAD names a commit. False before the first commit.
    fn has_head(&self) -> Result<bool, String> {
        Ok(!self
            .output_allowing(
                &["rev-parse", "--quiet", "--verify", "HEAD"],
                "rev-parse",
                Some(1),
            )?
            .is_empty())
    }

    /// One page of history for `scope`, `skip` commits in, at most `limit`
    /// long (capped at [`MAX_PAGE`]). With `find`, only commits whose
    /// subject, author or hash holds it, or that changed the file or folder
    /// it names. The history stops at [`MAX_COMMITS`]. `merge_setting` is
    /// the project's "Merge into" branch, which a branch scope also shows.
    pub fn log(
        &self,
        scope: &LogScope,
        find: Option<&str>,
        skip: usize,
        limit: usize,
        merge_setting: Option<&str>,
    ) -> Result<LogPage, String> {
        let limit = limit.clamp(1, MAX_PAGE);
        let find = match find {
            Some(text) => check_find(text)?,
            None => None,
        };
        if !self.has_head()? || skip >= MAX_COMMITS {
            return Ok(LogPage {
                commits: Vec::new(),
                has_more: false,
                capped: skip >= MAX_COMMITS,
            });
        }
        let revisions = self.scope_args(scope, merge_setting)?;
        let Some(find) = find else {
            // One more than the page, to know whether another follows.
            let wanted = limit.min(MAX_COMMITS - skip);
            let mut commits = self.read_log(&revisions, skip, wanted + 1)?;
            let more = commits.len() > wanted;
            commits.truncate(wanted);
            let capped = more && skip + wanted >= MAX_COMMITS;
            return Ok(LogPage {
                commits,
                has_more: more && !capped,
                capped,
            });
        };
        // Find reads the capped history once and filters it here, so a
        // subject and an author can both match.
        let all = self.read_log(&revisions, 0, MAX_COMMITS + 1)?;
        let capped = all.len() > MAX_COMMITS;
        let by_path = if looks_like_path(&find) {
            self.commits_touching(&revisions, find.trim_end_matches('/'))?
        } else {
            HashSet::new()
        };
        let matched = filter_commits(all.into_iter().take(MAX_COMMITS).collect(), &find, &by_path);
        let has_more = matched.len() > skip + limit;
        let commits = matched.into_iter().skip(skip).take(limit).collect();
        Ok(LogPage {
            commits,
            has_more,
            capped,
        })
    }

    fn read_log(
        &self,
        revisions: &[String],
        skip: usize,
        count: usize,
    ) -> Result<Vec<LogCommit>, String> {
        let skip = format!("--skip={skip}");
        let count = format!("--max-count={count}");
        let mut args: Vec<&str> = LOG_ARGS.to_vec();
        args.extend([LOG_FORMAT, skip.as_str(), count.as_str()]);
        args.extend(revisions.iter().map(String::as_str));
        args.push("--");
        Ok(parse_log(&self.output(&args, "log")?))
    }

    /// The hashes of commits in `revisions` that changed `path`.
    fn commits_touching(
        &self,
        revisions: &[String],
        path: &str,
    ) -> Result<HashSet<String>, String> {
        let count = format!("--max-count={MAX_COMMITS}");
        let spec = literal_pathspec(path);
        let mut args: Vec<&str> = vec!["log", "--format=%H", "--no-show-signature", count.as_str()];
        args.extend(revisions.iter().map(String::as_str));
        args.extend(["--", spec.as_str()]);
        Ok(String::from_utf8_lossy(&self.output(&args, "log")?)
            .lines()
            .map(str::trim)
            .filter(|h| is_full_hash(h))
            .map(str::to_string)
            .collect())
    }

    /// The full detail of commit `hash`, with the files it changed. A
    /// message over [`MAX_MESSAGE_BYTES`] shows its subject only, with a
    /// note, so a hostile commit cannot fill memory.
    pub fn commit_detail(&self, hash: &str) -> Result<CommitDetail, String> {
        let hash = check_hash(hash)?;
        let read = |format: &str, cap: usize| {
            self.output_capped(
                &[
                    "log",
                    "-1",
                    "-z",
                    "--no-color",
                    "--no-show-signature",
                    format,
                    "--end-of-options",
                    &hash,
                    "--",
                ],
                "log",
                cap,
            )
        };
        let mut detail = match read(DETAIL_FORMAT, MAX_MESSAGE_BYTES)? {
            Some(out) => parse_detail(&out),
            None => {
                let out = read(SUBJECT_DETAIL_FORMAT, MAX_MESSAGE_BYTES)?
                    .ok_or_else(|| format!("Commit {} is too large to show", hash))?;
                parse_detail(&out).map(|mut d| {
                    d.message = format!("{}\n\n{}", d.message, MESSAGE_TOO_LARGE);
                    d
                })
            }
        }
        .ok_or_else(|| format!("No commit {} in this repository", hash))?;
        let commit = super::diff::CommitParents {
            hash: detail.hash.clone(),
            parents: detail.parents.clone(),
        };
        let (files, truncated) = self.commit_files(&commit)?;
        detail.files = files;
        detail.files_truncated = truncated;
        Ok(detail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H1: &str = "1111111111111111111111111111111111111111";
    const H2: &str = "2222222222222222222222222222222222222222";
    const H3: &str = "3333333333333333333333333333333333333333";

    fn record(fields: [&str; 6]) -> String {
        format!("{}\0", fields.join("\0"))
    }

    #[test]
    fn parses_commits_with_parents_and_labels() {
        let out = [
            record([
                H1,
                &format!("{H2} {H3}"),
                "Sam",
                "2026-12-01T10:00:00Z",
                "HEAD -> refs/heads/main, refs/remotes/origin/main",
                "Merge x",
            ]),
            record([
                H2,
                H3,
                "Alex",
                "2026-11-30T10:00:00Z",
                "tag: refs/tags/v1.0",
                "feat: y",
            ]),
            record([H3, "", "Alex", "2026-11-29T10:00:00Z", "", "root"]),
        ]
        .concat();
        let commits = parse_log(out.as_bytes());
        assert_eq!(commits.len(), 3);
        assert_eq!(commits[0].parents, vec![H2.to_string(), H3.to_string()]);
        assert!(commits[2].parents.is_empty());
        assert_eq!(
            commits[0].refs[0],
            RefLabel {
                kind: RefKind::Branch,
                name: "main".into(),
                full_ref: "refs/heads/main".into(),
                head: true
            }
        );
        assert_eq!(commits[0].refs[1].kind, RefKind::Remote);
        assert_eq!(commits[1].refs[0].name, "v1.0");
        assert_eq!(commits[1].refs[0].kind, RefKind::Tag);
    }

    #[test]
    fn commit_text_cannot_forge_a_record() {
        let subject = format!("evil\n{H2}");
        let out = record([H1, "", "A\nB", "2026-12-01T10:00:00Z", "", &subject]);
        let commits = parse_log(out.as_bytes());
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].subject, subject);
        assert!(parse_log(b"not-a-hash\0\0\0\0\0\0").is_empty());
        assert!(parse_log(b"").is_empty());
    }

    #[test]
    fn decorations_cover_each_kind_of_ref() {
        let labels = parse_decorations("HEAD, refs/stash, refs/heads/a/b");
        assert_eq!(labels[0].kind, RefKind::Head);
        assert_eq!(labels[1].kind, RefKind::Other);
        assert_eq!(labels[2].name, "a/b");
        assert!(parse_decorations("").is_empty());
    }

    fn commit(hash: &str, author: &str, subject: &str) -> LogCommit {
        LogCommit {
            hash: hash.into(),
            parents: vec![],
            author: author.into(),
            timestamp: String::new(),
            subject: subject.into(),
            refs: vec![],
        }
    }

    #[test]
    fn find_matches_subject_author_hash_or_path() {
        let commits = vec![
            commit(H1, "Sam Lee", "Fix the parser"),
            commit(H2, "Alex", "docs"),
            commit(H3, "Kim", "chore"),
        ];
        let found = |text: &str, by_path: &[&str]| {
            let set: HashSet<String> = by_path.iter().map(|s| s.to_string()).collect();
            filter_commits(commits.clone(), text, &set)
                .into_iter()
                .map(|c| c.hash)
                .collect::<Vec<_>>()
        };
        assert_eq!(found("PARSER", &[]), vec![H1.to_string()]);
        assert_eq!(found("alex", &[]), vec![H2.to_string()]);
        assert_eq!(found("3333", &[]), vec![H3.to_string()]);
        assert_eq!(found("src/x.rs", &[H3]), vec![H3.to_string()]);
    }

    #[test]
    fn path_like_find_text() {
        assert!(looks_like_path("src/lib.rs"));
        assert!(looks_like_path("src/"));
        assert!(looks_like_path("README.md"));
        assert!(looks_like_path("Makefile"));
        assert!(looks_like_path("LICENSE"));
        assert!(!looks_like_path("fix parser"));
        assert!(!looks_like_path("../x"));
    }

    #[test]
    fn scopes_are_named_and_checked() {
        assert_eq!(LogScope::parse("all", None).unwrap(), LogScope::All);
        assert_eq!(
            LogScope::parse("branch", Some("refs/heads/x")).unwrap(),
            LogScope::Branch("refs/heads/x".into())
        );
        assert_eq!(
            LogScope::parse("tag", Some("refs/tags/v1")).unwrap(),
            LogScope::Tag("refs/tags/v1".into())
        );
        assert!(LogScope::parse("tag", Some("refs/heads/x")).is_err());
        assert!(LogScope::parse("tag", Some("refs/tags/--all")).is_err());
        assert!(LogScope::parse("tag", None).is_err());
        assert!(LogScope::parse("branch", Some("refs/tags/v1")).is_err());
        assert!(LogScope::parse("branch", Some("--all")).is_err());
        assert!(LogScope::parse("branch", None).is_err());
        assert!(LogScope::parse("current", Some("refs/heads/x")).is_err());
        assert!(LogScope::parse("every", None).is_err());
    }

    #[test]
    fn parses_a_commit_detail_with_a_multi_line_message() {
        let out = format!("{H1}\0{H2}\0Sam\0sam@example.com\02026-12-01T10:00:00Z\0Kim\02026-12-02T10:00:00Z\0Subject\n\nBody line\n\0");
        let detail = parse_detail(out.as_bytes()).unwrap();
        assert_eq!(detail.parents, vec![H2.to_string()]);
        assert_eq!(detail.author_email, "sam@example.com");
        assert_eq!(detail.committer, "Kim");
        assert_eq!(detail.message, "Subject\n\nBody line");
        assert!(parse_detail(b"x\0").is_none());
    }
}
