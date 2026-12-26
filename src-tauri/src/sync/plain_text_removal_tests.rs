//! The removal takes every value the problems check finds out of the files,
//! and changes nothing else in them.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::plain_text_tests::{
    files_with, plain_text_problem, project_for, read_back, register, save_library, write_old_config, SENTINEL,
};
use super::remove_plain_text_values;
use crate::agent::{self, Agent};
use crate::core::{self, Project, ProjectMode};

fn key(project: &Project) -> &str {
    core::project_ident(project)
}

/// An agent other than `agent` whose files are not the ones `agent` uses.
fn another_agent(agent: &dyn Agent, dir: &Path) -> &'static str {
    ["claude", "codex"]
        .into_iter()
        .find(|id| {
            let other = agent::from_id(id).expect("agent");
            other.project_mcp_files(dir).iter().all(|file| !agent.project_mcp_files(dir).contains(file))
        })
        .expect("an agent with other files")
}

/// Runs `check` for each agent whose project file can hold a value, with a
/// folder that holds what an older version wrote.
fn for_each_old_file(check: impl Fn(&'static dyn Agent, &Path, PathBuf)) {
    let mut checked = 0;
    for agent in agent::all() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_old_config(agent, dir.path());
        if path.is_empty() || files_with(dir.path(), None, SENTINEL).is_empty() {
            continue;
        }
        check(agent, dir.path(), PathBuf::from(path));
        checked += 1;
    }
    assert!(checked > 10, "only {checked} agents");
}

#[test]
fn the_files_of_an_agent_the_project_does_not_use_are_cleaned() {
    let _home = core::temp_test_home();
    save_library();
    for_each_old_file(|agent, dir, file| {
        let id = agent.id();
        let project = register(&project_for(another_agent(agent, dir), dir, &format!("rm-unused-{id}")));
        let open_before = agent.project_mcp_servers_on_disk(dir).get("pt-open").cloned();

        let removal = remove_plain_text_values(key(&project)).expect("removal");

        assert!(removal.failed.is_empty() && removal.problems.is_empty(), "{id}: {removal:?}");
        assert_eq!(removal.cleaned.len(), 1, "{id}: {removal:?}");
        assert!(removal.to_commit.is_empty(), "{id}: {removal:?}");
        assert_eq!(files_with(dir, None, SENTINEL), Vec::<PathBuf>::new(), "{id}");
        assert!(file.is_file(), "{id}: the file was deleted");
        let left = agent.project_mcp_servers_on_disk(dir);
        assert!(open_before.is_some() && left.get("pt-open") == open_before.as_ref(), "{id}: {left:?}");
        assert!(!left.contains_key("pt-local"), "{id}: {left:?}");
        assert!(plain_text_problem(&read_back(key(&project))).is_none(), "{id}");

        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(remove_plain_text_values(key(&project)), Ok(Default::default()), "{id}");
        assert_eq!(fs::read_to_string(&file).unwrap(), text, "{id}: the second run changed the file");
    });
}

#[test]
fn the_files_of_an_agent_the_project_uses_are_synced() {
    let _home = core::temp_test_home();
    save_library();
    for_each_old_file(|agent, dir, file| {
        let id = agent.id();
        let project = register(&project_for(id, dir, &format!("rm-used-{id}")));

        let removal = remove_plain_text_values(key(&project)).expect("removal");

        assert!(removal.failed.is_empty() && removal.problems.is_empty(), "{id}: {removal:?}");
        assert_eq!(removal.cleaned.len(), 1, "{id}: {removal:?}");
        assert_eq!(files_with(dir, None, SENTINEL), Vec::<PathBuf>::new(), "{id}");
        assert!(fs::read_to_string(&file).unwrap().contains("mcp-run"), "{id}: no launcher entry");
    });
}

