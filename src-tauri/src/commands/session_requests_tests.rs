use super::*;
use crate::agent_sessions::choice::ModelChoice;
use crate::agent_sessions::mode::PermissionMode;

fn record() -> SessionRecord {
    SessionRecord::new("s1", AgentKind::Claude, "shop", "/work/shop", &ModelChoice::default(), PermissionMode::AllowAll, "t0")
}

#[test]
fn only_the_users_own_sessions_may_ask() {
    assert!(may_request_sessions(&record()), "in Allow all too: the card still asks");
    let run = SessionRecord { orchestrator_run: Some("o1".into()), ..record() };
    assert!(!may_request_sessions(&run));
    let worker = SessionRecord { orchestrator_id: Some("o1".into()), ..record() };
    assert!(!may_request_sessions(&worker));
}

#[test]
fn a_turned_off_agent_is_refused() {
    let mut settings = crate::core::Settings::default();
    assert!(check_cli_enabled(&settings, AgentKind::Codex).is_ok());
    settings.agent_clis.codex.enabled = false;
    assert!(check_cli_enabled(&settings, AgentKind::Codex).unwrap_err().contains("Codex"));
    assert!(check_cli_enabled(&settings, AgentKind::Claude).is_ok());
}

#[test]
fn a_brief_counts_as_taken_only_once_the_agent_has_it() {
    assert!(!took_brief(&[SessionEvent::TurnStarted]));
    let brief = SessionEvent::UserPrompt {
        text: "Fix it".into(),
        attachments: vec![],
        origin: Some(PromptOrigin::Session { session_id: "s0".into(), title: None }),
    };
    assert!(took_brief(&[brief]));
}

/// Register project `name`, with a repository of its own in `home`, that
/// joined `groups`. Returns its key and folder.
fn registered(home: &Path, name: &str, groups: &[&str]) -> (String, PathBuf) {
    let folder = home.join("work").join(name);
    std::fs::create_dir_all(&folder).unwrap();
    let init = std::process::Command::new("git").args(["init", "-q"]).current_dir(&folder).status().unwrap();
    assert!(init.success());
    let key = format!("{}-key", name);
    let project = crate::core::Project {
        name: name.into(),
        id: format!("{}-id", name),
        local_key: key.clone(),
        directory: folder.to_string_lossy().into_owned(),
        local_confirmed_groups: groups.iter().map(|g| g.to_string()).collect(),
        ..Default::default()
    };
    crate::core::save_project(name, &serde_json::to_string(&project).unwrap()).unwrap();
    (key, folder)
}

#[test]
fn a_project_in_a_group_the_asker_joined_can_be_named() {
    let home = tempfile::tempdir().unwrap();
    crate::core::with_test_home(home.path().to_path_buf(), || {
        let (own, _) = registered(home.path(), "shop", &["team"]);
        let (peer, _) = registered(home.path(), "site", &["team"]);
        let group = serde_json::json!({ "name": "team", "projects": ["shop-id", "site-id"] });
        crate::core::save_group_reconciling_contexts("team", &group.to_string()).unwrap();
        assert_eq!(requested_place(&own, Some("site")).unwrap().key, peer);
        assert_eq!(requested_place(&own, Some(&peer)).unwrap().name, "site");
    });
}

#[test]
fn a_project_outside_the_askers_groups_is_refused() {
    let home = tempfile::tempdir().unwrap();
    crate::core::with_test_home(home.path().to_path_buf(), || {
        let (own, folder) = registered(home.path(), "shop", &[]);
        registered(home.path(), "secret", &[]);
        let place = requested_place(&own, None).unwrap();
        assert_eq!((place.key.as_str(), Path::new(&place.folder)), (own.as_str(), folder.as_path()));
        assert!(place.is_repository);
        assert_eq!(requested_place(&own, Some("shop")).unwrap(), place);
        let err = requested_place(&own, Some("secret")).unwrap_err();
        assert!(err.contains("only in this project"), "{}", err);
    });
}

fn request(key: &str, folder: &Path) -> SessionRequest {
    let place = Place { key: key.into(), name: "shop".into(), folder: folder.to_string_lossy().into_owned(), is_repository: true, repositories: vec![] };
    let params = StartSessionParams { title: "T".into(), prompt: "P".into(), reason: "R".into(), ..Default::default() };
    settle(&params, AgentKind::Claude, None, &Default::default(), place, uuid::Uuid::new_v4().to_string()).unwrap()
}

#[test]
fn trust_and_the_folder_are_checked_again_at_the_start() {
    let home = tempfile::tempdir().unwrap();
    crate::core::with_test_home(home.path().to_path_buf(), || {
        let (key, folder) = registered(home.path(), "shop", &[]);
        let trust = TrustStore::at(home.path().join("trusted.json"));
        let err = check_startable(&request(&key, &folder), &trust).unwrap_err();
        assert!(err.contains("not trusted"), "{}", err);
        let err = check_startable(&request(&key, Path::new("/elsewhere")), &trust).unwrap_err();
        assert!(err.contains("has moved"), "{}", err);
    });
}
