use super::*;
use crate::agent_sessions::events::TurnStop;
use crate::core::{DefaultPermissionMode, SessionAgent};
use std::collections::HashMap;

const ASKER: &str = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";

fn params(title: &str) -> StartSessionParams {
    StartSessionParams {
        title: title.into(),
        prompt: "Fix the flaky cart test.\nRun npm test to check.".into(),
        reason: "It is unrelated to this work".into(),
        ..Default::default()
    }
}

fn place() -> Place {
    Place { key: "shop-key".into(), name: "Shop".into(), folder: "/work/shop".into(), is_repository: true, repositories: vec![] }
}

fn settled(params: &StartSessionParams, agent: AgentKind, defaults: &SessionDefaults, place: Place) -> Result<SessionRequest, String> {
    settle(params, agent, None, defaults, place, uuid::Uuid::new_v4().to_string())
}

/// A host that keeps events in memory and records what it started.
#[derive(Default)]
pub(in crate::agent_sessions) struct FakeHost {
    pub(in crate::agent_sessions) events: Mutex<HashMap<String, Vec<SessionEvent>>>,
    pub(in crate::agent_sessions) started: Mutex<Vec<SessionRequest>>,
    defaults: Mutex<SessionDefaults>,
    fail_start: Mutex<Option<String>>,
    /// Refuse to record events, as a full disk does.
    fail_record: Mutex<bool>,
}

impl RequestHost for FakeHost {
    fn prepare(&self, _asker: String, params: StartSessionParams) -> Pending<'_, SessionRequest> {
        let result = settled(&params, AgentKind::Claude, &self.defaults.lock().unwrap(), place());
        Box::pin(async move { result })
    }

    fn events(&self, id: String) -> Pending<'_, Vec<SessionEvent>> {
        Box::pin(async move {
            // Lets calls that run at once interleave.
            tokio::task::yield_now().await;
            Ok(self.events.lock().unwrap().get(&id).cloned().unwrap_or_default())
        })
    }

    fn record(&self, id: String, event: SessionEvent) -> Pending<'_, ()> {
        Box::pin(async move {
            tokio::task::yield_now().await;
            if *self.fail_record.lock().unwrap() {
                return Err("disk full".into());
            }
            self.events.lock().unwrap().entry(id).or_default().push(event);
            Ok(())
        })
    }

    fn start(&self, _asker: String, request: SessionRequest) -> Pending<'_, ()> {
        Box::pin(async move {
            tokio::task::yield_now().await;
            if let Some(error) = self.fail_start.lock().unwrap().clone() {
                return Err(error);
            }
            let mut started = self.started.lock().unwrap();
            if !started.iter().any(|r| r.request_id == request.request_id) {
                started.push(request);
            }
            Ok(())
        })
    }
}

pub(in crate::agent_sessions) fn book() -> (Arc<FakeHost>, Arc<RequestBook>) {
    let host = Arc::new(FakeHost::default());
    (Arc::clone(&host), Arc::new(RequestBook::new(host)))
}

// ── Settling ─────────────────────────────────────────────────────────────

#[test]
fn a_request_takes_the_users_defaults_and_a_new_worktree() {
    let defaults = SessionDefaults {
        permission_mode: DefaultPermissionMode::AcceptEdits,
        claude: SessionChoice { model: Some("opus".into()), effort: Some("high".into()) },
        ..Default::default()
    };
    let request = settled(&params("Fix the cart"), AgentKind::Claude, &defaults, place()).unwrap();
    assert_eq!(request.permission_mode, PermissionMode::AcceptEdits);
    assert_eq!((request.model.as_deref(), request.effort.as_deref()), (Some("opus"), Some("high")));
    assert!(request.worktree);
    assert_eq!(request.project, "shop-key");
    assert_eq!(request.reason, "It is unrelated to this work");
}

#[test]
fn a_mode_the_agent_does_not_offer_becomes_its_own_default_and_never_allow_all() {
    let all = [DefaultPermissionMode::Ask, DefaultPermissionMode::AcceptEdits, DefaultPermissionMode::Auto, DefaultPermissionMode::Plan];
    for permission_mode in all {
        for agent in AgentKind::ALL {
            let defaults = SessionDefaults { permission_mode, ..Default::default() };
            let mode = settled(&params("T"), agent, &defaults, place()).unwrap().permission_mode;
            assert_ne!(mode, PermissionMode::AllowAll);
            assert!(mode.check(agent).is_ok());
        }
    }
    let cursor = settled(&params("T"), AgentKind::Cursor, &SessionDefaults::default(), place()).unwrap();
    assert_eq!(cursor.permission_mode, PermissionMode::AcceptEdits);
}