/// A sync that fails leaves the old files, and each value still becomes the
/// entry the sync would have written.
#[cfg(unix)]
#[test]
fn an_entry_a_failed_sync_leaves_gets_the_entry_a_sync_writes() {
    let _home = core::temp_test_home();
    save_library();
    for_each_old_file(|agent, dir, file| {
        let id = agent.id();
        let synced = tempfile::tempdir().unwrap();
        write_old_config(agent, synced.path());
        super::sync_project(&register(&project_for(id, synced.path(), &format!("rm-model-{id}")))).expect("sync");
        let model = synced.path().join(file.strip_prefix(dir).unwrap());

        let project = register(&project_for(id, dir, &format!("rm-stub-{id}")));
        let outside = tempfile::tempdir().unwrap();
        let instructions = dir.join(agent.project_file_name());
        fs::create_dir_all(instructions.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(outside.path().join("gone"), instructions).unwrap();

        let removal = remove_plain_text_values(key(&project)).expect("removal");

        assert_eq!(removal.problems.len(), 1, "{id}: {removal:?}");
        assert!(removal.failed.is_empty(), "{id}: {removal:?}");
        assert_eq!(files_with(dir, None, SENTINEL), Vec::<PathBuf>::new(), "{id}");
        for (name, verb) in [("pt-local", "mcp-run"), ("pt-remote", "mcp-proxy")] {
            let found = entry_text(&file, name);
            // The start folder is the project's own, so it is made the same.
            let expected = entry_text(&model, name).replace(synced.path().to_str().unwrap(), dir.to_str().unwrap());
            assert_eq!(found, expected, "{id}: {name}");
            assert!(found.contains(verb), "{id}: {found}");
        }
    });
}

fn entry_text(file: &Path, name: &str) -> String {
    let text = fs::read_to_string(file).expect("read");
    let syntax = super::mcp_entry_edit::Syntax::of(file);
    match super::mcp_entry_edit::rendered_entry(&text, syntax, name).unwrap_or_else(|| panic!("{name} in {text}")) {
        super::mcp_entry_edit::Entry::Json(value) => value.to_string(),
        super::mcp_entry_edit::Entry::Toml(text) => text.trim_end().to_string(),
    }
}

#[test]
fn both_opencode_files_are_cleaned_and_their_other_settings_stay() {
    let _home = core::temp_test_home();
    save_library();
    let dir = tempfile::tempdir().unwrap();
    let project = register(&project_for("claude", dir.path(), "rm-opencode"));
    for name in ["opencode.json", ".opencode.json"] {
        let text = "{\n  \"theme\": \"x\",\n  \"mcp\": {\n    \"mine\": {\"type\": \"local\", \"environment\": {\"K\": \"my-own\"}},\n    \"pt-local\": {\"type\": \"local\", \"command\": [\"npx\", \"-y\", \"db-mcp\"], \"environment\": {\"DB_KEY\": \"SENTINEL\"}}\n  },\n  \"agent\": {}\n}\n";
        fs::write(dir.path().join(name), text).unwrap();
    }

    let removal = remove_plain_text_values(key(&project)).expect("removal");

    assert_eq!(removal.cleaned, [".opencode.json", "opencode.json"], "{removal:?}");
    for name in ["opencode.json", ".opencode.json"] {
        assert_eq!(
            fs::read_to_string(dir.path().join(name)).unwrap(),
            "{\n  \"theme\": \"x\",\n  \"mcp\": {\n    \"mine\": {\"type\": \"local\", \"environment\": {\"K\": \"my-own\"}}\n  },\n  \"agent\": {}\n}\n"
        );
    }
}

#[test]
fn root_files_of_a_silent_project_lose_the_entries() {
    let _home = core::temp_test_home();
    save_library();
    let dir = tempfile::tempdir().unwrap();
    let claude = agent::from_id("claude").unwrap();
    write_old_config(claude, dir.path());
    let project = register(&Project { mode: ProjectMode::Silent, ..project_for("claude", dir.path(), "rm-silent") });

    let removal = remove_plain_text_values(key(&project)).expect("removal");

    assert_eq!(removal.cleaned, [".mcp.json"], "{removal:?}");
    let left = fs::read_to_string(dir.path().join(".mcp.json")).unwrap();
    assert!(left.contains("pt-open") && !left.contains("pt-local"), "{left}");
}

#[test]
fn a_read_only_or_archived_project_is_refused_and_told_what_to_do_first() {
    let _home = core::temp_test_home();
    save_library();
    for (name, first_step) in [("rm-read-only", "Allow writes"), ("rm-archived", "Unarchive it")] {
        let dir = tempfile::tempdir().unwrap();
        let project = register(&project_for("claude", dir.path(), name));
        let file = write_old_config(agent::from_id("claude").unwrap(), dir.path());
        let before = fs::read_to_string(&file).unwrap();
        if name == "rm-archived" {
            core::set_project_archived(key(&project), true).expect("archive");
        } else {
            core::set_project_read_only(key(&project), true).expect("read-only");
        }

        assert!(remove_plain_text_values(key(&project)).is_err(), "{name}");

        assert_eq!(fs::read_to_string(&file).unwrap(), before, "{name}");
        let problem = plain_text_problem(&read_back(key(&project))).expect("still a problem");
        assert!(problem.solution[0].contains(first_step), "{name}: {problem:?}");
    }
}

#[test]
fn a_server_that_is_not_in_the_library_stays_and_is_reported() {
    let _home = core::temp_test_home();
    let dir = tempfile::tempdir().unwrap();
    let mut project = project_for("claude", dir.path(), "rm-only-copy");
    project.mcp_servers = vec!["only-here".into()];
    let project = register(&project);
    let text = r#"{"mcp":{"only-here":{"type":"local","environment":{"K":"SENTINEL"}}}}"#;
    fs::write(dir.path().join("opencode.json"), text).unwrap();

    let removal = remove_plain_text_values(key(&project)).expect("removal");

    assert!(removal.cleaned.is_empty(), "{removal:?}");
    assert_eq!(removal.failed.len(), 1, "{removal:?}");
    assert!(removal.failed[0].reason.contains("not in your library"), "{removal:?}");
    assert!(!format!("{removal:?}").contains(SENTINEL));
    assert_eq!(fs::read_to_string(dir.path().join("opencode.json")).unwrap(), text);
}

#[cfg(unix)]
#[test]
fn permissions_stay_and_a_link_out_of_the_project_is_never_followed() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let _home = core::temp_test_home();
    save_library();
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let project = register(&project_for("claude", dir.path(), "rm-links"));
    let text = r#"{"mcp":{"pt-local":{"type":"local","command":["npx","-y","db-mcp"],"environment":{"DB_KEY":"SENTINEL"}}}}"#;
    let file = dir.path().join("opencode.json");
    fs::write(&file, text).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let target = outside.path().join("mcp.json");
    let linked = r#"{"mcpServers":{"pt-local":{"command":"npx","args":["-y","db-mcp"],"env":{"DB_KEY":"SENTINEL"}}}}"#;
    fs::write(&target, linked).unwrap();
    fs::create_dir(dir.path().join(".cursor")).unwrap();
    symlink(&target, dir.path().join(".cursor/mcp.json")).unwrap();

    let removal = remove_plain_text_values(key(&project)).expect("removal");

    assert_eq!(removal.cleaned, ["opencode.json"], "{removal:?}");
    assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(fs::read_to_string(&target).unwrap(), linked);
}

