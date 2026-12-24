//! No agent config file Automatic writes holds an MCP server's `env` or
//! header value.
//!
//! The tests run the real sync and the real global apply for every agent,
//! and then search every file they wrote for a marker value.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;

use super::plain_text_values::plain_text_values;
use super::{check_project_drift, check_project_problems, global_mcp, replace_plain_text_values, sync_project};
use super::{ProjectProblem, ProjectProblemKind};
use crate::agent::{self, Agent};
use crate::core::{self, Project};

const ENV_VALUE: &str = "SENTINEL-env-value";
const HEADER_VALUE: &str = "SENTINEL-header-value";
const SENTINEL: &str = "SENTINEL";

/// Servers that must become stubs, and the verb of each stub.
const STUBS: [(&str, &str); 5] = [
    ("pt-local", "mcp-run"),
    ("pt-mixed", "mcp-run"),
    ("pt-remote", "mcp-proxy"),
    ("pt-bearer", "mcp-proxy"),
    ("pt-sse", "mcp-proxy"),
];
/// Servers with nothing to hide, which are written as they are.
const OPEN: [&str; 2] = ["pt-open", "pt-reference"];

fn save_library() {
    for (name, config) in [
        ("pt-local", json!({"type": "stdio", "command": "npx", "args": ["-y", "db-mcp"], "cwd": "/srv/db", "timeout": 90, "env": {"DB_KEY": ENV_VALUE, "REGION": ""}})),
        ("pt-mixed", json!({"command": "npx", "args": ["pg-mcp"], "env": {"DATABASE_URL": format!("postgres://u:{ENV_VALUE}@${{PG_HOST}}/db")}})),
        ("pt-remote", json!({"type": "http", "url": "https://remote.example/mcp", "headers": {"X-Api-Key": HEADER_VALUE, "X-Team": "${TEAM_ID}"}})),
        ("pt-bearer", json!({"type": "http", "url": "https://bearer.example/mcp", "headers": {"Authorization": format!("Bearer {HEADER_VALUE}")}})),
        ("pt-sse", json!({"type": "sse", "url": "https://sse.example/sse", "headers": {"X-Api-Key": HEADER_VALUE}})),
        ("pt-open", json!({"command": "npx", "args": ["open-mcp"], "env": {"OPEN_TOKEN": ""}})),
        ("pt-reference", json!({"type": "http", "url": "https://reference.example/mcp", "headers": {"Authorization": "Bearer ${REF_TOKEN}"}})),
    ] {
        core::save_mcp_server_config(name, &config.to_string()).expect("save");
    }
}

fn all_names() -> Vec<String> {
    STUBS.iter().map(|(name, _)| *name).chain(OPEN).map(str::to_string).collect()
}

fn project_for(agent: &str, dir: &Path, name: &str) -> Project {
    Project {
        name: name.into(),
        directory: dir.display().to_string(),
        agents: vec![agent.into()],
        mcp_servers: all_names(),
        ..Default::default()
    }
}

/// Register `project` and read it back with its `local_key`.
fn register(project: &Project) -> Project {
    let mut project = project.clone();
    core::prepare_new_project_keys(&mut project).expect("keys");
    core::save_project(&project.name, &serde_json::to_string(&project).unwrap()).expect("register");
    read_back(&project.name)
}

fn read_back(ident: &str) -> Project {
    serde_json::from_str(&core::read_project(ident).expect("read project")).expect("parse project")
}

/// Every regular file below `dir`, without following links and without the
/// folder `skip`.
fn files_below(dir: &Path, skip: Option<&Path>) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).expect("read_dir").filter_map(Result::ok) {
        let path = entry.path();
        if skip == Some(path.as_path()) {
            continue;
        }
        let kind = entry.file_type().expect("file type");
        if kind.is_dir() {
            files.extend(files_below(&path, skip));
        } else if kind.is_file() {
            files.push(path);
        }
    }
    files
}

fn files_with(dir: &Path, skip: Option<&Path>, text: &str) -> Vec<PathBuf> {
    files_below(dir, skip)
        .into_iter()
        .filter(|path| String::from_utf8_lossy(&fs::read(path).expect("read")).contains(text))
        .collect()
}

/// What an older version wrote for `agent`: the library values as they are.
fn write_old_config(agent: &dyn Agent, dir: &Path) -> String {
    let servers = super::helpers::load_mcp_server_configs(&all_names()).expect("load");
    agent.write_mcp_config(dir, &agent::prepare_mcp_servers(agent, &servers, dir)).expect("old config")
}

fn plain_text_problem(project: &Project) -> Option<ProjectProblem> {
    check_project_problems(project)
        .expect("problems")
        .problems
        .into_iter()
        .find(|problem| problem.kind == ProjectProblemKind::McpValuesInPlainText)
}