#[test]
fn the_agent_cannot_name_a_mode() {
    let schema = serde_json::to_string(&rmcp::schemars::schema_for!(StartSessionParams)).unwrap();
    assert!(!schema.contains("mode\""), "{}", schema);
}

#[test]
fn an_asked_model_does_not_take_the_default_models_effort() {
    let defaults = SessionDefaults {
        claude: SessionChoice { model: Some("opus".into()), effort: Some("max".into()) },
        ..Default::default()
    };
    let asked = StartSessionParams { model: Some("haiku".into()), ..params("T") };
    let request = settled(&asked, AgentKind::Claude, &defaults, place()).unwrap();
    assert_eq!((request.model.as_deref(), request.effort), (Some("haiku"), None));
}

#[test]
fn hidden_text_and_bad_values_are_refused() {
    let refused = |p: StartSessionParams| settled(&p, AgentKind::Claude, &SessionDefaults::default(), place()).unwrap_err();
    refused(StartSessionParams { title: "a\u{202E}b".into(), ..params("T") });
    refused(StartSessionParams { title: "two\nlines".into(), ..params("T") });
    refused(StartSessionParams { title: "x".repeat(TITLE_CHARS + 1), ..params("T") });
    refused(StartSessionParams { prompt: "do\u{200B}this".into(), ..params("T") });
    refused(StartSessionParams { prompt: "  ".into(), ..params("T") });
    refused(StartSessionParams { reason: "a\u{7}b".into(), ..params("T") });
    refused(StartSessionParams { model: Some("--dangerous".into()), ..params("T") });
    refused(StartSessionParams { effort: Some("huge".into()), ..params("T") });
}

#[test]
fn a_folder_of_repositories_needs_one_named_and_a_plain_folder_no_worktree() {
    let defaults = SessionDefaults::default();
    let nested = Place { is_repository: false, repositories: vec!["api".into(), "web".into()], ..place() };
    let err = settled(&params("T"), AgentKind::Claude, &defaults, nested.clone()).unwrap_err();
    assert!(err.contains("api, web"), "{}", err);
    let named = StartSessionParams { repository: Some("web".into()), ..params("T") };
    assert_eq!(settled(&named, AgentKind::Claude, &defaults, nested).unwrap().repository.as_deref(), Some("web"));
    assert!(settled(&named, AgentKind::Claude, &defaults, place()).is_err());

    let plain = Place { is_repository: false, ..place() };
    assert!(settled(&params("T"), AgentKind::Claude, &defaults, plain.clone()).unwrap_err().contains("worktree: false"));
    let in_folder = StartSessionParams { worktree: Some(false), ..params("T") };
    assert!(!settled(&in_folder, AgentKind::Claude, &defaults, plain).unwrap().worktree);
}

#[test]
fn the_askers_agent_keeps_its_plan_and_another_takes_the_default_ones() {
    let asker = Asker { agent: AgentKind::Claude, plan: Some("work".into()) };
    let defaults = SessionDefaults { agent: SessionAgent::Codex, plan: Some("team".into()), ..Default::default() };
    assert_eq!(agent_and_plan(None, &asker, &defaults).unwrap(), (AgentKind::Claude, Some("work".into())));
    assert_eq!(agent_and_plan(Some("codex"), &asker, &defaults).unwrap(), (AgentKind::Codex, Some("team".into())));
    assert_eq!(agent_and_plan(Some("cursor"), &asker, &defaults).unwrap(), (AgentKind::Cursor, None));
    assert!(agent_and_plan(Some("gemini"), &asker, &defaults).is_err());
}

// ── Asking and answering ─────────────────────────────────────────────────

#[tokio::test]
async fn asking_records_a_request_and_starts_nothing() {
    let (host, book) = book();
    let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    assert!(host.started.lock().unwrap().is_empty());
    assert_eq!(host.events.lock().unwrap()[ASKER], vec![SessionEvent::SessionRequested { request: request.clone() }]);
    assert!(asked_text(&request).contains("has NOT started"));
    let states = states_text(&book.list(ASKER).await.unwrap());
    assert!(states.contains("waiting for the user"), "{}", states);
}

#[tokio::test]
async fn a_repeated_ask_returns_the_open_request() {
    let (host, book) = book();
    let first = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    let again = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    assert_eq!(first.request_id, again.request_id);
    assert_eq!(host.events.lock().unwrap()[ASKER].len(), 1);
}

