use super::*;
use crate::agent_sessions::events::SessionRequestOutcome;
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

/// The request project `key` in `folder` gets with a new worktree or none.
fn request(key: &str, folder: &Path, worktree: bool) -> SessionRequest {
    let name = key.trim_end_matches("-key").to_string();
    let place = Place { key: key.into(), name, folder: folder.to_string_lossy().into_owned(), is_repository: true, repositories: vec![] };
    let params = StartSessionParams { title: "T".into(), prompt: "P".into(), reason: "R".into(), worktree: Some(worktree), ..Default::default() };
    settle(&params, AgentKind::Claude, None, &Default::default(), place, uuid::Uuid::new_v4().to_string()).unwrap()
}

fn asker_in(key: &str, folder: &Path) -> SessionRecord {
    SessionRecord { project: key.into(), folder: folder.to_string_lossy().into_owned(), ..record() }
}

#[test]
fn trust_scope_and_the_folder_are_checked_again_at_the_start() {
    let _home = crate::core::temp_test_home();
    let dir = tempfile::tempdir().unwrap();
    let (key, folder) = registered(dir.path(), "shop", &["team"]);
    let (peer, peer_folder) = registered(dir.path(), "site", &["team"]);
    let group = serde_json::json!({ "name": "team", "projects": ["shop-id", "site-id"] });
    crate::core::save_group_reconciling_contexts("team", &group.to_string()).unwrap();
    let trust = TrustStore::at(dir.path().join("trusted.json"));
    let asker = asker_in(&key, &folder);
    let refusal = |request: &SessionRequest| check_startable(&asker, request, &trust).unwrap_err();

    let own = request(&key, &folder, true);
    assert!(refusal(&own).contains("not trusted"));
    assert!(refusal(&request(&key, Path::new("/elsewhere"), true)).contains("moved or renamed"));
    let run = SessionRecord { orchestrator_id: Some("o1".into()), ..asker.clone() };
    assert!(check_startable(&run, &own, &trust).unwrap_err().contains("orchestrator"));

    let grouped = request(&peer, &peer_folder, true);
    assert!(refusal(&grouped).contains("not trusted"), "in reach");
    let alone = serde_json::json!({ "name": "team", "projects": ["shop-id"] });
    crate::core::save_group_reconciling_contexts("team", &alone.to_string()).unwrap();
    assert!(refusal(&grouped).contains("only in this project"), "it left the group");
}

#[test]
fn read_only_and_archived_projects_are_refused() {
    let _home = crate::core::temp_test_home();
    let dir = tempfile::tempdir().unwrap();
    let (key, folder) = registered(dir.path(), "shop", &["team"]);
    let (peer, _) = registered(dir.path(), "site", &["team"]);
    let group = serde_json::json!({ "name": "team", "projects": ["shop-id", "site-id"] });
    crate::core::save_group_reconciling_contexts("team", &group.to_string()).unwrap();
    let trust = TrustStore::at(dir.path().join("trusted.json"));

    crate::core::set_project_read_only(&peer, true).unwrap();
    let err = requested_place(&key, Some("site")).unwrap_err();
    assert!(err.contains("Choose one of: shop."), "{}", err);
    crate::core::set_project_read_only(&peer, false).unwrap();
    crate::core::set_project_read_only(&key, true).unwrap();
    for worktree in [true, false] {
        let err = check_startable(&asker_in(&key, &folder), &request(&key, &folder, worktree), &trust).unwrap_err();
        assert!(err.contains("read-only"), "{}", err);
    }
    let err = requested_place(&key, Some("nowhere")).unwrap_err();
    assert!(err.contains("Choose one of: site."), "{}", err);
    crate::core::set_project_read_only(&key, false).unwrap();

    crate::core::set_project_archived(&key, true).unwrap();
    crate::core::set_project_archived(&peer, true).unwrap();
    let err = check_startable(&asker_in(&key, &folder), &request(&key, &folder, true), &trust).unwrap_err();
    assert!(err.contains("archived"), "{}", err);
    assert!(requested_place(&key, Some("site")).unwrap_err().contains("There is none now"));
}

#[test]
fn a_move_can_name_any_open_project_and_is_checked_again() {
    let _home = crate::core::temp_test_home();
    let dir = tempfile::tempdir().unwrap();
    let (key, folder) = registered(dir.path(), "shop", &[]);
    let (other, other_folder) = registered(dir.path(), "site", &[]);
    let asker = asker_in(&key, &folder);
    let propose = |project: &str| proposed_move(&asker, &MoveSessionParams { project: project.into(), reason: "R".into() });

    let request = propose("site").unwrap();
    assert_eq!((request.project.as_str(), Path::new(&request.folder)), (other.as_str(), other_folder.as_path()));
    assert!(check_move(&asker, &request).is_ok());
    assert!(propose("shop").unwrap_err().contains("already in this project"));
    assert_eq!(propose("nowhere").unwrap_err(), NO_SUCH_TARGET);
    let worker = SessionRecord { orchestrator_id: Some("o1".into()), ..asker.clone() };
    assert!(check_move(&worker, &request).is_err());
    let forged = MoveRequest { project_name: "shop".into(), ..request.clone() };
    assert!(check_move(&asker, &forged).unwrap_err().contains("moved or renamed"));

    // The user hears why. The agent hears the same as for no such project.
    crate::core::set_project_read_only(&other, true).unwrap();
    assert_eq!(propose("site").unwrap_err(), NO_SUCH_TARGET);
    assert!(check_move(&asker, &request).unwrap_err().contains("read-only"));
    crate::core::set_project_read_only(&other, false).unwrap();
    crate::core::set_project_archived(&other, true).unwrap();
    assert_eq!(propose("site").unwrap_err(), NO_SUCH_TARGET);
    assert!(check_move(&asker, &request).unwrap_err().contains("archived"));
}