// ── What is written ──────────────────────────────────────────────────────────

#[test]
fn no_project_file_of_any_agent_holds_a_value() {
    let _home = core::temp_test_home();
    save_library();
    let library: Vec<String> = all_names().iter().map(|name| core::read_mcp_server_config(name).unwrap()).collect();
    let mut wrote = 0;
    for agent in agent::all() {
        let dir = tempfile::tempdir().unwrap();
        let project = project_for(agent.id(), dir.path(), &format!("pt-{}", agent.id()));
        // Twice: the second sync reads back what the first one wrote.
        for _ in 0..2 {
            sync_project(&project).unwrap_or_else(|e| panic!("{}: {e}", agent.id()));
        }
        assert_eq!(files_with(dir.path(), None, SENTINEL), Vec::<PathBuf>::new(), "{}", agent.id());

        let on_disk = agent.project_mcp_servers_on_disk(dir.path());
        assert_eq!(plain_text_values(&project), vec![], "{}", agent.id());
        for (name, entry) in &on_disk {
            assert!(!core::mcp_literals::holds_value_in_agent_file(entry), "{}: {name}: {entry}", agent.id());
        }
        let imported = agent.discover_mcp_servers(dir.path());
        for (name, verb) in STUBS {
            assert!(!imported.contains_key(name), "{}: the stub of {name} was discovered", agent.id());
            // The entry was not dropped either: it is there as a stub.
            let written = files_with(dir.path(), None, name);
            if agent.capabilities().mcp_servers && !files_with(dir.path(), None, "mcp-serve").is_empty() {
                assert!(!written.is_empty(), "{}: {name} is missing", agent.id());
                assert!(!files_with(dir.path(), None, verb).is_empty(), "{}: no {verb}", agent.id());
                wrote += 1;
            }
        }

        let drift = check_project_drift(&project).expect("drift");
        let mcp: Vec<_> = drift.agents.iter().flat_map(|a| &a.files).collect();
        assert!(mcp.is_empty(), "{}: {mcp:?}", agent.id());
    }
    assert!(wrote >= 5 * STUBS.len(), "the loop found too few agents that write a config: {wrote}");
    let after: Vec<String> = all_names().iter().map(|name| core::read_mcp_server_config(name).unwrap()).collect();
    assert_eq!(after, library, "a sync changed the library");
}

#[test]
fn no_global_config_of_any_agent_holds_a_value() {
    let home = core::temp_test_home();
    save_library();
    let root = core::home_dir().unwrap();
    let own = core::get_automatic_dir().unwrap();
    for agent in agent::all().iter().filter(|agent| agent.capabilities().global_mcp_servers) {
        global_mcp::apply_global_mcp(agent.id(), all_names()).unwrap_or_else(|e| panic!("{}: {e}", agent.id()));
        assert_eq!(files_with(&root, Some(&own), SENTINEL), Vec::<PathBuf>::new(), "{}", agent.id());

        let names = agent.discover_global_mcp_entry_names();
        let imported = agent.discover_global_mcp_servers();
        for (name, _) in STUBS {
            assert!(names.contains(name), "{}: {name} does not count as present: {names:?}", agent.id());
            assert!(!imported.contains_key(name), "{}: the stub of {name} was discovered", agent.id());
        }
        assert!(global_mcp::global_mcp_status(agent.id()).expect("status").in_sync, "{}", agent.id());
    }
    drop(home);
}

#[test]
fn a_stub_keeps_the_settings_that_are_not_secret_and_forwards_names_only() {
    let _home = core::temp_test_home();
    save_library();
    let configs = super::helpers::load_mcp_server_configs(&all_names()).unwrap();
    let built = super::helpers::build_global_selected_servers(&all_names(), &configs).unwrap();
    let binary = built["pt-local"]["command"].clone();
    assert_eq!(
        built["pt-local"],
        json!({"command": binary, "args": ["mcp-run", "pt-local"], "timeout": 90, "env": {"REGION": ""}})
    );
    assert_eq!(built["pt-mixed"], json!({"command": binary, "args": ["mcp-run", "pt-mixed"], "env": {"PG_HOST": ""}}));
    assert_eq!(built["pt-remote"], json!({"command": binary, "args": ["mcp-proxy", "pt-remote"], "env": {"TEAM_ID": ""}}));
    assert_eq!(built["pt-bearer"], json!({"command": binary, "args": ["mcp-proxy", "pt-bearer"]}));
    for name in OPEN {
        assert_eq!(built[name], configs[name], "{name} is written as it is");
    }
}