#[tokio::test]
async fn three_requests_may_be_open_even_when_asked_at_once() {
    let (host, book) = book();
    let ask = |n: usize| {
        let book = Arc::clone(&book);
        tokio::spawn(async move { book.ask(ASKER, params(&format!("Task {}", n))).await })
    };
    let calls: Vec<_> = (0..8).map(ask).collect();
    let mut taken = Vec::new();
    for call in calls {
        if let Ok(request) = call.await.unwrap() {
            taken.push(request);
        }
    }
    assert_eq!(taken.len(), MAX_OPEN);
    assert_eq!(host.events.lock().unwrap()[ASKER].len(), MAX_OPEN);
    // An answer frees a place, and another session has places of its own.
    book.answer(ASKER, &taken[0].request_id, false).await.unwrap();
    book.ask(ASKER, params("One more")).await.unwrap();
    book.ask("another", params("Its own")).await.unwrap();
}

#[tokio::test]
async fn approval_starts_what_the_card_showed_after_the_defaults_changed() {
    let (host, book) = book();
    let shown = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    *host.defaults.lock().unwrap() = SessionDefaults {
        permission_mode: DefaultPermissionMode::Auto,
        claude: SessionChoice { model: Some("opus".into()), effort: None },
        ..Default::default()
    };
    let id = book.answer(ASKER, &shown.request_id, true).await.unwrap().unwrap();
    assert_eq!(id, shown.request_id);
    assert_eq!(*host.started.lock().unwrap(), vec![shown]);
    let states = book.list(ASKER).await.unwrap();
    assert_eq!(states[0].outcome, Some(SessionRequestOutcome::Started { session_id: id }));
}

#[tokio::test]
async fn answers_at_once_and_repeated_start_one_session() {
    let (host, book) = book();
    let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    let (a, b) = tokio::join!(book.answer(ASKER, &request.request_id, true), book.answer(ASKER, &request.request_id, true));
    assert_eq!([&a, &b].iter().filter(|r| r.is_ok()).count(), 1);
    assert!(book.answer(ASKER, &request.request_id, true).await.is_err());
    assert_eq!(host.started.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_declined_request_never_starts() {
    let (host, book) = book();
    let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    assert_eq!(book.answer(ASKER, &request.request_id, false).await.unwrap(), None);
    assert!(book.answer(ASKER, &request.request_id, true).await.is_err());
    assert!(host.started.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_failed_start_shows_its_error_and_can_be_tried_again() {
    let (host, book) = book();
    let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    *host.fail_start.lock().unwrap() = Some("Not trusted".into());
    assert_eq!(book.answer(ASKER, &request.request_id, true).await.unwrap_err(), "Not trusted");
    let state = &book.list(ASKER).await.unwrap()[0];
    assert_eq!((state.error.as_deref(), &state.outcome), (Some("Not trusted"), &None));
    *host.fail_start.lock().unwrap() = None;
    assert!(book.answer(ASKER, &request.request_id, true).await.unwrap().is_some());
    assert_eq!(book.list(ASKER).await.unwrap()[0].error, None);
}

#[tokio::test]
async fn a_start_whose_record_was_lost_is_found_again_not_repeated() {
    let (host, book) = book();
    let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    *host.fail_record.lock().unwrap() = true;
    assert!(book.answer(ASKER, &request.request_id, true).await.unwrap().is_some());
    *host.fail_record.lock().unwrap() = false;
    assert_eq!(book.answer(ASKER, &request.request_id, true).await.unwrap(), Some(request.request_id));
    assert_eq!(host.started.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_session_cannot_see_or_answer_anothers_request() {
    let (_, book) = book();
    let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    assert!(book.list("another").await.unwrap().is_empty());
    assert!(book.answer("another", &request.request_id, true).await.is_err());
}

#[tokio::test]
async fn requests_stay_open_past_the_turn_the_exit_and_a_restart() {
    let (host, first) = book();
    let request = first.ask(ASKER, params("Fix the cart")).await.unwrap();
    host.events.lock().unwrap().get_mut(ASKER).unwrap().extend([
        SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None },
        SessionEvent::Exited { code: None, requested: false },
        SessionEvent::ResumedAfterRestart { interrupted_turn: false },
    ]);
    // A new book is what a restarted app has.
    let after = RequestBook::new(Arc::clone(&host) as Arc<dyn RequestHost>);
    assert_eq!(open_request_ids(&host.events.lock().unwrap()[ASKER].clone()), vec![request.request_id.clone()]);
    assert!(after.answer(ASKER, &request.request_id, true).await.unwrap().is_some());
}

// ── The tools and their access ───────────────────────────────────────────

/// Send one MCP message to `url` with `token`.
async fn post(url: &str, token: &str, session: Option<&str>, body: serde_json::Value) -> (u16, Option<String>, String) {
    crate::tls::install_crypto_provider().unwrap();
    let mut request = reqwest::Client::new()
        .post(url)
        .bearer_auth(token)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .body(body.to_string());
    if let Some(session) = session {
        request = request.header("Mcp-Session-Id", session);
    }
    let response = request.send().await.unwrap();
    let id = response.headers().get("mcp-session-id").map(|v| v.to_str().unwrap().to_string());
    (response.status().as_u16(), id, response.text().await.unwrap())
}

async fn open_mcp(url: &str, token: &str) -> Option<String> {
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}});
    let (_, session, _) = post(url, token, None, init).await;
    post(url, token, session.as_deref(), json!({"jsonrpc":"2.0","method":"notifications/initialized"})).await;
    session
}

#[tokio::test]
async fn the_endpoint_serves_two_tools_and_neither_can_approve() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("agent-sessions").join("mcp");
    let (host, book) = book();
    let tools = SessionTools::default();
    let access = tools.access(Arc::clone(&book), &root, ASKER).await.unwrap();
    let session = open_mcp(&access.url, &access.token).await;

    let (_, _, listed) = post(&access.url, &access.token, session.as_deref(), json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).await;
    assert_eq!(listed.matches("\"inputSchema\"").count(), 2, "{}", listed);
    assert!(listed.contains("start_session") && listed.contains("list_session_requests"));

    let call = json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"start_session","arguments":{
        "title":"Fix the cart","prompt":"Fix it","reason":"Unrelated"}}});
    let (_, _, asked) = post(&access.url, &access.token, session.as_deref(), call).await;
    assert!(asked.contains("NOT started"), "{}", asked);
    assert_eq!(book.list(ASKER).await.unwrap().len(), 1, "it asked as the token's session");
    assert!(host.started.lock().unwrap().is_empty());

    let (status, _, _) = post(&access.url, "wrong", session.as_deref(), json!({})).await;
    assert_eq!(status, 401);
    let (url, token) = (access.url.clone(), access.token.clone());
    drop(access);
    let (status, _, _) = post(&url, &token, session.as_deref(), json!({"jsonrpc":"2.0","id":4,"method":"tools/list"})).await;
    assert_eq!(status, 401, "the token goes with the launch");
}