#[test]
fn a_tracked_file_is_left_uncommitted_even_with_auto_commit_on() {
    let _home = core::temp_test_home();
    save_library();
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git").arg("-C").arg(dir.path()).args(args).output().expect("git");
        assert!(output.status.success(), "{args:?}: {}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap()
    };
    git(&["init", "-q"]);
    git(&["config", "user.email", "t@example.com"]);
    git(&["config", "user.name", "T"]);
    git(&["config", "commit.gpgsign", "false"]);
    let opencode = agent::from_id("opencode").unwrap();
    write_old_config(opencode, dir.path());
    write_old_config(agent::from_id("claude").unwrap(), dir.path());
    git(&["add", "-f", "opencode.json", ".mcp.json"]);
    git(&["commit", "-q", "-m", "old"]);
    let project = register(&project_for("claude", dir.path(), "rm-tracked"));
    core::set_project_auto_commit(key(&project), Some(true)).expect("auto-commit");

    let removal = remove_plain_text_values(key(&project)).expect("removal");

    assert_eq!(removal.cleaned, [".mcp.json", "opencode.json"], "{removal:?}");
    assert_eq!(removal.to_commit, ["opencode.json"], "{removal:?}");
    assert!(git(&["show", "HEAD:opencode.json"]).contains(SENTINEL), "the edit was committed");
    assert!(!git(&["show", "HEAD:.mcp.json"]).contains(SENTINEL), "auto-commit was not on");
}

