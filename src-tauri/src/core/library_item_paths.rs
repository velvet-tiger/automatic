//! Resolve where a library item lives on disk, so the GUI can show it in the
//! system file manager.
//!
//! The caller passes only an item kind and its name. The path is built here
//! from the library path helpers, never taken from the caller. A path that
//! does not sit directly inside one of the kind's roots is refused, so a name
//! cannot point the file manager anywhere else.

use std::path::{Path, PathBuf};

use super::commands::is_valid_command_name;
use super::paths::{get_commands_dir, is_valid_name};
use super::skills::{get_all_skill_sources, is_valid_skill_name};
use super::subagents::{get_subagents_dir, is_valid_agent_machine_name};

/// The kinds of library item that can be shown on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryItemKind {
    Skill,
    Subagent,
    Command,
}

impl LibraryItemKind {
    /// Parse the kind name the frontend sends. Unknown kinds are refused.
    pub fn parse(kind: &str) -> Result<Self, String> {
        match kind {
            "skill" => Ok(Self::Skill),
            "subagent" => Ok(Self::Subagent),
            "command" => Ok(Self::Command),
            other => Err(format!("Unknown library item kind '{}'", other)),
        }
    }
}

/// Return the file or folder that holds a library item.
///
/// A skill resolves to its folder in the first skill source that has it,
/// in the same priority order `list_skills` uses. A sub-agent or command
/// resolves to its Markdown file in the library. Codex agents are not stored
/// in the library, so they are refused. Errors when the name is invalid, the
/// item does not exist, or the path would fall outside the kind's roots.
pub fn resolve_library_item_path(kind: LibraryItemKind, name: &str) -> Result<PathBuf, String> {
    match kind {
        LibraryItemKind::Skill => resolve_skill_dir(name),
        LibraryItemKind::Subagent => resolve_subagent_file(name),
        LibraryItemKind::Command => resolve_command_file(name),
    }
}

fn resolve_skill_dir(name: &str) -> Result<PathBuf, String> {
    if !is_valid_skill_name(name) {
        return Err(format!("Invalid skill name '{}'", name));
    }
    for source in get_all_skill_sources() {
        let root = PathBuf::from(&source.path);
        let dir = contained_child(&root, name)?;
        if dir.join("SKILL.md").exists() {
            return Ok(dir);
        }
    }
    Err(format!("Skill '{}' was not found on disk", name))
}

/// Return a skill's folder inside one named skill source (`library`,
/// `agents`, `claude`, or an agent id from `get_all_skill_sources`). Used by
/// the Skills page source badges, which open one specific copy. Errors when
/// the name is invalid, the source is unknown, or that source has no copy.
pub fn resolve_skill_source_dir(source_id: &str, name: &str) -> Result<PathBuf, String> {
    if !is_valid_skill_name(name) {
        return Err(format!("Invalid skill name '{}'", name));
    }
    for source in get_all_skill_sources().iter().filter(|s| s.id == source_id) {
        let dir = contained_child(&PathBuf::from(&source.path), name)?;
        if dir.join("SKILL.md").exists() {
            return Ok(dir);
        }
    }
    Err(format!("Skill '{}' was not found in source '{}'", name, source_id))
}

fn resolve_subagent_file(name: &str) -> Result<PathBuf, String> {
    if !is_valid_agent_machine_name(name) {
        return Err(format!("Invalid agent name '{}'", name));
    }
    // Codex agents are read from Codex's own folder, outside the library.
    if name.starts_with("codex-") && name.ends_with("-openai") {
        return Err(format!("Agent '{}' is not stored in the library", name));
    }
    let file = contained_child(&get_subagents_dir()?, &format!("{}.md", name))?;
    if file.is_file() {
        Ok(file)
    } else {
        Err(format!("Agent '{}' was not found on disk", name))
    }
}

fn resolve_command_file(name: &str) -> Result<PathBuf, String> {
    if !is_valid_command_name(name) {
        return Err(format!("Invalid command name '{}'", name));
    }
    let file = contained_child(&get_commands_dir()?, &format!("{}.md", name))?;
    if file.is_file() {
        Ok(file)
    } else {
        Err(format!("Command '{}' was not found on disk", name))
    }
}