#[test]
fn an_approved_work_type_is_checked_again() {
    let dir = tempfile::tempdir().unwrap();
    let list = WorkTypeStore::at(dir.path().join("work-types.json")).list();
    let params = WorkTypeParams { work_type: "Bug fix".into(), reason: "It is a bug".into() };
    let request = requested(&list, None, &params, "w1".into()).unwrap();
    let refusal = |record: SessionRecord, request: &WorkTypeRequest| check_work_type(&record, &list, request).unwrap_err();

    assert!(check_work_type(&record(), &list, &request).is_ok());
    assert!(refusal(SessionRecord { orchestrator_run: Some("o1".into()), ..record() }, &request).contains("orchestrator"));
    assert!(refusal(SessionRecord { orchestrator_id: Some("o1".into()), ..record() }, &request).contains("orchestrator"));
    assert!(refusal(SessionRecord { archived: true, ..record() }, &request).contains("archived"));
    assert!(refusal(record(), &WorkTypeRequest { reason: "a\u{202E}b".into(), ..request.clone() }).contains("reason"));
    let forged = WorkTypeRequest { work_type: "small-task".into(), ..request.clone() };
    assert!(refusal(record(), &forged).contains("changed since"));
}

// ── Messaging orchestrators ──────────────────────────────────────────────

#[test]
fn a_sender_is_read_from_its_record_on_every_call() {
    let _home = crate::core::temp_test_home();
    let dir = tempfile::tempdir().unwrap();
    let (shop, folder) = registered(dir.path(), "shop", &[]);
    let (site, _) = registered(dir.path(), "site", &[]);
    let store = TranscriptStore::default_location().unwrap();
    let id = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";
    let saved = |change: &dyn Fn(&mut SessionRecord)| {
        let mut record = SessionRecord { id: id.into(), title: Some("Checkout".into()), ..asker_in(&shop, &folder) };
        change(&mut record);
        store.save_record(&record).unwrap();
        session_sender(id)
    };

    let expected = SessionSender { session_id: id.into(), title: Some("Checkout".into()), project: shop.clone(), mode: PermissionMode::AllowAll };
    assert_eq!(saved(&|_| {}).unwrap(), expected);
    assert_eq!(saved(&|r| r.project = "shop".into()).unwrap(), expected, "a record can hold the project's name");
    assert_eq!(saved(&|r| r.project = site.clone()).unwrap().project, site, "it moved");
    assert!(saved(&|r| r.project = "gone".into()).unwrap_err().contains("no longer in Automatic"));
    assert!(saved(&|r| r.archived = true).unwrap_err().contains("archived"));
    assert!(saved(&|r| r.orchestrator_id = Some("o1".into())).unwrap_err().contains("orchestrator directs"));
    assert!(saved(&|r| r.orchestrator_run = Some("o1".into())).unwrap_err().contains("orchestrator directs"));
}

// ── Dev servers ──────────────────────────────────────────────────────────

#[cfg(unix)]
#[test]
fn a_session_runs_only_its_own_projects_saved_servers() {
    use super::super::session_servers::{answer as answer_call, start_approved};
    use crate::agent_sessions::server_tools::{ServerAnswer, ServerCheckout, ServerParams, StartServerParams};
    use crate::plugins::dev_servers::{process, registry, PackageManager, ServerConfig, PLUGIN_ID};

    let answer = |record: &SessionRecord, call: &ServerCall| {
        answer_call(record, call).map(|answer| match answer {
            ServerAnswer::Done(text) => text,
            ServerAnswer::Ask(request) => panic!("it asked: {request:?}"),
        })
    };
    let _home = crate::core::temp_test_home();
    let dir = tempfile::tempdir().unwrap();
    let (shop, folder) = registered(dir.path(), "shop", &[]);
    let (site, _) = registered(dir.path(), "site", &[]);
    let server = |name: &str| ServerConfig {
        id: String::new(),
        name: name.into(),
        package_manager: PackageManager::Command,
        script: "echo http://localhost:4391; sleep 30".into(),
        subdirectory: String::new(),
        port: None,
        created_at: String::new(),
    };
    let web = registry::save_config(&shop, server("web")).unwrap();
    let foreign = registry::save_config(&site, server("foreign")).unwrap();
    let asker = asker_in(&shop, &folder);
    let start = |server: &str| ServerCall::Start(StartServerParams { server: server.into(), checkout: ServerCheckout::Session, reason: "R".into() });
    let stop = ServerCall::Stop(ServerParams { server: "web".into() });

    assert!(answer(&asker, &ServerCall::List).unwrap_err().contains("plugin is off"));
    crate::core::set_app_plugin_enabled(PLUGIN_ID, true).unwrap();
    let listed = answer(&asker, &ServerCall::List).unwrap();
    assert!(listed.contains("\"web\"") && !listed.contains("foreign"), "{listed}");
    assert!(answer(&asker, &start(&foreign.id)).unwrap_err().contains("no saved dev server"));
    let planning = SessionRecord { permission_mode: PermissionMode::Plan, ..asker.clone() };
    assert!(answer(&planning, &start("web")).unwrap_err().contains("permission mode"));
    let worker = SessionRecord { orchestrator_id: Some("o1".into()), ..asker.clone() };
    assert!(answer(&worker, &ServerCall::List).unwrap_err().contains("orchestrator"));
    let archived = SessionRecord { archived: true, ..asker.clone() };
    assert!(answer(&archived, &ServerCall::List).unwrap_err().contains("archived"));

    let started = answer(&asker, &start("web")).unwrap();
    assert!(started.contains("\"running\":true") && started.contains("http://localhost:4391/"), "{started}");
    assert_eq!(answer(&asker, &start("web")).unwrap(), started, "a repeat changes nothing");
    assert!(answer(&asker, &stop).unwrap().contains("\"running\":false"));

    // Outside Allow all, the same call starts nothing until the user agrees.
    let asking = SessionRecord { permission_mode: PermissionMode::AcceptEdits, ..asker.clone() };
    let ServerAnswer::Ask(request) = answer_call(&asking, &start("web")).unwrap() else { panic!("it did not ask") };
    assert!(answer(&asking, &ServerCall::List).unwrap().contains("\"running\":false"));
    let edited = registry::save_config(&shop, ServerConfig { script: "sleep 31".into(), ..web.clone() }).unwrap();
    assert!(start_approved(&asking, &request).unwrap_err().contains("changed since"));
    registry::save_config(&shop, ServerConfig { script: web.script.clone(), ..edited }).unwrap();
    assert!(start_approved(&asking, &request).unwrap().contains("\"running\":true"));
    assert!(answer(&asking, &stop).unwrap().contains("\"running\":false"), "a stop needs no approval");
    process::forget(&web.id).unwrap();
}

