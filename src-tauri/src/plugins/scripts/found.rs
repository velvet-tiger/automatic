//! Reads the scripts a project's own files define.
//!
//! Repository files are untrusted. The readers in `dev_servers::suggestions`
//! never run a tool and bound what they read. A script here also becomes a
//! line for the user's shell, so [`is_plain_command`] drops any line with a
//! character a shell could act on.

use std::path::Path;

use crate::plugins::dev_servers::detect::detect_runners;
use crate::plugins::dev_servers::suggestions::{list_suggestions_inside, shortened};
use crate::plugins::dev_servers::PackageManager;

/// What `cargo` can always do in a folder with a `Cargo.toml`.
const CARGO_COMMANDS: &[&str] = &["build", "check", "test"];

/// The longest message about a file, in characters.
const MAX_PROBLEM_CHARS: usize = 400;

/// A script defined by a project file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundScript {
    pub name: String,
    pub command: String,
    /// What the file says it runs, when that adds something to `command`.
    pub detail: Option<String>,
    /// The file's name.
    pub file: String,
}

/// The scripts the files in `dir` define, grouped by file, and a message for
/// each file that could not be read. One bad file does not hide the rest.
pub fn find_scripts(dir: &Path) -> (Vec<FoundScript>, Vec<String>) {
    let mut found = Vec::new();
    let mut problems = Vec::new();
    for (runner, file) in detect_runners(dir) {
        match list_suggestions_inside(dir, runner) {
            Ok(suggestions) => {
                let entries = suggestions.into_iter().map(|suggestion| (suggestion.name, suggestion.command));
                found.extend(
                    entries
                        .chain(extra_commands(runner))
                        .map(|(name, detail)| found_script(runner, &file, name, detail))
                        .filter(|script| is_plain_command(&script.command)),
                );
            }
            Err(e) => problems.push(one_line(&e)),
        }
    }
    (found, problems)
}

/// `problem` as one short line. A parser's message can repeat text from the
/// file, and agents read it.
fn one_line(problem: &str) -> String {
    let line: String = problem.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    shortened(&line, MAX_PROBLEM_CHARS)
}

fn extra_commands(runner: PackageManager) -> Vec<(String, String)> {
    let names = if runner == PackageManager::Cargo { CARGO_COMMANDS } else { &[] };
    names.iter().map(|name| (name.to_string(), runner.command_line(name))).collect()
}

fn found_script(runner: PackageManager, file: &str, name: String, detail: String) -> FoundScript {
    let command = runner.command_line(&name);
    FoundScript {
        detail: Some(detail).filter(|detail| !detail.trim().is_empty() && *detail != command),
        name,
        command,
        file: file.to_string(),
    }
}

