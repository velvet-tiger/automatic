//! "What's new" release notes shown once after the app updates.
//!
//! The notes come from `CHANGELOG.md`, bundled at build time. That file is
//! the one the release workflow publishes, so the modal and the GitHub
//! release always say the same thing.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::settings::{read_settings, write_settings};

const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");

/// The version this binary was built as.
const RUNNING_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Changelog subsections written for maintainers, not users.
const INTERNAL_SECTIONS: &[&str] = &["internal"];

/// What the app should do about release notes at launch.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum WhatsNewAction {
    /// The running version is already recorded as seen.
    None,
    /// Record the running version without showing anything: a fresh install,
    /// or an update whose version has no changelog notes.
    Record,
    /// Show these notes, then record the running version when closed.
    Show { notes: String },
}

/// Response returned by `get_whats_new`.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct WhatsNewResponse {
    /// The running app version.
    pub version: String,
    #[serde(flatten)]
    pub action: WhatsNewAction,
}

/// Decide what to do at launch. Reads settings only.
///
/// A settings file that cannot be read is an error. The frontend shows
/// nothing in that case, as the settings banner is already on screen.
pub fn get_whats_new() -> Result<WhatsNewResponse, String> {
    let settings = read_settings()?;
    let action = decide(
        settings.whats_new_seen_version.as_deref(),
        settings.wizard_completed,
        RUNNING_VERSION,
        CHANGELOG,
    );
    Ok(WhatsNewResponse {
        version: RUNNING_VERSION.to_string(),
        action,
    })
}

/// Record the running version as seen, so its notes are not shown again.
pub fn mark_whats_new_seen() -> Result<(), String> {
    let mut settings = read_settings()?;
    if settings.whats_new_seen_version.as_deref() == Some(RUNNING_VERSION) {
        return Ok(());
    }
    settings.whats_new_seen_version = Some(RUNNING_VERSION.to_string());
    write_settings(&settings)
}

/// The show/record rules.
///
/// No version was recorded before this feature shipped, so a missing
/// version alone cannot tell a fresh install from an update. A completed
/// first-run wizard can: it means the app ran before. A fresh install is
/// recorded silently, because the wizard greets those users instead.
fn decide(
    seen: Option<&str>,
    wizard_completed: bool,
    running: &str,
    changelog: &str,
) -> WhatsNewAction {
    if seen == Some(running) {
        return WhatsNewAction::None;
    }
    if seen.is_none() && !wizard_completed {
        return WhatsNewAction::Record;
    }
    match release_notes(changelog, running) {
        Some(notes) => WhatsNewAction::Show { notes },
        None => WhatsNewAction::Record,
    }
}

/// The user-facing notes for `version`, or `None` when the changelog has no
/// section for it or the section is empty.
///
/// A section starts at `## [version]` and ends at the next `## ` heading or
/// a `---` rule, the same bounds the release workflow uses. Internal
/// subsections are dropped, and links are reduced to their text because the
/// markdown preview does not render links.
fn release_notes(changelog: &str, version: &str) -> Option<String> {
    let mut lines = changelog.lines();
    lines.find(|line| section_version(line) == Some(version))?;

    let mut kept = Vec::new();
    let mut in_internal = false;
    for line in lines {
        if line.starts_with("## ") || line.trim() == "---" {
            break;
        }
        if let Some(title) = line.strip_prefix("### ") {
            in_internal = INTERNAL_SECTIONS.contains(&title.trim().to_lowercase().as_str());
        }
        if !in_internal {
            kept.push(strip_links(line));
        }
    }

    let notes = kept.join("\n").trim().to_string();
    if notes.is_empty() {
        None
    } else {
        Some(notes)
    }
}

/// The version in a `## [1.2.3] - date` heading.
fn section_version(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("## [")?;
    rest.split_once(']').map(|(version, _)| version)
}

/// Remove commit references such as ` ([a00eece](url), [4332bb2](url))` and
/// replace any other `[text](url)` with `text`.
fn strip_links(line: &str) -> String {
    static COMMIT_REFS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\s*\((?:\[[0-9a-f]{7,40}\]\([^)\s]*\)(?:,\s*)?)+\)").expect("valid regex")
    });
    static LINK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\[([^\]]+)\]\([^)\s]*\)").expect("valid regex"));
    let without_refs = COMMIT_REFS.replace_all(line, "");
    LINK.replace_all(&without_refs, "$1").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Changelog