#[test]
fn a_started_server_is_announced_only_to_a_session_that_can_take_it() {
    use SessionActivity::{Waiting, Working};
    assert!(takes_server_news(&record(), Some(Waiting)) && takes_server_news(&record(), Some(Working)));
    assert!(!takes_server_news(&record(), None), "it is not running");
    assert!(!takes_server_news(&SessionRecord { paused: true, ..record() }, Some(Waiting)));
    assert!(!takes_server_news(&SessionRecord { on_hold: true, ..record() }, Some(Waiting)));
    let cursor = SessionRecord { agent: AgentKind::Cursor, ..record() };
    assert!(takes_server_news(&cursor, Some(Waiting)) && !takes_server_news(&cursor, Some(Working)));
}

// ── Starting in a real repository ────────────────────────────────────────

#[cfg(unix)]
mod starting {
    use super::*;
    use crate::agent_sessions::session_requests::Timing;
    use crate::agent_sessions::transcript::Recorder;
    use crate::agent_sessions::session_requests::{SetWaitingParams, WaitingOn};
    use crate::agent_sessions::waiting::WaitLoss;
    use sessions_cmd::PromptStatus;
    use std::collections::{HashMap, HashSet};
    use std::sync::Mutex;
    use std::time::Duration;

    pub(super) const ASKER: &str = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";

    /// Save `event` in session `id`'s transcript.
    pub(super) fn append(id: &str, event: SessionEvent) {
        let store = TranscriptStore::default_location().unwrap();
        let record = store.load_record(id).unwrap();
        let last = store.last_seq(id).unwrap();
        Recorder::new(store, record, last).record(&event);
    }

    fn opened() -> SessionEvent {
        SessionEvent::Started { agent_session_id: "cli-1".into(), model: None }
    }

    /// What the next session's CLI does with its brief.
    #[derive(Clone, Copy, Default)]
    enum Cli {
        #[default]
        Takes,
        /// Refuses to launch, before or after the record is saved.
        NoLaunch { saved: bool },
        /// Ends before the brief arrives, after an error of its own.
        Refuses,
        /// Is too slow to say.
        Pending,
        /// Takes the brief and then cannot open a session, as Codex can.
        FailsAfter,
        /// Refuses the brief, after a hook wrote a file in its folder.
        WritesThenRefuses,
    }

    /// Sessions that run no CLI. The transcripts are real.
    #[derive(Default)]
    struct FakeSessions {
        cli: Mutex<Cli>,
        launched: Mutex<Vec<SessionRecord>>,
        running: Mutex<HashSet<String>>,
        briefs: Mutex<HashMap<String, String>>,
        /// The user resumes a session as soon as it was stopped.
        resumes_after_stop: Mutex<bool>,
        /// The orchestrator service. `None`: orchestrators are turned off.
        service: Mutex<Option<Arc<Running>>>,
        /// A client for a stand-in for Linear.
        linear: Mutex<Option<LinearClient>>,
    }

    impl Sessions for Arc<FakeSessions> {
        fn launch(&self, record: SessionRecord) -> Pending<'_, ()> {
            let cli = *self.cli.lock().unwrap();
            self.launched.lock().unwrap().push(record.clone());
            if !matches!(cli, Cli::NoLaunch { saved: false }) {
                TranscriptStore::default_location().unwrap().save_record(&record).unwrap();
            }
            if matches!(cli, Cli::NoLaunch { .. }) {
                return Box::pin(async { Err("The CLI could not start".into()) });
            }
            self.running.lock().unwrap().insert(record.id);
            Box::pin(async { Ok(()) })
        }