#[test]
fn a_caller_that_passes_values_safely_gets_the_real_ones() {
    let _home = core::temp_test_home();
    save_library();
    let configs = super::helpers::load_mcp_server_configs(&all_names()).unwrap();
    let built = super::helpers::build_servers_with_values(&all_names(), &configs).unwrap();
    assert_eq!(built, configs);
}

// ── Files an older version wrote ─────────────────────────────────────────────

#[test]
fn an_old_file_drifts_and_is_a_problem_until_it_is_synced() {
    let _home = core::temp_test_home();
    save_library();
    for agent in agent::all() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_old_config(agent, dir.path());
        if path.is_empty() || files_with(dir.path(), None, SENTINEL).is_empty() {
            continue;
        }
        let project = project_for(agent.id(), dir.path(), &format!("pt-old-{}", agent.id()));

        let problem = plain_text_problem(&project).unwrap_or_else(|| panic!("{}: no problem reported", agent.id()));
        let text = serde_json::to_string(&problem).unwrap();
        assert!(!text.contains(SENTINEL), "{}: {text}", agent.id());
        assert!(problem.resources.contains(&"pt-local".to_string()), "{}: {text}", agent.id());
        assert!(!problem.resources.contains(&"pt-open".to_string()), "{}: {text}", agent.id());
        let file = Path::new(&path).strip_prefix(dir.path()).unwrap().display().to_string();
        assert!(problem.solution[0].contains(&file), "{}: {file} not in {text}", agent.id());

        // Drift compares the files at the project root only.
        if Path::new(&file).components().count() == 1 {
            assert!(check_project_drift(&project).expect("drift").drifted, "{}", agent.id());
        }

        sync_project(&project).expect("sync");
        assert_eq!(files_with(dir.path(), None, SENTINEL), Vec::<PathBuf>::new(), "{}", agent.id());
        assert!(plain_text_problem(&project).is_none(), "{}", agent.id());
    }
}

/// Save header values the way older versions stored them: readable.
fn store_plain_header(name: &str) {
    let config = json!({"type": "http", "url": "https://old.example/mcp", "headers": {"X-Api-Key": HEADER_VALUE, "X-Ref": "${REF}"}});
    let dir = core::get_mcp_servers_dir().unwrap();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(format!("{name}.json")), config.to_string()).unwrap();
}

fn stored_text(name: &str) -> String {
    fs::read_to_string(core::get_mcp_servers_dir().unwrap().join(format!("{name}.json"))).unwrap()
}

#[test]
fn the_cleanup_replaces_old_values_once_and_leaves_read_only_and_archived_projects() {
    let _home = core::temp_test_home();
    save_library();
    store_plain_header("pt-old-header");
    let folders: Vec<_> = (0..4).map(|_| tempfile::tempdir().unwrap()).collect();
    let claude = agent::from_id("claude").unwrap();
    let mut projects = Vec::new();
    for (folder, name) in folders.iter().zip(["pt-normal", "pt-read-only", "pt-archived", "pt-unrelated"]) {
        write_old_config(claude, folder.path());
        projects.push(register(&project_for("claude", folder.path(), name)));
    }
    let mut unrelated = projects[3].clone();
    unrelated.mcp_servers = vec!["pt-open".into()];
    core::save_project(&unrelated.local_key, &serde_json::to_string(&unrelated).unwrap()).unwrap();
    core::set_project_read_only(&projects[1].local_key, true).expect("read-only");
    core::set_project_archived(&projects[2].local_key, true).expect("archive");
    let mcp_json = |index: usize| folders[index].path().join(".mcp.json");
    let untouched: Vec<String> = (1..4).map(|i| fs::read_to_string(mcp_json(i)).unwrap()).collect();

    // The global config of an agent, with the old text put back.
    global_mcp::apply_global_mcp("cursor", vec!["pt-remote".into()]).expect("apply");
    let target = agent::from_id("cursor").unwrap().global_mcp_target().unwrap().path;
    let old_global = json!({"mcpServers": {"pt-remote": {"url": "https://remote.example/mcp", "headers": {"X-Api-Key": HEADER_VALUE}}}});
    fs::write(&target, old_global.to_string()).unwrap();

    assert_eq!(replace_plain_text_values(), Ok(vec![]));

    assert!(!stored_text("pt-old-header").contains(HEADER_VALUE));
    assert!(stored_text("pt-old-header").contains("${REF}"), "a reference stays readable");
    assert!(core::read_mcp_server_config("pt-old-header").unwrap().contains(HEADER_VALUE));
    assert!(!fs::read_to_string(mcp_json(0)).unwrap().contains(SENTINEL));
    assert!(!fs::read_to_string(&target).unwrap().contains(SENTINEL));
    for (index, before) in (1..4).zip(&untouched) {
        assert_eq!(&fs::read_to_string(mcp_json(index)).unwrap(), before, "project {index} was written");
    }
    for (index, word) in [(1, "read-only"), (2, "archived")] {
        let problem = plain_text_problem(&read_back(&projects[index].local_key)).expect("reported");
        assert!(problem.solution.iter().any(|step| step.contains(word)), "{problem:?}");
    }

    // A second run changes nothing, not even a file that has old text again.
    let stored = stored_text("pt-old-header");
    write_old_config(claude, folders[0].path());
    let again = fs::read_to_string(mcp_json(0)).unwrap();
    assert_eq!(replace_plain_text_values(), Ok(vec![]));
    assert_eq!(fs::read_to_string(mcp_json(0)).unwrap(), again);
    assert_eq!(stored_text("pt-old-header"), stored);

    // The project gets its turn once writes are allowed again.
    core::set_project_archived(&projects[2].local_key, false).expect("unarchive");
    assert_eq!(replace_plain_text_values(), Ok(vec![]));
    assert!(!fs::read_to_string(mcp_json(2)).unwrap().contains(SENTINEL));
    assert_eq!(fs::read_to_string(mcp_json(1)).unwrap(), untouched[0]);
}

