//! The REST calls: request paths and bodies, the response shapes they read,
//! and the pure mapping from those to [`super::types`].

use serde::{Deserialize, Serialize};

use super::types::{MergeMethod, PullFile, PullFiles, ReviewEvent};
use super::validate::RepoSlug;

/// Files per page. GitHub's maximum.
pub(crate) const FILES_PER_PAGE: usize = 100;
/// The most files read for one pull request. GitHub itself lists at most
/// 3000.
pub(crate) const MAX_FILES: usize = 1000;
/// The most diff text kept for one pull request, in bytes. Files past it
/// are listed without their diff.
pub(crate) const MAX_PATCH_BYTES: usize = 4 * 1024 * 1024;

/// `GET /user`.
pub(crate) const USER_PATH: &str = "/user";

/// `GET /repos/{owner}/{repo}/pulls/{number}/files?per_page=..&page=..`.
/// `page` starts at 1.
pub(crate) fn files_path(slug: &RepoSlug, number: u64, page: usize) -> String {
    format!(
        "/repos/{}/{}/pulls/{}/files?per_page={}&page={}",
        slug.owner(),
        slug.name(),
        number,
        FILES_PER_PAGE,
        page
    )
}

/// `POST /repos/{owner}/{repo}/pulls/{number}/reviews`.
pub(crate) fn reviews_path(slug: &RepoSlug, number: u64) -> String {
    format!("/repos/{}/{}/pulls/{}/reviews", slug.owner(), slug.name(), number)
}

/// `PUT /repos/{owner}/{repo}/pulls/{number}/merge`.
pub(crate) fn merge_path(slug: &RepoSlug, number: u64) -> String {
    format!("/repos/{}/{}/pulls/{}/merge", slug.owner(), slug.name(), number)
}

/// The signed-in user.
#[derive(Debug, Deserialize)]
pub(crate) struct User {
    pub login: String,
}

/// GitHub's error body.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ErrorBody {
    pub message: Option<String>,
}

/// One entry of `pulls/{n}/files`.
#[derive(Debug, Deserialize)]
pub(crate) struct RawFile {
    pub filename: String,
    pub previous_filename: Option<String>,
    pub status: String,
    #[serde(default)]
    pub additions: u64,
    #[serde(default)]
    pub deletions: u64,
    pub patch: Option<String>,
}

/// The files read so far, and whether to read another page.
#[derive(Debug, Default)]
pub(crate) struct FileCollector {
    files: Vec<PullFile>,
    patch_bytes: usize,
    truncated: bool,
}

impl FileCollector {
    /// Add one page. Returns true when another page should be read: this
    /// one was full and the file limit is not reached.
    pub(crate) fn add_page(&mut self, page: Vec<RawFile>) -> bool {
        let full = page.len() >= FILES_PER_PAGE;
        for raw in page {
            if self.files.len() >= MAX_FILES {
                self.truncated = true;
                return false;
            }
            let patch = match raw.patch {
                Some(patch) if self.patch_bytes + patch.len() <= MAX_PATCH_BYTES => {
                    self.patch_bytes += patch.len();
                    Some(patch)
                }
                _ => {
                    self.truncated = true;
                    None
                }
            };
            self.files.push(PullFile {
                filename: raw.filename,
                previous_filename: raw.previous_filename,
                status: raw.status,
                additions: raw.additions,
                deletions: raw.deletions,
                patch,
            });
        }
        if full && self.files.len() >= MAX_FILES {
            // The limit was reached on a full page, so more files may exist.
            self.truncated = true;
            return false;
        }
        full
    }

    pub(crate) fn finish(self) -> PullFiles {
        PullFiles { files: self.files, truncated: self.truncated }
    }
}

/// The body of a review.
#[derive(Debug, Serialize)]
pub(crate) struct ReviewBody<'a> {
    pub event: ReviewEvent,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<&'a str>,
    /// The commit the user reviewed.
    pub commit_id: &'a str,
}

/// Build a review body. Request changes and comment need text.
pub(crate) fn review_body<'a>(event: ReviewEvent, body: &'a str, commit_id: &'a str) -> Result<ReviewBody<'a>, String> {
    let text = body.trim();
    if event.needs_body() && text.is_empty() {
        return Err("Write a comment for this review".to_string());
    }
    Ok(ReviewBody { event, body: (!text.is_empty()).then_some(body), commit_id })
}