        fn send(&self, id: String, text: String, origin: PromptOrigin) -> Pending<'_, PromptStatus> {
            let brief = SessionEvent::UserPrompt { text: text.clone(), attachments: vec![], origin: Some(origin) };
            self.briefs.lock().unwrap().insert(id.clone(), text);
            let refused = || {
                append(&id, SessionEvent::Error { message: "Unknown option".into() });
                append(&id, SessionEvent::Exited { code: Some(1), requested: false });
                Err("The session ended before it took the message".to_string())
            };
            let result = match *self.cli.lock().unwrap() {
                Cli::Takes => {
                    append(&id, brief);
                    append(&id, opened());
                    Ok(PromptStatus::Sent)
                }
                Cli::Pending => Ok(PromptStatus::Pending),
                Cli::FailsAfter => {
                    append(&id, brief);
                    append(&id, SessionEvent::Error { message: "Codex refused thread/start".into() });
                    append(&id, SessionEvent::TurnEnded { stop: crate::agent_sessions::events::TurnStop::Failed, message: None });
                    Ok(PromptStatus::Sent)
                }
                Cli::WritesThenRefuses => {
                    let folder = self.launched.lock().unwrap().last().unwrap().folder.clone();
                    std::fs::write(Path::new(&folder).join("notes.txt"), "from a hook").unwrap();
                    refused()
                }
                Cli::Refuses | Cli::NoLaunch { .. } => refused(),
            };
            Box::pin(async { result })
        }

        fn queues(&self, _asker: String, _call: QueueCall) -> Pending<'_, String> {
            Box::pin(async { Err("these tests have no queues".to_string()) })
        }

        fn stop(&self, id: String) -> Pending<'_, ()> {
            if !*self.resumes_after_stop.lock().unwrap() {
                self.running.lock().unwrap().remove(&id);
            }
            Box::pin(async { Ok(()) })
        }

        fn is_running(&self, id: &str) -> bool {
            self.running.lock().unwrap().contains(id)
        }

        fn record(&self, id: String, event: SessionEvent) -> Pending<'_, ()> {
            append(&id, event);
            Box::pin(async { Ok(()) })
        }

        fn registry(&self) -> SessionRegistry {
            SessionRegistry::default()
        }

        fn removed(&self) {}

        fn orchestrators(&self) -> Pending<'_, Arc<Running>> {
            let service = self.service.lock().unwrap().clone();
            Box::pin(async move { service.ok_or_else(|| "Orchestrators are turned off".to_string()) })
        }

        fn linear(&self) -> Result<LinearClient, String> {
            self.linear.lock().unwrap().take().ok_or_else(|| "No client".to_string())
        }
    }

    /// A trusted project in a real repository, with a session that asks.
    struct Fixture {
        _home: crate::core::TempTestHome,
        dir: tempfile::TempDir,
        folder: PathBuf,
        sessions: Arc<FakeSessions>,
        book: Arc<RequestBook>,
    }

    fn git(folder: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(folder)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// The project's folder and asking session, under the test's home.
    pub(super) fn trusted_project(dir: &Path, agent: AgentKind) -> PathBuf {
        let dir = std::fs::canonicalize(dir).unwrap();
        let (key, folder) = registered(&dir, "shop", &[]);
        git(&folder, &["commit", "-q", "--allow-empty", "-m", "init"]);
        let trust = TrustStore::default_location().unwrap();
        trust.trust(&folder, &trust.folder_trust(&folder).unwrap().fingerprint).unwrap();
        let mut asker = SessionRecord { id: ASKER.into(), agent, ..asker_in(&key, &folder) };
        asker.title = Some("Checkout".into());
        TranscriptStore::default_location().unwrap().save_record(&asker).unwrap();
        folder
    }

    fn fixture() -> Fixture {
        let home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        let folder = trusted_project(dir.path(), AgentKind::Claude);
        let program = setup::test_cli::stub(dir.path(), AgentKind::Claude);
        setup::save_cli_location(AgentKind::Claude, Some(program.to_string_lossy().into_owned())).unwrap();
        let sessions = Arc::new(FakeSessions::default());
        let host = Arc::new(SessionHost::new(Arc::clone(&sessions)));
        let timing = Timing { limit: Duration::from_millis(50), poll: Duration::from_millis(10) };
        Fixture { _home: home, dir, folder, sessions, book: Arc::new(RequestBook::with_timing(host, timing)) }
    }

    fn params() -> StartSessionParams {
        StartSessionParams { title: "Fix the cart".into(), prompt: "Fix it".into(), reason: "Unrelated".into(), ..Default::default() }
    }

    impl Fixture {
        async fn ask(&self) -> SessionRequest {
            self.book.ask(ASKER, params()).await.unwrap()
        }

        fn cli(&self, cli: Cli) {
            *self.sessions.cli.lock().unwrap() = cli;
        }

        fn session_branches(&self) -> String {
            git(&self.folder, &["branch", "--list", "session/*"])
        }

        /// Nothing is left of a session: no record, worktree or branch.
        fn assert_clean(&self, id: &str) {
            assert!(saved_record(id).unwrap().is_none());
            assert!(!self.sessions.is_running(id));
            assert_eq!(git(&self.folder, &["worktree", "list"]).lines().count(), 1);
            assert_eq!(self.session_branches(), "");
        }
    }

    #[tokio::test]
    async fn an_agent_reads_the_task_its_session_is_linked_to_now() {
        use crate::core::tasks::linear::test_server::{Answer, TestServer};
        use crate::core::tasks::{save_task_tracker, LinearProject, TaskLink, TaskTracker};
        let f = fixture();
        let store = TranscriptStore::default_location().unwrap();
        let refused = || async { f.book.read_task(ASKER).await.unwrap_err() };
        assert!(refused().await.contains("plugin is off"));
        crate::core::set_app_plugin_enabled("tasks", true).unwrap();
        assert!(refused().await.contains("not linked"));

        let owner = serde_json::json!({ "data": { "viewer": { "id": "sam", "displayName": "Sam", "organization": { "id": "acme", "name": "Acme" } } } });
        let nothing = || Answer::json(200, serde_json::json!({ "data": { "found": { "nodes": [] } } }));
        let issue = serde_json::json!({
            "id": "t1", "identifier": "SHOP-142", "title": "Retry webhooks", "priority": 2, "url": "https://linear.app/x",
            "updatedAt": "2026-12-30T01:02:03.000Z", "state": { "id": "s1", "name": "Doing", "color": "#5E6AD2", "type": "started" },
            "assignee": null, "cycle": null, "labels": { "nodes": [] }, "description": "Five times.",
            "comments": { "nodes": [], "pageInfo": { "hasNextPage": false } },
        });
        let task = || Answer::json(200, serde_json::json!({ "data": { "found": { "nodes": [issue.clone()] } } }));
        let (held, release) = task().held();
        let server = TestServer::start(vec![Answer::json(200, owner), task(), nothing(), held]);
        let account = crate::core::tasks::linear::add_api_key(&server.client(), "lin_api_MARKERhost0001", None).await.unwrap().id;
        let record = store.load_record(ASKER).unwrap();
        let ident = crate::core::canonical_project_ident(&record.project).unwrap();
        let source = LinearProject { id: "p1".into(), name: "Storefront".into() };
        save_task_tracker(&ident, Some(&TaskTracker::Linear { account: account.clone(), project: source })).unwrap();
        let link = TaskLink { tracker: "linear".into(), account, task_id: "t1".into(), key: "SHOP-142".into() };
        let linked = SessionRecord { task_link: Some(link), ..record };
        store.save_record(&linked).unwrap();
        let connect = || *f.sessions.linear.lock().unwrap() = Some(server.client());

        connect();
        assert!(f.book.read_task(ASKER).await.unwrap().contains("Retry webhooks"));
        connect();
        assert!(refused().await.contains("no longer has it"));
        // The user unlinks the session while the tracker answers.
        connect();
        let (read, ()) = tokio::join!(f.book.read_task(ASKER), async {
            while server.requests().len() < 4 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            store.save_record(&SessionRecord { task_link: None, ..linked.clone() }).unwrap();
            drop(release);
        });
        let refusal = read.unwrap_err();
        assert!(refusal.contains("not linked") && !refusal.contains("Retry"), "{}", refusal);

        store.save_record(&SessionRecord { orchestrator_id: Some("o1".into()), ..linked }).unwrap();
        assert!(refused().await.contains("orchestrator"));
    }

    #[tokio::test]
    async fn a_session_messages_an_orchestrator_of_its_project_through_the_service() {
        use crate::orchestrators::record::{Preset, Scope};
        use crate::orchestrators::tools::tests::{fixture_with, FakeControl, ORCH};
        let f = fixture();
        assert!(f.book.orchestrators(ASKER).await.unwrap_err().contains("turned off"));
        // The router reads this too, and drops the messages while it is off.
        let mut settings = crate::core::read_settings().unwrap();
        (settings.agent_sessions_enabled, settings.orchestrators_enabled) = (true, true);
        crate::core::write_settings(&settings).unwrap();

        let control = Arc::new(FakeControl::with_projects(&["shop-key"]));
        let running = Hub::default().start(control, Arc::new(|_: &str| {})).await.unwrap();
        let mut orchestrator = fixture_with(FakeControl::default(), Preset::TestManager).records.load(ORCH).unwrap();
        orchestrator.scope = Scope::Project { key: "shop-key".into() };
        orchestrator.policy.act_on_user_sessions.allow = true;
        orchestrator.policy.send_message.allow = true;
        running.records.insert(&orchestrator).unwrap();
        *f.sessions.service.lock().unwrap() = Some(Arc::clone(&running));

        assert!(f.book.orchestrators(ASKER).await.unwrap().contains(ORCH));
        let message_as = |client: &str| SessionMessageParams { orchestrator_id: ORCH.into(), text: "Run the tests".into(), client_id: client.into() };
        let message = || message_as("c1");
        // The clean-up at the service's start holds the orchestrator's lock
        // for a moment, and the refusal then says to try again.
        let send = |client: &'static str| {
            let book = Arc::clone(&f.book);
            async move {
                loop {
                    match book.message_orchestrator(ASKER, message_as(client)).await {
                        Err(e) if e.contains("Try again later with the same client_id") => tokio::time::sleep(Duration::from_millis(10)).await,
                        settled => return settled.unwrap(),
                    }
                }
            }
        };
        let waits = || -> Vec<SessionEvent> {
            saved_events(ASKER).unwrap().into_iter().filter(|e| matches!(e, SessionEvent::WaitChanged { .. })).collect()
        };
        let set_mode = |mode: PermissionMode| {
            let store = TranscriptStore::default_location().unwrap();
            let record = store.load_record(ASKER).unwrap();
            store.save_record(&SessionRecord { permission_mode: mode, ..record }).unwrap();
        };
        set_mode(PermissionMode::AllowAll);
        assert!(send("c0").await.contains("Queued"));
        assert_eq!(waits(), [], "no reply can reach a session in Allow all, so it does not wait for one");
        set_mode(PermissionMode::Ask);
        assert!(send("c1").await.contains("Queued"));
        assert!(send("c1").await.contains("already sent"));
        let ledger = running.ledgers.read(ORCH).unwrap();
        assert_eq!(ledger.session_messages.len(), 2);
        assert_eq!(ledger.session_messages[0].session_id, ASKER);
        let waits = waits();
        assert!(
            matches!(&waits[..], [SessionEvent::WaitChanged { wait: SessionWait::Orchestrator { orchestrator_id, reason: None, .. } }] if orchestrator_id == ORCH),
            "the message starts one wait, and its repeat none: {:?}",
            waits
        );

        let store = TranscriptStore::default_location().unwrap();
        let record = store.load_record(ASKER).unwrap();
        let loss = |service: Option<&Running>| crate::commands::agent_sessions::wait_loss(&record, service);
        assert!(record.wait.is_some());
        assert_eq!(loss(Some(&running)), None);
        assert_eq!(loss(None), Some(WaitLoss::Restarted), "without the service, nothing holds the message");
        assert_eq!(crate::commands::agent_sessions::wait_loss(&SessionRecord { wait: None, ..record.clone() }, None), None);
        let again = SetWaitingParams { on: WaitingOn::Orchestrator, orchestrator_id: Some(ORCH.into()), reason: "Second in the queue".into() };
        assert!(f.book.set_waiting(ASKER, again).await.unwrap().contains("Triage"));
        assert!(matches!(store.load_record(ASKER).unwrap().wait, Some(SessionWait::Orchestrator { reason: Some(r), .. }) if r == "Second in the queue"));
        running.set_enabled(false);
        assert_eq!(loss(Some(&running)), Some(WaitLoss::Off));

        store.save_record(&SessionRecord { archived: true, ..record }).unwrap();
        assert!(f.book.orchestrators(ASKER).await.unwrap_err().contains("archived"));
        assert!(f.book.message_orchestrator(ASKER, message()).await.unwrap_err().contains("archived"));
    }

    #[tokio::test]
    async fn an_approved_session_runs_what_the_card_showed_in_its_own_worktree() {
        let f = fixture();
        let request = f.ask().await;
        assert_eq!(git(&f.folder, &["worktree", "list"]).lines().count(), 1, "asking makes nothing");
        let id = f.book.answer(ASKER, &request, Answer::Start).await.unwrap().unwrap();
        let record = saved_record(&id).unwrap().unwrap();
        assert_eq!(id, request.request_id);
        assert_eq!(record.requested_by.as_deref(), Some(ASKER));
        assert_eq!((record.agent, record.permission_mode, record.project.as_str()), (request.agent, request.permission_mode, "shop-key"));
        assert_eq!(record.title.as_deref(), Some("Fix the cart"));
        let branch = record.worktree_branch.clone().unwrap();
        assert!(record.worktree_start_branch.is_some());
        assert_eq!(git(Path::new(&record.folder), &["branch", "--show-current"]).trim(), branch);
        assert_ne!(Path::new(&record.folder), f.folder);
        let origin = PromptOrigin::Session { session_id: ASKER.into(), title: Some("Checkout".into()) };
        assert!(matches!(&saved_events(&id).unwrap()[0], SessionEvent::UserPrompt { text, origin: Some(o), .. } if text == "Fix it" && *o == origin));
        assert!(f.book.list(ASKER).await.unwrap()[0].outcome.is_some());
    }

    #[tokio::test]
    async fn a_session_that_fails_to_start_leaves_nothing_and_can_be_tried_again() {
        let f = fixture();
        let request = f.ask().await;
        for (cli, reason) in [
            (Cli::NoLaunch { saved: false }, "The CLI could not start"),
            (Cli::NoLaunch { saved: true }, "The CLI could not start"),
            (Cli::Refuses, "Claude Code reported: \"Unknown option\""),
            (Cli::FailsAfter, "Claude Code reported: \"Codex refused thread/start\""),
        ] {
            f.cli(cli);
            assert_eq!(f.book.answer(ASKER, &request, Answer::Start).await.unwrap_err(), reason);
            f.assert_clean(&request.request_id);
            assert_eq!(f.book.list(ASKER).await.unwrap()[0].error.as_deref(), Some(reason));
        }
        f.cli(Cli::Takes);
        assert!(f.book.answer(ASKER, &request, Answer::Start).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn a_worktree_that_holds_a_file_is_kept_and_named() {
        let f = fixture();
        let request = f.ask().await;
        f.cli(Cli::WritesThenRefuses);
        let err = f.book.answer(ASKER, &request, Answer::Start).await.unwrap_err();
        let folder = f.sessions.launched.lock().unwrap()[0].folder.clone();
        assert!(err.contains(&folder) && err.contains("changes that are not committed"), "{}", err);
        assert!(Path::new(&folder).join("notes.txt").exists());
        assert!(saved_record(&request.request_id).unwrap().is_none());
    }

    #[tokio::test]
    async fn a_slow_cli_keeps_running_and_the_card_closes_when_it_answers() {
        let f = fixture();
        let request = f.ask().await;
        f.cli(Cli::Pending);
        assert_eq!(f.book.answer(ASKER, &request, Answer::Start).await.unwrap(), None);
        assert!(f.sessions.is_running(&request.request_id));
        assert!(f.book.list(ASKER).await.unwrap()[0].starting);
        let origin = PromptOrigin::Session { session_id: ASKER.into(), title: None };
        append(&request.request_id, SessionEvent::UserPrompt { text: "Fix it".into(), attachments: vec![], origin: Some(origin) });
        append(&request.request_id, opened());
        for _ in 0..200 {
            if f.book.list(ASKER).await.unwrap()[0].outcome.is_some() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the card never closed");
    }

    #[tokio::test]
    async fn a_start_a_crash_cut_off_is_done_again_and_a_finished_one_is_not() {
        let f = fixture();
        let request = f.ask().await;
        f.cli(Cli::Pending);
        // The crash: launched, with a worktree, but no brief and no CLI.
        SessionHost::new(Arc::clone(&f.sessions)).start_requested(ASKER.into(), request.clone()).await.unwrap();
        f.sessions.running.lock().unwrap().clear();
        let old = saved_record(&request.request_id).unwrap().unwrap().folder;
        f.cli(Cli::Takes);
        f.book.answer(ASKER, &request, Answer::Start).await.unwrap().unwrap();
        assert!(!Path::new(&old).exists());
        assert_eq!(f.session_branches().lines().count(), 1);

        // The crash: the session took its brief, but the answer was not saved.
        let second = f.book.ask(ASKER, StartSessionParams { title: "Second".into(), ..params() }).await.unwrap();
        SessionHost::new(Arc::clone(&f.sessions)).start_requested(ASKER.into(), second.clone()).await.unwrap();
        let launches = f.sessions.launched.lock().unwrap().len();
        assert_eq!(f.book.answer(ASKER, &second, Answer::Start).await.unwrap(), Some(second.request_id));
        assert_eq!(f.sessions.launched.lock().unwrap().len(), launches);
    }

    fn brief() -> SessionEvent {
        let origin = PromptOrigin::Session { session_id: ASKER.into(), title: None };
        SessionEvent::UserPrompt { text: "Fix it".into(), attachments: vec![], origin: Some(origin) }
    }

    fn typed() -> SessionEvent {
        SessionEvent::UserPrompt { text: "Use npm".into(), attachments: vec![], origin: None }
    }

    impl Fixture {
        /// A start whose CLI has not answered. Returns its worktree.
        async fn start_unconfirmed(&self, request: &SessionRequest) -> PathBuf {
            self.cli(Cli::Pending);
            assert_eq!(self.book.answer(ASKER, request, Answer::Start).await.unwrap(), None);
            PathBuf::from(saved_record(&request.request_id).unwrap().unwrap().folder)
        }

        /// What the app is after a restart: nothing in memory, and the
        /// sessions resumed.
        fn restarted(&self) -> Arc<RequestBook> {
            let timing = Timing { limit: Duration::from_millis(50), poll: Duration::from_millis(10) };
            Arc::new(RequestBook::with_timing(Arc::new(SessionHost::new(Arc::clone(&self.sessions))), timing))
        }

        async fn outcome(&self) -> Option<SessionRequestOutcome> {
            self.book.list(ASKER).await.unwrap()[0].outcome.clone()
        }
    }

    #[tokio::test]
    async fn ending_a_start_removes_it_or_keeps_what_holds_work() {
        for (what, part) in [("nothing", None), ("brief", Some("took its brief")), ("typed", Some("holds messages")), ("file", Some("not committed"))] {
            let f = fixture();
            let request = f.ask().await;
            let folder = f.start_unconfirmed(&request).await;
            let id = request.request_id.clone();
            match what {
                "brief" => [brief(), opened()].into_iter().for_each(|e| append(&id, e)),
                "typed" => append(&id, typed()),
                "file" => std::fs::write(folder.join("notes.txt"), "from a hook").unwrap(),
                _ => {}
            }
            f.book.answer(ASKER, &request, Answer::Decline).await.unwrap();
            assert!(!f.sessions.is_running(&id), "{}", what);
            match (f.outcome().await.unwrap(), part) {
                (SessionRequestOutcome::Declined, None) => f.assert_clean(&id),
                (SessionRequestOutcome::Kept { session_id, note }, Some(part)) => {
                    assert!(note.contains(part), "{}", note);
                    assert!(saved_record(&session_id).unwrap().is_some() && folder.exists());
                }
                other => panic!("{}: {:?}", what, other),
            }
        }
    }

    #[tokio::test]
    async fn a_failed_session_the_user_wrote_in_keeps_its_messages() {
        let f = fixture();
        let request = f.ask().await;
        let folder = f.start_unconfirmed(&request).await;
        let id = &request.request_id;
        append(id, typed());
        append(id, SessionEvent::Exited { code: Some(1), requested: false });
        for _ in 0..200 {
            if f.outcome().await.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(matches!(f.outcome().await, Some(SessionRequestOutcome::Kept { .. })));
        assert!(saved_events(id).unwrap().contains(&typed()));
        assert!(folder.exists());
    }

    /// A request forged with the id of a session that is not its own.
    #[tokio::test]
    async fn no_button_touches_a_session_that_was_not_started_for_the_request() {
        let own = |r: SessionRecord| r;
        let worker = |r| SessionRecord { orchestrator_id: Some("o1".into()), ..r };
        let run = |r| SessionRecord { orchestrator_run: Some("o1".into()), ..r };
        let marked = |r| SessionRecord { requested_by: Some(ASKER.into()), ..r };
        let others = |r| SessionRecord { requested_by: Some("another".into()), ..r };
        type Change = Box<dyn Fn(SessionRecord) -> SessionRecord>;
        let kinds: Vec<(&str, Change)> = vec![
            ("user", Box::new(own)),
            ("worker", Box::new(worker)),
            ("run", Box::new(run)),
            ("marked worker", Box::new(move |r| marked(worker(r)))),
            ("marked run", Box::new(move |r| marked(run(r)))),
            ("another session's", Box::new(others)),
        ];
        for (kind, change) in kinds {
            // A session with a message of its own, and one with none yet.
            for events in [vec![typed(), opened()], vec![]] {
                let f = fixture();
                let request = f.ask().await;
                let id = request.request_id.clone();
                let store = TranscriptStore::default_location().unwrap();
                let victim = SessionRecord { id: id.clone(), ..store.load_record(ASKER).unwrap() };
                store.save_record(&change(victim)).unwrap();
                events.iter().for_each(|event| append(&id, event.clone()));
                f.sessions.running.lock().unwrap().insert(id.clone());
                let before = (saved_record(&id).unwrap(), saved_events(&id).unwrap());

                let refused = f.book.answer(ASKER, &request, Answer::Start).await.unwrap_err();
                assert!(refused.contains("Another session already has"), "{}: {}", kind, refused);
                append(ASKER, SessionEvent::SessionRequestStarting { request_id: id.clone() });
                let refused = f.book.answer(ASKER, &request, Answer::Check).await.unwrap_err();
                assert!(refused.contains("Another session already has"), "{}: {}", kind, refused);
                assert_eq!(f.book.answer(ASKER, &request, Answer::Decline).await.unwrap(), None);

                assert_eq!(f.outcome().await, Some(SessionRequestOutcome::Declined), "{}", kind);
                assert!(f.sessions.is_running(&id), "{} was stopped", kind);
                assert_eq!((saved_record(&id).unwrap(), saved_events(&id).unwrap()), before, "{}", kind);
                assert!(f.sessions.launched.lock().unwrap().is_empty());
            }
        }
    }

    #[tokio::test]
    async fn ending_a_start_whose_project_is_gone_still_closes_the_request() {
        let f = fixture();
        let request = f.ask().await;
        let folder = f.start_unconfirmed(&request).await;
        crate::core::delete_project("shop-key").unwrap();
        f.book.answer(ASKER, &request, Answer::Decline).await.unwrap();
        assert!(matches!(f.outcome().await, Some(SessionRequestOutcome::Kept { .. })));
        assert!(!f.sessions.is_running(&request.request_id));
        assert!(saved_record(&request.request_id).unwrap().is_some() && folder.exists());
    }

    #[tokio::test]
    async fn a_session_resumed_while_it_is_removed_is_not_deleted() {
        let f = fixture();
        let request = f.ask().await;
        f.start_unconfirmed(&request).await;
        *f.sessions.resumes_after_stop.lock().unwrap() = true;
        f.book.answer(ASKER, &request, Answer::Decline).await.unwrap();
        let Some(SessionRequestOutcome::Kept { note, .. }) = f.outcome().await else { panic!("not kept") };
        assert!(note.contains("in use"), "{}", note);
        assert!(saved_record(&request.request_id).unwrap().is_some());
    }

    #[tokio::test]
    async fn after_a_restart_check_again_cleans_up_a_session_without_its_brief() {
        let f = fixture();
        let request = f.ask().await;
        SessionHost::new(Arc::clone(&f.sessions)).start_requested(ASKER.into(), request.clone()).await.unwrap();
        f.sessions.briefs.lock().unwrap().clear();
        let store = TranscriptStore::default_location().unwrap();
        store.delete(&request.request_id).unwrap();
        store.save_record(&f.sessions.launched.lock().unwrap()[0]).unwrap();
        append(&request.request_id, opened());
        append(ASKER, SessionEvent::SessionRequestStarting { request_id: request.request_id.clone() });
        let after = f.restarted();
        let launches = f.sessions.launched.lock().unwrap().len();
        assert!(after.answer(ASKER, &request, Answer::Check).await.unwrap_err().contains("never took its brief"));
        f.assert_clean(&request.request_id);
        assert_eq!(f.sessions.launched.lock().unwrap().len(), launches);
        let state = after.list(ASKER).await.unwrap().remove(0);
        assert!(!state.starting && state.outcome.is_none());
        assert!(after.answer(ASKER, &request, Answer::Start).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn a_model_that_cannot_be_checked_is_allowed_and_marked() {
        use std::os::unix::fs::PermissionsExt;
        let f = fixture();
        // Signed in, but it answers no question about its models.
        let program = f.dir.path().join("claude-silent");
        let script = "#!/bin/sh\ncase \"$1\" in\n --version) echo '9.9.9 (Claude Code)' ;;\n auth) echo '{\"loggedIn\":true,\"authMethod\":\"claude.ai\"}' ;;\n *) exit 1 ;;\nesac\n";
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        setup::save_cli_location(AgentKind::Claude, Some(program.to_string_lossy().into_owned())).unwrap();
        let asked = StartSessionParams { model: Some("opus-99".into()), ..params() };
        assert!(f.book.ask(ASKER, asked).await.unwrap().model_unchecked);
        let plain = StartSessionParams { title: "Plain".into(), ..params() };
        assert!(!f.book.ask(ASKER, plain).await.unwrap().model_unchecked, "the user's own default is not in question");
    }
}

// ── Live ─────────────────────────────────────────────────────────────────

/// The approval path with the installed CLIs: everything but the window and
/// the Tauri command, whose sessions [`LiveSessions`] stands in for. Run with
/// `cargo test --lib live_approval -- --ignored --nocapture --test-threads=1`.
#[cfg(unix)]
mod live_approval {
    use super::*;
    use crate::agent_sessions::instructions::SessionFacts;
    use crate::agent_sessions::registry::recording_sink;
    use crate::agent_sessions::transcript::Recorder;
    use std::time::Duration;

    /// Real CLIs in a registry of their own, with real transcripts.
    #[derive(Default)]
    struct LiveSessions {
        registry: SessionRegistry,
    }

    impl Sessions for LiveSessions {
        fn launch(&self, record: SessionRecord) -> Pending<'_, ()> {
            let start = || {
                let store = TranscriptStore::default_location()?;
                let trust = TrustStore::default_location()?;
                let (spec, _) = sessions_cmd::session_launch_spec(&record, &trust, None, &SessionFacts::default())?;
                store.save_record(&record)?;
                let recorder = Arc::new(Recorder::new(store, record.clone(), 0));
                let sink = recording_sink(recorder, Arc::new(|_, _, event| eprintln!("  {:?}", event)));
                self.registry.start(record.agent, &spec, &record.id, sink, Arc::new(|_, _| {}))
            };
            let started = start();
            Box::pin(async { started })
        }

        fn send(&self, id: String, text: String, origin: PromptOrigin) -> Pending<'_, sessions_cmd::PromptStatus> {
            Box::pin(async move { send_brief(&self.registry, &id, text, origin).await })
        }

        fn queues(&self, _asker: String, _call: QueueCall) -> Pending<'_, String> {
            Box::pin(async { Err("these tests have no queues".to_string()) })
        }

        fn stop(&self, id: String) -> Pending<'_, ()> {
            Box::pin(async move { self.registry.stop_and_wait(&id, STOP_LIMIT).await })
        }

        fn is_running(&self, id: &str) -> bool {
            self.registry.is_running(id)
        }

        fn record(&self, id: String, event: SessionEvent) -> Pending<'_, ()> {
            super::starting::append(&id, event);
            Box::pin(async { Ok(()) })
        }

        fn registry(&self) -> SessionRegistry {
            self.registry.clone()
        }

        fn removed(&self) {}

        fn orchestrators(&self) -> Pending<'_, Arc<Running>> {
            Box::pin(async { Err("Orchestrators are turned off".into()) })
        }

        fn linear(&self) -> Result<LinearClient, String> {
            Err("No tasks here".into())
        }
    }

    /// Ask, approve, and check that the new session runs in its own worktree
    /// and answers its brief.
    async fn run(agent: AgentKind) {
        use super::starting::{trusted_project, ASKER};
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        let folder = trusted_project(dir.path(), agent);
        let sessions = LiveSessions::default();
        let registry = sessions.registry.clone();
        let book = Arc::new(RequestBook::new(Arc::new(SessionHost::new(sessions))));
        let params = StartSessionParams {
            title: "Say the word".into(),
            prompt: "Reply with only the word PELICAN. Do nothing else.".into(),
            reason: "A test".into(),
            ..Default::default()
        };
        let request = book.ask(ASKER, params).await.unwrap();
        let id = book.answer(ASKER, &request, Answer::Start).await.unwrap().expect("confirmed within the limit");
        eprintln!("{:?} confirmed in {:?}", agent, request.permission_mode);
        assert!(book.list(ASKER).await.unwrap()[0].outcome.is_some());
        let record = saved_record(&id).unwrap().unwrap();
        assert_ne!(Path::new(&record.folder), folder);
        assert!(Path::new(&record.folder).is_dir() && record.worktree_branch.is_some());
        let ended = |events: &[SessionEvent]| events.iter().any(|e| matches!(e, SessionEvent::TurnEnded { .. }));
        for _ in 0..600 {
            if ended(&saved_events(&id).unwrap()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let events = saved_events(&id).unwrap();
        registry.stop_and_wait(&id, STOP_LIMIT).await.unwrap();
        let reply: String = events
            .iter()
            .filter_map(|e| match e {
                SessionEvent::MessageChunk { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(ended(&events) && reply.contains("PELICAN"), "{}", reply);
    }

    #[tokio::test]
    #[ignore = "drives the real Claude Code CLI with the user's plan"]
    async fn live_approval_claude() {
        run(AgentKind::Claude).await;
    }

    #[tokio::test]
    #[ignore = "drives the real Codex CLI with the user's plan"]
    async fn live_approval_codex() {
        run(AgentKind::Codex).await;
    }

    #[tokio::test]
    #[ignore = "drives the real Cursor CLI with the user's plan"]
    async fn live_approval_cursor() {
        run(AgentKind::Cursor).await;
    }
}