#[test]
fn the_cleanup_waits_for_a_project_whose_folder_is_missing() {
    let _home = core::temp_test_home();
    save_library();
    let folder = tempfile::tempdir().unwrap();
    let moved = folder.path().with_extension("moved");
    write_old_config(agent::from_id("claude").unwrap(), folder.path());
    register(&project_for("claude", folder.path(), "pt-moved"));

    fs::rename(folder.path(), &moved).unwrap();
    assert_eq!(replace_plain_text_values(), Ok(vec![]));

    fs::rename(&moved, folder.path()).unwrap();
    assert_eq!(replace_plain_text_values(), Ok(vec![]));
    assert!(!fs::read_to_string(folder.path().join(".mcp.json")).unwrap().contains(SENTINEL));
}

#[test]
fn the_cleanup_tries_a_failed_project_again() {
    let _home = core::temp_test_home();
    save_library();
    let folder = tempfile::tempdir().unwrap();
    write_old_config(agent::from_id("claude").unwrap(), folder.path());
    register(&project_for("claude", folder.path(), "pt-failing"));
    let healthy = stored_text("pt-local");
    core::write_undecryptable_mcp_server_config("pt-local");

    let failures = replace_plain_text_values().expect("runs");
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(failures[0].contains("pt-failing") && !failures[0].contains(SENTINEL), "{failures:?}");

    fs::write(core::get_mcp_servers_dir().unwrap().join("pt-local.json"), healthy).unwrap();
    assert_eq!(replace_plain_text_values(), Ok(vec![]));
    assert!(!fs::read_to_string(folder.path().join(".mcp.json")).unwrap().contains(SENTINEL));
}

#[test]
fn the_cleanup_changes_nothing_while_the_key_cannot_be_read() {
    let _home = core::temp_test_home();
    save_library();
    store_plain_header("pt-old-header");
    let folder = tempfile::tempdir().unwrap();
    write_old_config(agent::from_id("claude").unwrap(), folder.path());
    register(&project_for("claude", folder.path(), "pt-locked"));
    let file = folder.path().join(".mcp.json");
    let (before, stored) = (fs::read_to_string(&file).unwrap(), stored_text("pt-old-header"));

    core::env_crypto::fail_key_reads_in_test(true);
    let result = replace_plain_text_values();
    core::env_crypto::fail_key_reads_in_test(false);

    let error = result.expect_err("the key cannot be read");
    assert!(!error.contains(SENTINEL), "{error}");
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    assert_eq!(stored_text("pt-old-header"), stored);

    assert_eq!(replace_plain_text_values(), Ok(vec![]));
    assert!(!fs::read_to_string(&file).unwrap().contains(SENTINEL));
    assert!(!stored_text("pt-old-header").contains(HEADER_VALUE));
}

// ── Stubs never enter the library ────────────────────────────────────────────

#[test]
fn the_library_refuses_a_stub() {
    let _home = core::temp_test_home();
    for verb in ["mcp-run", "mcp-proxy"] {
        let stub = json!({"command": "/usr/local/bin/automatic", "args": [verb, "pt-stub"]}).to_string();
        let error = core::save_user_mcp_server_config("pt-stub", &stub).expect_err("refused");
        assert!(error.contains("pt-stub"), "{error}");
        assert!(core::create_mcp_server_config("pt-stub", &stub).is_err());
        core::add_discovered_mcp_server_config("pt-stub", &stub).expect("left out");
    }
    assert_eq!(core::list_mcp_server_configs().unwrap(), Vec::<String>::new());
}