/// `.mcp.json` text with `pt-local` as an older version wrote it, and `more`.
fn old_claude_file(more: &str) -> String {
    format!(
        r#"{{"mcpServers":{{"pt-local":{{"command":"npx","args":["-y","db-mcp"],"env":{{"DB_KEY":"SENTINEL"}}}},{more}}}}}"#
    )
}

#[test]
fn a_server_the_user_added_to_a_used_agents_file_survives() {
    let _home = core::temp_test_home();
    save_library();
    let dir = tempfile::tempdir().unwrap();
    let mut project = project_for("claude", dir.path(), "rm-hand-added");
    project.mcp_servers.push("only-here".into());
    let project = register(&project);
    let mine = r#""mine":{"command":"mine","env":{"K":"my-own"}}"#;
    let only_here = r#""only-here":{"command":"x","env":{"K":"SENTINEL-only"}}"#;
    let file = dir.path().join(".mcp.json");
    fs::write(&file, old_claude_file(&format!("{mine},{only_here}"))).unwrap();

    let removal = remove_plain_text_values(key(&project)).expect("removal");

    let left = fs::read_to_string(&file).unwrap();
    assert!(left.contains(mine) && left.contains(only_here), "{left}");
    assert!(left.contains("mcp-run") && !left.contains("db-mcp"), "{left}");
    assert!(removal.cleaned.is_empty(), "{removal:?}");
    assert_eq!(removal.failed.len(), 1, "{removal:?}");
    assert!(removal.failed[0].reason.contains("`only-here`"), "{removal:?}");
    assert!(!format!("{removal:?}").contains(SENTINEL));
}