/// The body of a merge. `sha` makes GitHub refuse the merge if the branch
/// moved since the user looked at it.
#[derive(Debug, Serialize)]
pub(crate) struct MergeBody<'a> {
    pub merge_method: MergeMethod,
    pub sha: &'a str,
}

/// GitHub's answer to a merge.
#[derive(Debug, Deserialize)]
pub(crate) struct MergeResponse {
    #[serde(default)]
    pub merged: bool,
    #[serde(default)]
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(name: &str, patch: Option<&str>) -> RawFile {
        RawFile {
            filename: name.into(),
            previous_filename: None,
            status: "modified".into(),
            additions: 1,
            deletions: 0,
            patch: patch.map(str::to_string),
        }
    }

    #[test]
    fn builds_paths_from_checked_slugs() {
        let slug = RepoSlug::new("acme", "web").unwrap();
        assert_eq!(files_path(&slug, 7, 2), "/repos/acme/web/pulls/7/files?per_page=100&page=2");
        assert_eq!(reviews_path(&slug, 7), "/repos/acme/web/pulls/7/reviews");
        assert_eq!(merge_path(&slug, 7), "/repos/acme/web/pulls/7/merge");
    }

    #[test]
    fn reads_the_next_page_only_after_a_full_one() {
        let mut files = FileCollector::default();
        let page: Vec<RawFile> = (0..FILES_PER_PAGE).map(|i| raw(&format!("f{i}"), Some("@@"))).collect();
        assert!(files.add_page(page));
        assert!(!files.add_page(vec![raw("last", Some("@@"))]));
        let result = files.finish();
        assert_eq!(result.files.len(), FILES_PER_PAGE + 1);
        assert!(!result.truncated);
    }

    #[test]
    fn a_file_without_a_patch_marks_the_list_truncated() {
        let mut files = FileCollector::default();
        files.add_page(vec![raw("image.png", None), raw("a.rs", Some("@@ -1 +1 @@"))]);
        let result = files.finish();
        assert!(result.truncated);
        assert_eq!(result.files[0].patch, None);
        assert!(result.files[1].patch.is_some());
    }

    #[test]
    fn stops_at_the_file_limit() {
        let mut files = FileCollector::default();
        let mut more = true;
        while more {
            let page: Vec<RawFile> = (0..FILES_PER_PAGE).map(|i| raw(&format!("f{i}"), Some("x"))).collect();
            more = files.add_page(page);
        }
        let result = files.finish();
        assert_eq!(result.files.len(), MAX_FILES);
        assert!(result.truncated);
    }

    #[test]
    fn drops_diffs_past_the_byte_limit() {
        let mut files = FileCollector::default();
        let big = "x".repeat(MAX_PATCH_BYTES);
        files.add_page(vec![raw("big", Some(&big)), raw("small", Some("y"))]);
        let result = files.finish();
        assert!(result.files[0].patch.is_some());
        assert_eq!(result.files[1].patch, None);
        assert!(result.truncated);
    }

    #[test]
    fn review_bodies_need_text_except_for_approve() {
        let oid = "a".repeat(40);
        assert!(review_body(ReviewEvent::Comment, "  ", &oid).is_err());
        assert!(review_body(ReviewEvent::RequestChanges, "", &oid).is_err());
        let approve = review_body(ReviewEvent::Approve, "", &oid).unwrap();
        assert_eq!(
            serde_json::to_value(&approve).unwrap(),
            serde_json::json!({ "event": "APPROVE", "commit_id": oid })
        );
        let comment = review_body(ReviewEvent::RequestChanges, "Fix the tests", &oid).unwrap();
        assert_eq!(
            serde_json::to_value(&comment).unwrap(),
            serde_json::json!({ "event": "REQUEST_CHANGES", "body": "Fix the tests", "commit_id": oid })
        );
    }

    #[test]
    fn merge_body_names_the_method_and_commit() {
        let body = MergeBody { merge_method: MergeMethod::Squash, sha: "abc" };
        assert_eq!(
            serde_json::to_value(&body).unwrap(),
            serde_json::json!({ "merge_method": "squash", "sha": "abc" })
        );
    }
}