#[tokio::test]
async fn the_config_file_is_private_and_goes_with_the_launch() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("agent-sessions").join("mcp");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("left-by-a-crash.json"), "{}").unwrap();
    let (_, book) = book();
    let tools = SessionTools::default();
    let old = tools.access(Arc::clone(&book), &root, ASKER).await.unwrap();
    assert!(!root.join("left-by-a-crash.json").exists());
    let old_file = old.write_config("{\"a\":1}").unwrap();
    // The next launch of the same session, before the old one is gone.
    let new = tools.access(book, &root, ASKER).await.unwrap();
    let new_file = new.write_config("{\"b\":1}").unwrap();
    assert!(old_file.exists(), "a later launch clears nothing that is in use");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&new_file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    drop(old);
    assert!(!old_file.exists());
    assert!(new_file.exists());
    let grants = Arc::clone(&new.grants);
    let token = new.token.clone();
    assert!(grants.lookup(&token).is_some());
    drop(new);
    assert!(!new_file.exists());
    assert!(grants.lookup(&token).is_none());
}

#[tokio::test]
async fn the_token_is_in_no_argument_or_log_for_any_agent() {
    let dir = tempfile::tempdir().unwrap();
    let (_, book) = book();
    let tools = SessionTools::default();
    let access = tools.access(book, &dir.path().join("a").join("mcp"), ASKER).await.unwrap();
    for agent in AgentKind::ALL {
        let rendered = crate::agent_sessions::extra_mcp::render(agent, &[access.server()], &[], None).unwrap();
        assert!(!rendered.args.iter().any(|arg| arg.contains(&access.token)), "{:?}", agent);
        assert!(!format!("{:?}", rendered).contains(&access.token), "{:?}", agent);
        // The CLI itself does not ask, since the card does.
        let approved = rendered.auto_allow_servers.contains(&SERVER_NAME.to_string())
            || rendered.args.iter().any(|a| a == "mcp__automatic-sessions" || a.contains("default_tools_approval_mode"));
        assert!(approved, "{:?}", agent);
    }
}