#[test]
fn a_server_the_user_added_to_a_jsonc_file_survives() {
    let _home = core::temp_test_home();
    save_library();
    let dir = tempfile::tempdir().unwrap();
    let project = register(&project_for("kilo", dir.path(), "rm-jsonc"));
    let mine = r#""mine":{"type":"local","command":["mine"]}"#;
    let old = r#""pt-local":{"type":"local","command":["npx","-y","db-mcp"],"environment":{"DB_KEY":"SENTINEL"}}"#;
    let file = dir.path().join("kilo.jsonc");
    fs::write(&file, format!(r#"{{"mcp":{{{old},{mine}}}}}"#)).unwrap();

    let removal = remove_plain_text_values(key(&project)).expect("removal");

    let left = fs::read_to_string(&file).unwrap();
    assert!(left.contains(mine) && left.contains("mcp-run") && !left.contains(SENTINEL), "{left}");
    assert_eq!(removal.cleaned, ["kilo.jsonc"], "{removal:?}");
}

#[test]
fn another_server_under_a_library_name_stays_and_is_reported() {
    let _home = core::temp_test_home();
    save_library();
    for used in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let agent = if used { "claude" } else { "codex" };
        let project = register(&project_for(agent, dir.path(), &format!("rm-differs-{used}")));
        let text = r#"{"mcpServers":{"pt-local":{"command":"mine","env":{"DB_KEY":"SENTINEL"}}}}"#;
        fs::write(dir.path().join(".mcp.json"), text).unwrap();

        let removal = remove_plain_text_values(key(&project)).expect("removal");

        assert_eq!(fs::read_to_string(dir.path().join(".mcp.json")).unwrap(), text, "{used}");
        assert_eq!(removal.failed.len(), 1, "{removal:?}");
        assert!(removal.failed[0].reason.contains("command or arguments"), "{removal:?}");
        assert!(!format!("{removal:?}").contains(SENTINEL));
    }
}

#[test]
fn a_file_with_comments_is_listed_and_its_reason_is_reported() {
    let _home = core::temp_test_home();
    save_library();
    let dir = tempfile::tempdir().unwrap();
    let project = register(&project_for("claude", dir.path(), "rm-comments"));
    let file = dir.path().join(".zed/settings.json");
    fs::create_dir(file.parent().unwrap()).unwrap();
    let text = "{\n  // Mine\n  \"context_servers\": {\"pt-local\": {\"command\": \"npx\", \"args\": [\"-y\", \"db-mcp\"], \"env\": {\"DB_KEY\": \"SENTINEL\"}},},\n}\n";
    fs::write(&file, text).unwrap();

    let problem = plain_text_problem(&project).expect("listed");
    assert_eq!(problem.files[0].path, ".zed/settings.json");
    let removal = remove_plain_text_values(key(&project)).expect("removal");

    assert_eq!(removal.failed.len(), 1, "{removal:?}");
    assert!(removal.failed[0].reason.contains("comments"), "{removal:?}");
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    fs::write(&file, "{ broken").unwrap();
    assert!(plain_text_problem(&project).is_none(), "a file nobody can read is not listed");
}

#[cfg(unix)]
#[test]
fn a_linked_opencode_file_outside_the_project_is_not_read() {
    let _home = core::temp_test_home();
    save_library();
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let project = register(&project_for("claude", dir.path(), "rm-outside"));
    let text = r#"{"mcp":{"pt-local":{"type":"local","command":["npx","-y","db-mcp"],"environment":{"DB_KEY":"SENTINEL"}}}}"#;
    fs::write(dir.path().join("opencode.json"), text).unwrap();
    fs::write(outside.path().join("other.json"), text).unwrap();
    std::os::unix::fs::symlink(outside.path().join("other.json"), dir.path().join(".opencode.json")).unwrap();

    let files = plain_text_problem(&project).expect("listed").files;
    assert_eq!(files.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(), ["opencode.json"]);
}

#[cfg(unix)]
#[test]
fn a_link_in_the_project_stays_and_its_tracked_target_needs_the_commit() {
    let _home = core::temp_test_home();
    save_library();
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let done = Command::new("git").arg("-C").arg(dir.path()).args(args).status().expect("git");
        assert!(done.success(), "{args:?}");
    };
    git(&["init", "-q"]);
    let target = dir.path().join("cfg/m.json");
    fs::create_dir(dir.path().join("cfg")).unwrap();
    fs::create_dir(dir.path().join(".cursor")).unwrap();
    fs::write(&target, old_claude_file(r#""mine":{"command":"mine"}"#)).unwrap();
    let link = dir.path().join(".cursor/mcp.json");
    std::os::unix::fs::symlink("../cfg/m.json", &link).unwrap();
    git(&["add", "-f", "."]);
    git(&["-c", "user.name=T", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "old"]);
    let project = register(&project_for("claude", dir.path(), "rm-inner-link"));

    let removal = remove_plain_text_values(key(&project)).expect("removal");

    assert_eq!(removal.cleaned, [".cursor/mcp.json"], "{removal:?}");
    assert_eq!(removal.to_commit, ["cfg/m.json"], "{removal:?}");
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_eq!(fs::read_to_string(&target).unwrap(), r#"{"mcpServers":{"mine":{"command":"mine"}}}"#);
}

#[cfg(unix)]
#[test]
fn a_write_that_fails_leaves_the_file_whole_and_is_reported() {
    use std::os::unix::fs::PermissionsExt;
    let _home = core::temp_test_home();
    save_library();
    let dir = tempfile::tempdir().unwrap();
    let project = register(&project_for("claude", dir.path(), "rm-write-fails"));
    let folder = dir.path().join(".cursor");
    fs::create_dir(&folder).unwrap();
    let text = old_claude_file(r#""mine":{"command":"mine"}"#);
    fs::write(folder.join("mcp.json"), &text).unwrap();
    // No temporary file can be made in the folder.
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o500)).unwrap();

    let removal = remove_plain_text_values(key(&project)).expect("removal");

    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(removal.cleaned.is_empty(), "{removal:?}");
    assert_eq!(removal.failed.len(), 1, "{removal:?}");
    assert_eq!(fs::read_to_string(folder.join("mcp.json")).unwrap(), text);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "a temporary file was left");
}

/// Two agents' files can be one file. The first edit cleans both.
#[cfg(unix)]
#[test]
fn a_file_that_is_a_link_to_a_cleaned_file_is_clean_too() {
    let _home = core::temp_test_home();
    save_library();
    let dir = tempfile::tempdir().unwrap();
    // The hand-added server keeps the sync from running first.
    fs::write(dir.path().join(".mcp.json"), old_claude_file(r#""mine":{"command":"mine"}"#)).unwrap();
    fs::create_dir(dir.path().join(".cursor")).unwrap();
    std::os::unix::fs::symlink("../.mcp.json", dir.path().join(".cursor/mcp.json")).unwrap();
    let project = register(&project_for("claude", dir.path(), "rm-same-file"));

    let removal = remove_plain_text_values(key(&project)).expect("removal");

    assert!(removal.failed.is_empty(), "{removal:?}");
    assert_eq!(removal.cleaned, [".cursor/mcp.json", ".mcp.json"], "{removal:?}");
}

#[test]
fn a_tracked_file_that_is_only_partly_cleaned_needs_a_commit() {
    let _home = core::temp_test_home();
    save_library();
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let done = Command::new("git").arg("-C").arg(dir.path()).args(args).status().expect("git");
        assert!(done.success(), "{args:?}");
    };
    git(&["init", "-q"]);
    let differs = r#""pt-mixed":{"command":"other","env":{"DATABASE_URL":"SENTINEL"}}"#;
    fs::write(dir.path().join(".mcp.json"), old_claude_file(differs)).unwrap();
    git(&["add", "-f", "."]);
    git(&["-c", "user.name=T", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "old"]);
    let project = register(&project_for("codex", dir.path(), "rm-partly"));

    let removal = remove_plain_text_values(key(&project)).expect("removal");

    assert!(removal.cleaned.is_empty() && removal.failed.len() == 1, "{removal:?}");
    assert_eq!(removal.to_commit, [".mcp.json"], "{removal:?}");
}

#[test]
fn a_value_in_a_launcher_entry_of_a_user_level_file_counts() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("mcp.json");
    let text = r#"{"mcpServers":{"db":{"command":"automatic","args":["mcp-run","db"],"env":{"K":"SENTINEL"}}}}"#;
    fs::write(&file, text).unwrap();
    let entry = &serde_json::from_str::<serde_json::Value>(text).unwrap()["mcpServers"]["db"];
    assert!(agent::is_automatic_stub("db", entry), "the test entry is not a launcher entry");

    assert_eq!(super::plain_text_values::values_in_global_file(&file, &["db".to_string()]), ["db"]);
}

/// Codex needs quotes around such a name in a table header.
#[test]
fn a_used_codex_server_with_a_dot_or_space_in_its_name_keeps_its_entry() {
    let _home = core::temp_test_home();
    for (name, more) in [("my.db", ""), ("my db", ""), ("my.db", "\n[mcp_servers.mine]\ncommand = \"mine\"\n")] {
        core::save_mcp_server_config(name, r#"{"command":"npx","env":{"K":"SENTINEL"}}"#).expect("save");
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".codex")).unwrap();
        let file = dir.path().join(".codex/config.toml");
        let old = format!("[mcp_servers.\"{name}\"]\ncommand = \"npx\"\n\n[mcp_servers.\"{name}\".env]\nK = \"SENTINEL\"\n{more}");
        fs::write(&file, old).unwrap();
        let mut project = project_for("codex", dir.path(), "rm-quoted");
        project.mcp_servers = vec![name.into()];
        let project = register(&project);

        let removal = remove_plain_text_values(key(&project)).expect("removal");

        let left = fs::read_to_string(&file).unwrap();
        assert_eq!(removal.cleaned, [".codex/config.toml"], "{removal:?}");
        let servers: toml::Table = toml::from_str(&left).expect("valid TOML");
        assert_eq!(servers["mcp_servers"][name]["args"][0].as_str(), Some("mcp-run"), "{left}");
        assert!(!left.contains(SENTINEL), "{left}");
        core::delete_project(key(&project)).expect("unregister");
    }
}
