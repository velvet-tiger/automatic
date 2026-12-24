//! Removes what older versions stored for Discover collections, which are no
//! longer supported. Skill groups (`skill-collections.json`) are another
//! feature and are not touched.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use super::discover_data::get_discover_dir;
use super::remote_sources::drop_stored_collection_fields;

/// The files older versions kept in the `discover` folder: the catalogue,
/// the record of bundled slugs, and the catalogue's lock file.
///
/// The `collections.json.unreadable-*` backups are left out on purpose. An
/// older version made one when it could not read the catalogue, so a backup
/// may hold the only copy of an entry the user added.
const COLLECTION_FILES: [&str; 3] = [
    "collections.json",
    "bundled-collections.json",
    "collections.json.lock",
];

/// Delete the stored collections catalogue with its record and lock files,
/// and drop the collection fields from each registered source. Installed
/// skills, servers and other items are not touched.
///
/// Returns each problem met. None stops the other steps, and startup tries
/// again next time. Safe to repeat, and safe while another process runs it.
pub fn remove_stored_collections() -> Vec<String> {
    let mut problems = Vec::new();
    match get_discover_dir() {
        Ok(dir) => {
            for name in COLLECTION_FILES {
                problems.extend(remove_file_if_present(&dir.join(name)).err());
            }
        }
        Err(e) => problems.push(e),
    }
    problems.extend(drop_stored_collection_fields().err());
    problems
}

/// Delete the file at `path`. A missing file is fine: another process may
/// have deleted it first. A link is deleted, not followed.
fn remove_file_if_present(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => {
            Err(format!("Failed to delete {}: {}", path.display(), e))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{get_automatic_dir, with_test_home};
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn with_temp_home<T>(test: impl FnOnce() -> T) -> T {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), test)
    }

    fn write(relative: &str, content: &str) {
        let path = get_automatic_dir().expect("dir").join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("create folder");
        fs::write(path, content).expect("write");
    }

    /// Every file under the data folder with its content.
    fn snapshot() -> BTreeMap<PathBuf, String> {
        fn walk(dir: &Path, found: &mut BTreeMap<PathBuf, String>) {
            for entry in fs::read_dir(dir).expect("list").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, found);
                } else {
                    let content = fs::read_to_string(&path).expect("read");
                    found.insert(path, content);
                }
            }
        }
        let mut found = BTreeMap::new();
        walk(&get_automatic_dir().expect("dir"), &mut found);
        found
    }

    /// What an older version leaves: catalogue files, and items that must
    /// all survive. Returns the files that must survive.
    fn plant_old_data() -> BTreeMap<PathBuf, String> {
        for (path, content) in [
            ("discover/mcp-servers.json", "[]"),
            ("discover/templates.json", "[]"),
            ("discover/featured-community.json", "[]"),
            ("skill-collections.json", r#"{"a-skill":"Mine"}"#),
            ("skills.json", "{}"),
            ("source-provenance.json", r#"{"skill:a-skill":"acme/kit"}"#),
            ("library/skills/a-skill/SKILL.md", "# A skill"),
            ("library/skills/a-skill/collections.json", "[]"),
            ("mcp_servers/a-server.json", "{}"),
            ("library/rules/a-rule.json", "{}"),
        ] {
            write(path, content);
        }
        let kept = snapshot();
        for name in COLLECTION_FILES {
            write(&format!("discover/{name}"), "not even json");
        }
        kept
    }

    #[test]
    fn only_the_catalogue_files_are_deleted_and_a_repeat_changes_nothing() {
        with_temp_home(|| {
            let kept = plant_old_data();

            assert_eq!(remove_stored_collections(), Vec::<String>::new());
            assert_eq!(snapshot(), kept);

            assert_eq!(remove_stored_collections(), Vec::<String>::new());
            assert_eq!(snapshot(), kept);
        });
    }

    #[test]
    fn backups_of_an_unreadable_catalogue_are_kept() {
        with_temp_home(|| {
            write("discover/collections.json.unreadable-1700000000", "mine");
            write("discover/collections.json.unreadable-1700000000-1", "mine too");
            let backups = snapshot();
            write("discover/collections.json", "[]");

            assert_eq!(remove_stored_collections(), Vec::<String>::new());

            assert_eq!(snapshot(), backups);
        });
    }

    #[test]
    fn a_new_install_has_nothing_to_remove() {
        with_temp_home(|| {
            assert_eq!(remove_stored_collections(), Vec::<String>::new());
        });
    }

    #[test]
    fn a_problem_is_reported_and_does_not_stop_the_rest() {
        with_temp_home(|| {
            write("discover/collections.json/inside", "a folder in its place");
            write("discover/bundled-collections.json", "[]");
            write("sources.json", "not json");

            let problems = remove_stored_collections();

            assert_eq!(problems.len(), 2, "{problems:?}");
            assert!(problems[0].contains("collections.json"), "{problems:?}");
            assert!(problems[1].contains("sources.json"), "{problems:?}");
            let dir = get_automatic_dir().expect("dir");
            assert!(!dir.join("discover/bundled-collections.json").exists());
            assert_eq!(
                fs::read_to_string(dir.join("sources.json")).expect("read"),
                "not json"
            );
        });
    }

    #[test]
    fn two_processes_can_clean_up_at_the_same_time() {
        let temp = tempfile::tempdir().expect("tempdir");
        let home = temp.path().to_path_buf();
        let source = |slugs: &str| {
            format!(
                r#"[{{"repo":"acme/kit","name":"kit","version":"1.0.0","pin":{{"strategy":"branch","ref":"main"}},"last_fetched":"","commit_sha":"","resources":{{"skills":["a-skill"]}}{slugs}}}]"#
            )
        };
        let kept = with_test_home(home.clone(), || {
            let kept = plant_old_data();
            write("sources.json", &source(r#","collection_slugs":["starter"]"#));
            kept
        });

        let runs: Vec<_> = (0..8)
            .map(|_| {
                let home = home.clone();
                std::thread::spawn(move || with_test_home(home, remove_stored_collections))
            })
            .collect();
        for run in runs {
            assert_eq!(run.join().expect("no panic"), Vec::<String>::new());
        }

        with_test_home(home, || {
            let mut after = snapshot();
            let dir = get_automatic_dir().expect("dir");
            let sources = after.remove(&dir.join("sources.json")).expect("sources.json");
            let parsed: serde_json::Value = serde_json::from_str(&sources).expect("parse");
            let expected: serde_json::Value = serde_json::from_str(&source("")).expect("parse");
            assert_eq!(parsed, expected);
            after.remove(&dir.join("sources.json.lock"));
            assert_eq!(after, kept);
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_place_of_the_catalogue_is_deleted_not_followed() {
        with_temp_home(|| {
            write("elsewhere.json", "keep me");
            write("discover/templates.json", "[]");
            let dir = get_automatic_dir().expect("dir");
            let link = dir.join("discover/collections.json");
            std::os::unix::fs::symlink(dir.join("elsewhere.json"), &link).expect("plant link");

            assert_eq!(remove_stored_collections(), Vec::<String>::new());

            assert!(fs::symlink_metadata(&link).is_err());
            assert_eq!(
                fs::read_to_string(dir.join("elsewhere.json")).expect("read"),
                "keep me"
            );
        });
    }
}