/// Join `child` onto `root` and check that the result is a direct child of
/// `root`. This catches separators, `..`, and Windows prefixes such as `C:`,
/// which `Path::join` would let replace the root.
fn contained_child(root: &Path, child: &str) -> Result<PathBuf, String> {
    let path = root.join(child);
    let is_direct_child = is_valid_name(child)
        && path.parent() == Some(root)
        && path.file_name().and_then(|n| n.to_str()) == Some(child);
    if is_direct_child {
        Ok(path)
    } else {
        Err(format!("'{}' is outside the library folder", child))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{get_library_skills_dir, temp_test_home};
    use std::fs;

    fn write(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    #[test]
    fn parses_known_kinds_and_refuses_others() {
        assert_eq!(LibraryItemKind::parse("skill"), Ok(LibraryItemKind::Skill));
        assert_eq!(LibraryItemKind::parse("subagent"), Ok(LibraryItemKind::Subagent));
        assert_eq!(LibraryItemKind::parse("command"), Ok(LibraryItemKind::Command));
        assert!(LibraryItemKind::parse("rule").is_err());
        assert!(LibraryItemKind::parse("").is_err());
    }

    #[test]
    fn resolves_a_library_skill_to_its_folder() {
        let _home = temp_test_home();
        let dir = get_library_skills_dir().unwrap().join("my-skill");
        write(&dir.join("SKILL.md"), "---\nname: my-skill\n---\n");

        let resolved = resolve_library_item_path(LibraryItemKind::Skill, "my-skill").unwrap();
        assert_eq!(resolved, dir);
    }

    #[test]
    fn resolves_an_external_skill_inside_its_source_folder() {
        let _home = temp_test_home();
        let dir = crate::core::paths::get_agents_skills_dir().unwrap().join("ext-skill");
        write(&dir.join("SKILL.md"), "---\nname: ext-skill\n---\n");

        let resolved = resolve_library_item_path(LibraryItemKind::Skill, "ext-skill").unwrap();
        assert_eq!(resolved, dir);
    }

    #[test]
    fn resolves_a_skill_in_the_named_source_only() {
        let _home = temp_test_home();
        let lib = get_library_skills_dir().unwrap().join("both");
        write(&lib.join("SKILL.md"), "---\nname: both\n---\n");
        let ext = crate::core::paths::get_agents_skills_dir().unwrap().join("both");
        write(&ext.join("SKILL.md"), "---\nname: both\n---\n");

        assert_eq!(resolve_skill_source_dir("library", "both").unwrap(), lib);
        assert_eq!(resolve_skill_source_dir("agents", "both").unwrap(), ext);
        assert!(resolve_skill_source_dir("claude", "both").is_err());
        assert!(resolve_skill_source_dir("nope", "both").is_err());
        for name in ["../both", "..", "/etc", "a/b", "a\\b", ".hidden"] {
            assert!(resolve_skill_source_dir("library", name).is_err(), "'{}'", name);
        }
    }

    #[test]
    fn resolves_subagent_and_command_files() {
        let _home = temp_test_home();
        let agent = get_subagents_dir().unwrap().join("reviewer.md");
        write(&agent, "---\nname: Reviewer\n---\n");
        let command = get_commands_dir().unwrap().join("deploy.md");
        write(&command, "---\ndescription: Deploy\n---\n");

        assert_eq!(
            resolve_library_item_path(LibraryItemKind::Subagent, "reviewer").unwrap(),
            agent
        );
        assert_eq!(
            resolve_library_item_path(LibraryItemKind::Command, "deploy").unwrap(),
            command
        );
    }

    #[test]
    fn refuses_missing_items() {
        let _home = temp_test_home();
        assert!(resolve_library_item_path(LibraryItemKind::Skill, "nope").is_err());
        assert!(resolve_library_item_path(LibraryItemKind::Subagent, "nope").is_err());
        assert!(resolve_library_item_path(LibraryItemKind::Command, "nope").is_err());
    }

    #[test]
    fn refuses_names_that_escape_the_library() {
        let _home = temp_test_home();
        // A real file one level above the commands folder must stay unreachable.
        let outside = get_commands_dir().unwrap().parent().unwrap().join("secret.md");
        write(&outside, "secret");

        for name in ["../secret", "..", "/etc/passwd", "a/b", "a\\b", "C:secret", ".hidden"] {
            for kind in [
                LibraryItemKind::Skill,
                LibraryItemKind::Subagent,
                LibraryItemKind::Command,
            ] {
                assert!(
                    resolve_library_item_path(kind, name).is_err(),
                    "{:?} '{}' should be refused",
                    kind,
                    name
                );
            }
        }
    }

    #[test]
    fn refuses_codex_agents_even_when_a_library_file_exists() {
        let _home = temp_test_home();
        write(&get_subagents_dir().unwrap().join("codex-foo-openai.md"), "x");
        assert!(resolve_library_item_path(LibraryItemKind::Subagent, "codex-foo-openai").is_err());
    }

    #[test]
    fn contained_child_refuses_paths_that_replace_the_root() {
        let root = Path::new("/lib/commands");
        assert!(contained_child(root, "ok.md").is_ok());
        assert!(contained_child(root, "/abs.md").is_err());
        assert!(contained_child(root, "../up.md").is_err());
        assert!(contained_child(root, "").is_err());
    }
}
