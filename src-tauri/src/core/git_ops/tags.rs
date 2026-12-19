//! The repository's tags. Whether a tag is on a remote needs the network,
//! so it is not shown.

use serde::Serialize;

use super::GitRepo;

/// The `for-each-ref` format for [`parse_tags`]. Fields are NUL-separated
/// and records end at a line feed, which no tag name or subject holds.
const TAG_FORMAT: &str =
    "--format=%(refname)%00%(objecttype)%00%(objectname)%00%(*objectname)%00%(creatordate:iso-strict)%00%(contents:subject)";

/// Tags listed, newest first. Older ones are left out.
pub const MAX_TAGS: usize = 2000;
const MAX_TAGS_ARG: &str = "--count=2000";

/// One tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagInfo {
    pub name: String,
    /// An annotated tag is an object with its own message and date. A
    /// lightweight tag is only a name for a commit.
    pub annotated: bool,
    /// The object the tag names: for an annotated tag, the one it points at.
    pub target: String,
    /// The tagger's date for an annotated tag, else the commit's. ISO 8601.
    pub date: String,
    /// The tag's message for an annotated tag, else the commit's subject.
    pub subject: String,
}

/// Parse `for-each-ref` output written with [`TAG_FORMAT`].
pub(crate) fn parse_tags(output: &[u8]) -> Vec<TagInfo> {
    String::from_utf8_lossy(output)
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.splitn(6, '\0').collect();
            let [full_ref, kind, object, peeled, date, subject] = fields.as_slice() else {
                return None;
            };
            let name = full_ref.strip_prefix("refs/tags/")?;
            let annotated = *kind == "tag";
            let target = if annotated && !peeled.is_empty() {
                peeled
            } else {
                object
            };
            Some(TagInfo {
                name: name.to_string(),
                annotated,
                target: target.to_string(),
                date: date.to_string(),
                subject: subject.to_string(),
            })
        })
        .collect()
}

impl GitRepo {
    /// Every tag, newest first.
    pub fn tags(&self) -> Result<Vec<TagInfo>, String> {
        Ok(parse_tags(&self.output(
            &[
                "for-each-ref",
                "--sort=-creatordate",
                MAX_TAGS_ARG,
                TAG_FORMAT,
                "refs/tags",
            ],
            "for-each-ref",
        )?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tag_count_argument_matches_the_cap() {
        assert_eq!(MAX_TAGS_ARG, format!("--count={MAX_TAGS}"));
    }

    #[test]
    fn parses_annotated_and_lightweight_tags() {
        let out = "refs/tags/v1\0tag\0aaaa\0bbbb\02026-12-01T10:00:00Z\0Release 1\n\
refs/tags/light\0commit\0cccc\0\02026-11-01T10:00:00Z\0feat: x\n\
refs/heads/not-a-tag\0commit\0dddd\0\0\0\n";
        let tags = parse_tags(out.as_bytes());
        assert_eq!(tags.len(), 2);
        assert!(tags[0].annotated);
        assert_eq!(tags[0].target, "bbbb");
        assert_eq!(tags[0].subject, "Release 1");
        assert!(!tags[1].annotated);
        assert_eq!(tags[1].target, "cccc");
    }
}
