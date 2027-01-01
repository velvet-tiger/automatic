use super::*;

use crate::agent_sessions::AgentKind;
use crate::core::tasks::{save_task_tracker, LinearProject, TaskStatusKind, TaskTracker};
use crate::core::{set_app_plugin_enabled, temp_test_home, Project, TempTestHome};

const ID: &str = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";

/// The saved session of the project `app`, whose tasks come from `account`.
struct Setup {
    _home: TempTestHome,
    dir: tempfile::TempDir,
    account: String,
    sessions: SessionRegistry,
}

async fn set_up() -> Setup {
    use crate::core::tasks::linear::test_server::{Answer, TestServer};
    let home = temp_test_home();
    let dir = tempfile::tempdir().unwrap();
    let project = Project { name: "app".into(), directory: dir.path().to_string_lossy().into_owned(), ..Default::default() };
    crate::core::save_project("app", &serde_json::to_string(&project).unwrap()).unwrap();
    set_app_plugin_enabled("tasks", true).unwrap();
    let owner = serde_json::json!({ "data": { "viewer": { "id": "sam", "displayName": "Sam", "organization": { "id": "acme", "name": "Acme" } } } });
    let server = TestServer::start(vec![Answer::json(200, owner)]);
    let account = crate::core::tasks::linear::add_api_key(&server.client(), "lin_api_MARKERcommands01", None).await.unwrap().id;
    let source = LinearProject { id: "p1".into(), name: "Storefront".into() };
    save_task_tracker("app", Some(&TaskTracker::Linear { account: account.clone(), project: source })).unwrap();
    let mut record = SessionRecord::new(ID, AgentKind::Claude, "app", &dir.path().to_string_lossy(), &Default::default(), Default::default(), "2026-12-11T00:00:00Z");
    record.external_ref = Some("acme/app#12".into());
    store().save_record(&record).unwrap();
    Setup { _home: home, dir, account, sessions: SessionRegistry::default() }
}

fn store() -> TranscriptStore {
    TranscriptStore::default_location().unwrap()
}

fn saved() -> SessionRecord {
    store().load_record(ID).unwrap()
}

impl Setup {
    fn link(&self, key: &str) -> TaskLink {
        TaskLink { tracker: "linear".into(), account: self.account.clone(), task_id: format!("id-{key}"), key: key.into() }
    }

    async fn set(&self, link: Option<TaskLink>) -> Result<(), String> {
        set_task(&self.sessions, ID, link).await
    }
}

#[tokio::test]
async fn a_saved_session_is_linked_linked_again_and_unlinked() {
    let s = set_up().await;
    for link in [Some(s.link("SHOP-142")), Some(s.link("SHOP-9")), None] {
        s.set(link.clone()).await.unwrap();
        assert_eq!(saved().task_link, link);
        assert_eq!(saved().external_ref.as_deref(), Some("acme/app#12"));
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_running_session_keeps_the_link_it_is_given() {
    use crate::agent_sessions::registry::recording_sink;
    use crate::agent_sessions::transcript::Recorder;
    use crate::commands::agent_sessions::tests::cat_spec;
    use std::sync::Arc;
    let s = set_up().await;
    let sink = recording_sink(Arc::new(Recorder::new(store(), saved(), 0)), Arc::new(|_: &str, _, _| {}));
    s.sessions.start(AgentKind::Claude, &cat_spec(s.dir.path()), ID, Arc::clone(&sink), Arc::new(|_: &str, _| {})).unwrap();
    s.set(Some(s.link("SHOP-142"))).await.unwrap();
    // A later change of the record the session holds.
    sink(ID, SessionEvent::Renamed { title: "Later".into() });
    assert_eq!((saved().task_link, saved().title.as_deref()), (Some(s.link("SHOP-142")), Some("Later")));
    s.sessions.stop_and_wait(ID, Duration::from_secs(20)).await.unwrap();
    assert_eq!(saved().task_link, Some(s.link("SHOP-142")));
}

#[tokio::test]
async fn a_link_that_is_not_allowed_changes_nothing_and_unlinking_always_works() {
    let s = set_up().await;
    s.set(Some(s.link("SHOP-142"))).await.unwrap();
    let other = TaskLink { account: "a2".into(), ..s.link("SHOP-9") };
    assert!(s.set(Some(other)).await.is_err());
    let text = TaskLink { key: "Retry webhooks".into(), ..s.link("SHOP-9") };
    assert!(s.set(Some(text)).await.is_err());
    set_app_plugin_enabled("tasks", false).unwrap();
    assert!(s.set(Some(s.link("SHOP-9"))).await.is_err());
    assert_eq!(saved().task_link, Some(s.link("SHOP-142")));
    s.set(None).await.unwrap();
    assert_eq!(saved().task_link, None);
}

#[tokio::test]
async fn a_session_that_is_starting_is_not_changed() {
    let s = set_up().await;
    let _starting = s.sessions.mark_starting(ID);
    assert_eq!(s.set(Some(s.link("SHOP-142"))).await.unwrap_err(), STARTING);
    assert_eq!(saved().task_link, None);
}

#[tokio::test]
async fn the_comparison_reads_the_saved_sessions() {
    let s = set_up().await;
    let task = TaskFacts { id: "id-SHOP-142".into(), kind: TaskStatusKind::Started, recognized: true, assigned_to_me: true };
    let found = compare("app", &s.account, &[task.clone()]).unwrap();
    assert_eq!((found.out_of_step.len(), found.without_task.as_slice()), (1, [ID.to_string()].as_slice()));
    s.set(Some(s.link("SHOP-142"))).await.unwrap();
    let found = compare("app", &s.account, &[task]).unwrap();
    assert_eq!((found.out_of_step.len(), found.without_task.len()), (0, 0));
    // The folder is no repository, so nothing is known about the work.
    assert_eq!(found.links[0].work, Some(WorkState::Unknown));
}