/// Whether every character of `command` is one that neither a POSIX shell nor
/// PowerShell gives a meaning. An allow list, because the names come from a
/// repository and the whole line goes to the shell.
fn is_plain_command(command: &str) -> bool {
    command.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | ':' | '/' | '+'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn folder(files: &[(&str, &str)]) -> TempDir {
        let tmp = TempDir::new().unwrap();
        for (name, text) in files {
            std::fs::write(tmp.path().join(name), text).unwrap();
        }
        tmp
    }

    fn commands(files: &[(&str, &str)]) -> Vec<String> {
        let (found, problems) = find_scripts(folder(files).path());
        assert_eq!(problems, Vec::<String>::new());
        found.into_iter().map(|script| script.command).collect()
    }

    #[test]
    fn finds_npm_scripts_and_make_targets_together() {
        let tmp = folder(&[
            ("package.json", r#"{"scripts":{"dev":"vite","test:unit":"vitest run"}}"#),
            ("Makefile", "check: build\n\ttrue\nbuild:\n\ttrue\n"),
        ]);
        let (found, problems) = find_scripts(tmp.path());
        assert!(problems.is_empty());
        let rows: Vec<_> = found.iter().map(|s| (s.command.as_str(), s.file.as_str(), s.detail.as_deref())).collect();
        assert_eq!(
            rows,
            vec![
                ("npm run dev", "package.json", Some("vite")),
                ("npm run test:unit", "package.json", Some("vitest run")),
                ("make build", "Makefile", None),
                ("make check", "Makefile", None),
            ]
        );
    }

    #[test]
    fn a_lockfile_picks_the_package_manager() {
        let package = ("package.json", r#"{"scripts":{"dev":"vite"}}"#);
        assert_eq!(commands(&[package, ("pnpm-lock.yaml", "")]), ["pnpm run dev"]);
        assert_eq!(commands(&[package, ("yarn.lock", "")]), ["yarn run dev"]);
        assert_eq!(commands(&[package, ("bun.lock", "")]), ["bun run dev"]);
    }

    #[test]
    fn cargo_gets_its_usual_commands() {
        assert_eq!(
            commands(&[("Cargo.toml", "[workspace]\nmembers = []\n")]),
            ["cargo build", "cargo check", "cargo test"]
        );
    }

    /// A line in the list goes to the user's shell as it stands.
    #[test]
    fn names_a_shell_could_act_on_are_never_offered() {
        let names = [
            "a;rm -rf ~", "a;b", "$(id)", "`id`", "a|b", "a&b", "a>b", "a(b)", "a\\b", "a*", "a?", "[a]", "{a,b}", "~", "!a",
            "a#b", "a\nb", "a'b", "a\"b", "@a", "a=b", "-x", "a b", "é",
        ];
        let scripts: serde_json::Map<String, serde_json::Value> =
            names.iter().map(|name| (name.to_string(), "true".into())).chain([("ok".to_string(), "true".into())]).collect();
        let package = serde_json::json!({ "scripts": scripts }).to_string();
        assert_eq!(commands(&[("package.json", &package)]), ["npm run ok"]);
    }

    #[test]
    fn a_broken_file_is_reported_and_the_others_still_list() {
        let tmp = folder(&[("package.json", "{ nope"), ("Makefile", "build:\n\ttrue\n")]);
        let (found, problems) = find_scripts(tmp.path());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].command, "make build");
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("package.json"), "{}", problems[0]);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_file_outside_the_folder_is_not_read() {
        let outside = folder(&[("secrets", "hunter2: x\n")]);
        let tmp = folder(&[("rules.mk", "inner:\n\ttrue\n")]);
        for name in ["Cargo.toml", "GNUmakefile"] {
            std::os::unix::fs::symlink(outside.path().join("secrets"), tmp.path().join(name)).unwrap();
        }
        let (found, problems) = find_scripts(tmp.path());
        assert_eq!(found, vec![]);
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems.iter().all(|p| p.contains("inside the project") && !p.contains("hunter2")), "{problems:?}");

        std::fs::remove_file(tmp.path().join("Cargo.toml")).unwrap();
        std::fs::remove_file(tmp.path().join("GNUmakefile")).unwrap();
        std::os::unix::fs::symlink("rules.mk", tmp.path().join("GNUmakefile")).unwrap();
        assert_eq!(find_scripts(tmp.path()).0[0].command, "make inner", "a link inside the folder is fine");
    }

    #[cfg(unix)]
    #[test]
    fn a_binary_folder_outside_the_project_is_not_listed() {
        let outside = folder(&[("private.rs", "")]);
        let manifest = "[package]\nname = \"app\"\nedition = \"2021\"\n";
        let tmp = folder(&[("Cargo.toml", manifest)]);
        let bin = tmp.path().join("src/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(tmp.path().join("src/main.rs"), "").unwrap();
        std::fs::write(bin.join("tool.rs"), "").unwrap();
        let listed = || find_scripts(tmp.path()).0.into_iter().map(|s| s.command).collect::<Vec<_>>();
        assert!(listed().contains(&"cargo run --bin tool".to_string()), "{:?}", listed());

        std::fs::remove_dir_all(&bin).unwrap();
        std::os::unix::fs::symlink(outside.path(), &bin).unwrap();
        assert_eq!(listed(), ["cargo run", "cargo build", "cargo check", "cargo test"]);
    }

    #[test]
    fn a_problem_is_one_short_line() {
        let line = one_line(&format!("bad\nline\u{1b}[31m{}", "x".repeat(1000)));
        assert!(line.starts_with("bad line [31mxxx") && line.ends_with('…'), "{line}");
        assert_eq!(line.chars().count(), MAX_PROBLEM_CHARS);
    }

    #[test]
    fn an_empty_folder_has_no_scripts_and_no_problems() {
        assert_eq!(commands(&[]), Vec::<String>::new());
    }
}