## [Unreleased]

- Not out yet.

## [1.45.0-beta.1] - 2026-12-01

### Added

- A beta feature.

## [1.45.0] - 2026-12-02

### Added

- The release notes show after an update. ([abc1234](https://github.com/x/y/commit/abc1234), [def5678](https://github.com/x/y/commit/def5678))
- See [the docs](https://example.com/docs) for more.

### Internal

- A refactor nobody needs to read about.

### Fixed

- A fix.

## [1.4.0] - 2026-01-01

- Older.

---

## [1.3.0] — 2025-12-01

- Oldest.

## [1.2.0] - 2025-11-01

### Internal

- Only internal work.
";

    #[test]
    fn notes_for_a_present_version() {
        let notes = release_notes(SAMPLE, "1.45.0").expect("section");
        assert_eq!(
            notes,
            "### Added\n\n\
             - The release notes show after an update.\n\
             - See the docs for more.\n\n\
             ### Fixed\n\n\
             - A fix."
        );
    }

    #[test]
    fn notes_for_an_absent_version() {
        assert_eq!(release_notes(SAMPLE, "9.9.9"), None);
        assert_eq!(release_notes(SAMPLE, "1.4"), None);
        assert_eq!(release_notes(SAMPLE, "Unreleased").as_deref(), Some("- Not out yet."));
    }

    #[test]
    fn a_prerelease_matches_only_its_own_section() {
        assert_eq!(
            release_notes(SAMPLE, "1.45.0-beta.1").as_deref(),
            Some("### Added\n\n- A beta feature.")
        );
        assert_eq!(release_notes(SAMPLE, "1.45.0-beta.2"), None);
    }

    #[test]
    fn a_rule_or_em_dash_heading_bounds_a_section() {
        assert_eq!(release_notes(SAMPLE, "1.4.0").as_deref(), Some("- Older."));
        assert_eq!(release_notes(SAMPLE, "1.3.0").as_deref(), Some("- Oldest."));
    }

    #[test]
    fn a_section_with_only_internal_notes_shows_nothing() {
        assert_eq!(release_notes(SAMPLE, "1.2.0"), None);
    }

    #[test]
    fn the_seen_version_shows_nothing() {
        assert_eq!(decide(Some("1.45.0"), true, "1.45.0", SAMPLE), WhatsNewAction::None);
    }

    #[test]
    fn a_fresh_install_records_silently() {
        assert_eq!(decide(None, false, "1.45.0", SAMPLE), WhatsNewAction::Record);
    }

    #[test]
    fn an_update_shows_the_running_versions_notes() {
        let expected = WhatsNewAction::Show {
            notes: release_notes(SAMPLE, "1.45.0").expect("section"),
        };
        assert_eq!(decide(Some("1.44.0"), true, "1.45.0", SAMPLE), expected);
        // Users who updated from a version that never recorded one.
        assert_eq!(decide(None, true, "1.45.0", SAMPLE), expected);
    }

    #[test]
    fn an_update_without_notes_records_silently() {
        assert_eq!(decide(Some("1.44.0"), true, "9.9.9", SAMPLE), WhatsNewAction::Record);
    }

    #[test]
    fn the_response_serialises_flat() {
        let response = WhatsNewResponse {
            version: "1.45.0".into(),
            action: WhatsNewAction::Show { notes: "- A".into() },
        };
        assert_eq!(
            serde_json::to_value(&response).expect("json"),
            serde_json::json!({ "version": "1.45.0", "action": "show", "notes": "- A" })
        );
    }

    #[test]
    fn mark_seen_records_the_running_version() {
        let _home = crate::core::temp_test_home();
        assert_eq!(get_whats_new().expect("read").action, WhatsNewAction::Record);
        mark_whats_new_seen().expect("record");
        assert_eq!(
            read_settings().expect("read").whats_new_seen_version.as_deref(),
            Some(RUNNING_VERSION)
        );
        assert_eq!(get_whats_new().expect("read").action, WhatsNewAction::None);
    }

    #[test]
    fn the_bundled_changelog_parses_for_the_running_version() {
        // A release must ship with its changelog section. Between releases the
        // version is the last one released, which has a section too.
        assert!(
            release_notes(CHANGELOG, RUNNING_VERSION).is_some(),
            "CHANGELOG.md has no section for {RUNNING_VERSION}"
        );
    }
}
