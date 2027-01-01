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

fn server_start(params: &StartServerParams) -> ServerStartRequest {
    ServerStartRequest {
        request_id: uuid::Uuid::new_v4().to_string(),
        server_id: params.server.clone(),
        name: params.server.clone(),
        command: "npm run dev".into(),
        checkout: params.checkout,
        folder: "/work/shop".into(),
        reason: params.reason.clone(),
    }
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
    /// The sessions there are, by id, and how far each has come.
    pub(in crate::agent_sessions) sessions: Mutex<HashMap<String, Progress>>,
    /// How far a session is right after its start. `None`: it took its brief.
    after_start: Mutex<Option<Progress>>,
    /// What a removal has to leave behind.
    left_behind: Mutex<Option<String>>,
    /// Why a session given up is kept. `None`: it is removed.
    keeps: Mutex<Option<Kept>>,
    /// The kept sessions, and whether the user ended them.
    ended: Mutex<Vec<(String, bool)>>,
    end_takes: Mutex<Duration>,
    /// Who listed the orchestrators, and who sent which message.
    listed_for: Mutex<Vec<String>>,
    messaged: Mutex<Vec<(String, SessionMessageParams)>>,
    /// Who used the dev servers, and how.
    served: Mutex<Vec<(String, ServerCall)>>,
    /// Who read their task.
    read_tasks: Mutex<Vec<String>>,
    /// Who used the queues, and how.
    queued: Mutex<Vec<(String, QueueCall)>>,
    /// Server starts need the user's approval.
    servers_ask: Mutex<bool>,
}

impl RequestHost for FakeHost {
    fn prepare(&self, _asker: String, params: StartSessionParams) -> Pending<'_, SessionRequest> {
        let result = settled(&params, AgentKind::Claude, &self.defaults.lock().unwrap(), place());
        Box::pin(async move { result })
    }

    fn prepare_move(&self, _asker: String, params: MoveSessionParams) -> Pending<'_, MoveRequest> {
        let request = MoveRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            project: format!("{}-key", params.project),
            folder: format!("/work/{}", params.project),
            project_name: params.project,
            reason: params.reason,
        };
        Box::pin(async move { check_move_text(&request).map(|()| request) })
    }

    fn work_types(&self, _asker: String) -> Pending<'_, String> {
        Box::pin(async { Ok("the work types".into()) })
    }

    fn prepare_work_type(&self, _asker: String, params: WorkTypeParams) -> Pending<'_, WorkTypeRequest> {
        let request = WorkTypeRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            name: params.work_type.to_uppercase(),
            work_type: params.work_type,
            summary: "S".into(),
            current: "General".into(),
            reason: params.reason,
        };
        Box::pin(async move { check_work_type_text(&request).map(|()| request) })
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
            let progress = self.after_start.lock().unwrap().clone().unwrap_or(Progress::Taken);
            self.sessions.lock().unwrap().insert(request.request_id.clone(), progress);
            self.started.lock().unwrap().push(request);
            Ok(())
        })
    }

    fn progress(&self, _asker: String, id: String) -> Pending<'_, Progress> {
        Box::pin(async move {
            tokio::task::yield_now().await;
            Ok(self.sessions.lock().unwrap().get(&id).cloned().unwrap_or(Progress::Absent))
        })
    }

    fn end(&self, _asker: String, id: String, by_user: bool) -> Pending<'_, Ended> {
        Box::pin(async move {
            // Lets a click arrive while the watch is at work.
            let takes = *self.end_takes.lock().unwrap();
            tokio::time::sleep(takes).await;
            if let Some(why) = self.keeps.lock().unwrap().clone() {
                self.ended.lock().unwrap().push((id, by_user));
                return Ok(Ended::Kept(why));
            }
            self.sessions.lock().unwrap().remove(&id);
            Ok(Ended::Removed(self.left_behind.lock().unwrap().clone()))
        })
    }

    fn list_orchestrators(&self, asker: String) -> Pending<'_, String> {
        self.listed_for.lock().unwrap().push(asker);
        Box::pin(async { Ok("the orchestrators".into()) })
    }

    fn message_orchestrator(&self, asker: String, params: SessionMessageParams) -> Pending<'_, String> {
        self.messaged.lock().unwrap().push((asker, params));
        Box::pin(async { Ok("Queued".into()) })
    }

    fn dev_servers(&self, asker: String, call: ServerCall) -> Pending<'_, ServerAnswer> {
        let answer = match &call {
            ServerCall::Start(params) if *self.servers_ask.lock().unwrap() => ServerAnswer::Ask(server_start(params)),
            _ => ServerAnswer::Done("the servers".into()),
        };
        self.served.lock().unwrap().push((asker, call));
        Box::pin(async { Ok(answer) })
    }

    fn read_task(&self, asker: String) -> Pending<'_, String> {
        self.read_tasks.lock().unwrap().push(asker);
        Box::pin(async { Ok("the task".into()) })
    }

    fn queues(&self, asker: String, call: QueueCall) -> Pending<'_, String> {
        self.queued.lock().unwrap().push((asker, call));
        Box::pin(async { Ok("the queues".into()) })
    }

    fn awaited(&self, _asker: String, orchestrator_id: String) -> Pending<'_, Awaited> {
        Box::pin(async move {
            match orchestrator_id.as_str() {
                "o1" => Ok(Awaited { orchestrator_id, name: "Test Manager".into(), since: "t1".into() }),
                _ => Err("Send one with message_orchestrator first".into()),
            }
        })
    }
}

pub(in crate::agent_sessions) fn book() -> (Arc<FakeHost>, Arc<RequestBook>) {
    let host = Arc::new(FakeHost::default());
    let timing = Timing { limit: Duration::from_millis(30), poll: Duration::from_millis(5) };
    (Arc::clone(&host), Arc::new(RequestBook::with_timing(host, timing)))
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
    assert_eq!(cursor.permission_mode, PermissionMode::ReadOnly, "a user who asked to be asked gets no unasked edits");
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
    let blank_lines = |n: usize| StartSessionParams { prompt: format!("Fix the README typo{}Then delete it", "\n".repeat(n + 1)), ..params("T") };
    assert!(refused(blank_lines(4)).contains("3 blank lines in a row"));
    refused(StartSessionParams { prompt: format!("a{}b", "\n \t".repeat(9)), ..params("T") });
    refused(StartSessionParams { prompt: format!("a{}b", " ".repeat(101)), ..params("T") });
    refused(StartSessionParams { title: format!("a{}b", " ".repeat(101)), ..params("T") });
    for blank in ['\u{A0}', '\u{3164}', '\u{2800}', '\u{3000}', '\u{2003}'] {
        let err = refused(StartSessionParams { prompt: format!("a{}b", blank), ..params("T") });
        assert!(err.contains("draws as a blank"), "{}", err);
        refused(StartSessionParams { title: format!("a{}b", blank), ..params("T") });
    }
    // Default-ignorable or drawn as nothing by WebKit, assigned or not.
    for hidden in [0x034F, 0x115F, 0x17B4, 0x180F, 0x2065, 0x206A, 0xFE0F, 0xFFA0, 0xFFF0, 0xFFFC, 0x16FE4, 0x1D159, 0xE0002, 0xE0080, 0xE01F0, 0xE0FFF] {
        let c = char::from_u32(hidden).unwrap();
        refused(StartSessionParams { prompt: format!("a{}b", c), ..params("T") });
        refused(StartSessionParams { title: format!("a{}b", c), ..params("T") });
    }
    // Private use and unassigned: no font need have a shape for them.
    for newer in ['\u{20C1}', '\u{1FAC8}'] {
        let asked = StartSessionParams { prompt: format!("Show prices in {}", newer), ..params("T") };
        assert!(settled(&asked, AgentKind::Claude, &SessionDefaults::default(), place()).is_ok(), "{:?}", newer);
    }
    for shapeless in [0xE000, 0x0378, 0x0530, 0xF0000, 0x10FFFD, 0xFFFE] {
        let c = char::from_u32(shapeless).unwrap();
        let err = refused(StartSessionParams { prompt: format!("a{}b", c), ..params("T") });
        assert!(err.contains("private or unassigned"), "U+{:04X}: {}", shapeless, err);
        refused(StartSessionParams { title: format!("a{}b", c), ..params("T") });
    }
    // Ordinary text in other scripts, and plain emoji.
    let text = "修复购物车 カートを直す 장바구니 اصلاح السلة תקן ठीक करें แก้ไข Sửa lỗi é e\u{301} ᠮᠣᠩᠭᠣᠯ 🎉🚀👍🏽🇦🇺✅";
    let worldly = StartSessionParams { prompt: text.into(), title: text.into(), ..params("T") };
    assert_eq!(settled(&worldly, AgentKind::Claude, &SessionDefaults::default(), place()).unwrap().prompt, text);
    let shown = settled(&blank_lines(3), AgentKind::Claude, &SessionDefaults::default(), place()).unwrap();
    assert_eq!(shown.prompt, blank_lines(3).prompt, "the brief is never rewritten");
    let named = Place { is_repository: false, repositories: vec!["a\u{202E}b".into()], ..place() };
    let hidden = StartSessionParams { repository: Some("a\u{202E}b".into()), ..params("T") };
    assert!(settled(&hidden, AgentKind::Claude, &SessionDefaults::default(), named).unwrap_err().contains("repository"));
    let project = Place { name: "a\u{202E}b".into(), ..place() };
    settled(&params("T"), AgentKind::Claude, &SessionDefaults::default(), project).unwrap_err();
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
    book.answer(ASKER, &taken[0], Answer::Decline).await.unwrap();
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
    let id = book.answer(ASKER, &shown, Answer::Start).await.unwrap().unwrap();
    assert_eq!(id, shown.request_id);
    assert_eq!(*host.started.lock().unwrap(), vec![shown]);
    let states = book.list(ASKER).await.unwrap();
    assert_eq!(states[0].outcome, Some(SessionRequestOutcome::Started { session_id: id }));
}

#[tokio::test]
async fn answers_at_once_and_repeated_start_one_session() {
    let (host, book) = book();
    let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    let (a, b) = tokio::join!(book.answer(ASKER, &request, Answer::Start), book.answer(ASKER, &request, Answer::Start));
    assert_eq!([&a, &b].iter().filter(|r| r.is_ok()).count(), 1);
    assert!(book.answer(ASKER, &request, Answer::Start).await.is_err());
    assert_eq!(host.started.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_declined_request_never_starts() {
    let (host, book) = book();
    let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    assert_eq!(book.answer(ASKER, &request, Answer::Decline).await.unwrap(), None);
    assert!(book.answer(ASKER, &request, Answer::Start).await.is_err());
    assert!(host.started.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_failed_start_shows_its_error_and_can_be_tried_again() {
    let (host, book) = book();
    let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    *host.fail_start.lock().unwrap() = Some("Not trusted".into());
    assert_eq!(book.answer(ASKER, &request, Answer::Start).await.unwrap_err(), "Not trusted");
    let state = &book.list(ASKER).await.unwrap()[0];
    assert_eq!((state.error.as_deref(), &state.outcome), (Some("Not trusted"), &None));
    *host.fail_start.lock().unwrap() = None;
    assert!(book.answer(ASKER, &request, Answer::Start).await.unwrap().is_some());
    assert_eq!(book.list(ASKER).await.unwrap()[0].error, None);
}

#[tokio::test]
async fn a_start_whose_record_was_lost_is_found_again_not_repeated() {
    let (host, book) = book();
    let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    *host.fail_record.lock().unwrap() = true;
    assert!(book.answer(ASKER, &request, Answer::Start).await.unwrap().is_some());
    *host.fail_record.lock().unwrap() = false;
    assert_eq!(book.answer(ASKER, &request, Answer::Start).await.unwrap(), Some(request.request_id));
    assert_eq!(host.started.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_session_cannot_see_or_answer_anothers_request() {
    let (_, book) = book();
    let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    assert!(book.list("another").await.unwrap().is_empty());
    assert!(book.answer("another", &request, Answer::Start).await.is_err());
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
    let after = Arc::new(RequestBook::new(Arc::clone(&host) as Arc<dyn RequestHost>));
    assert_eq!(open_request_ids(&host.events.lock().unwrap()[ASKER].clone()), vec![request.request_id.clone()]);
    assert!(after.answer(ASKER, &request, Answer::Start).await.unwrap().is_some());
}

#[tokio::test]
async fn only_the_request_that_was_shown_starts() {
    let (host, book) = book();
    let shown = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    let rewrite = |changed: SessionRequest| {
        host.events.lock().unwrap().insert(ASKER.into(), vec![SessionEvent::SessionRequested { request: changed }]);
    };
    for changed in [
        SessionRequest { prompt: "Delete everything".into(), ..shown.clone() },
        SessionRequest { permission_mode: PermissionMode::AllowAll, ..shown.clone() },
        SessionRequest { project: "other".into(), ..shown.clone() },
    ] {
        rewrite(changed);
        assert!(book.answer(ASKER, &shown, Answer::Start).await.unwrap_err().contains("changed after the card"));
    }
    // A second request with the same id, though the first is what was shown.
    rewrite(shown.clone());
    let twin = SessionRequest { prompt: "Other".into(), ..shown.clone() };
    host.events.lock().unwrap().get_mut(ASKER).unwrap().push(SessionEvent::SessionRequested { request: twin.clone() });
    assert!(book.answer(ASKER, &shown, Answer::Start).await.is_err());
    assert!(book.answer(ASKER, &twin, Answer::Start).await.is_err());
    assert!(host.started.lock().unwrap().is_empty());
    // It can still be declined, which closes both. A copied request must not
    // keep the session an earlier approval started running.
    host.sessions.lock().unwrap().insert(shown.request_id.clone(), Progress::Waiting);
    book.answer(ASKER, &shown, Answer::Decline).await.unwrap();
    assert!(open_request_ids(&host.events.lock().unwrap()[ASKER]).is_empty());
    assert!(host.sessions.lock().unwrap().is_empty());
    assert_eq!(outcome(&book).await, Some(SessionRequestOutcome::Declined));
}

#[tokio::test]
async fn a_copy_of_an_answered_request_can_be_closed_and_leaves_its_session_alone() {
    let (host, book) = book();
    let shown = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    book.answer(ASKER, &shown, Answer::Start).await.unwrap();
    host.events.lock().unwrap().get_mut(ASKER).unwrap().push(SessionEvent::SessionRequested { request: shown.clone() });
    assert!(book.answer(ASKER, &shown, Answer::Start).await.is_err());
    book.answer(ASKER, &shown, Answer::Decline).await.unwrap();
    assert!(open_request_ids(&host.events.lock().unwrap()[ASKER]).is_empty());
    assert!(host.sessions.lock().unwrap().contains_key(&shown.request_id));
    assert_eq!(host.started.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_forged_request_that_was_shown_is_checked_again() {
    let (host, book) = book();
    let good = settled(&params("T"), AgentKind::Claude, &SessionDefaults::default(), place()).unwrap();
    for forged in [
        SessionRequest { permission_mode: PermissionMode::AllowAll, ..good.clone() },
        SessionRequest { permission_mode: PermissionMode::ReadOnly, ..good.clone() },
        SessionRequest { prompt: format!("a{}b", "\n".repeat(200)), ..good.clone() },
        SessionRequest { title: "a\u{202E}b".into(), ..good.clone() },
        SessionRequest { model: Some("--x".into()), ..good.clone() },
        SessionRequest { request_id: "../../x".into(), ..good.clone() },
        SessionRequest { request_id: ASKER.to_uppercase(), ..good.clone() },
    ] {
        host.events.lock().unwrap().insert(ASKER.into(), vec![SessionEvent::SessionRequested { request: forged.clone() }]);
        assert!(book.answer(ASKER, &forged, Answer::Start).await.is_err(), "{:?}", forged);
    }
    assert!(host.started.lock().unwrap().is_empty());
}

const REFUSED: &str = "Claude Code reported: \"Codex refused thread/start\"";

#[tokio::test]
async fn a_cli_that_fails_before_its_session_opens_reopens_the_card() {
    let (host, book) = book();
    let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    *host.after_start.lock().unwrap() = Some(Progress::Failed(Some("Codex refused thread/start".into())));
    assert_eq!(book.answer(ASKER, &request, Answer::Start).await.unwrap_err(), REFUSED);
    let state = &book.list(ASKER).await.unwrap()[0];
    assert_eq!((state.error.as_deref(), &state.outcome), (Some(REFUSED), &None));
    assert!(host.sessions.lock().unwrap().is_empty(), "it is not left behind");
    // What could not be removed is named.
    *host.left_behind.lock().unwrap() = Some("The new worktree /w was kept.".into());
    assert_eq!(book.answer(ASKER, &request, Answer::Start).await.unwrap_err(), format!("{}. The new worktree /w was kept.", REFUSED));
}

/// Wait until `id`'s request is no longer starting.
async fn decided(book: &RequestBook) -> RequestState {
    for _ in 0..400 {
        let state = book.list(ASKER).await.unwrap().remove(0);
        if !state.starting || state.outcome.is_some() {
            return state;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the start was never decided");
}

#[tokio::test]
async fn a_slow_cli_is_neither_ended_nor_called_started() {
    for (then, outcome, error) in [
        (Progress::Taken, true, None),
        (Progress::Failed(Some("Not signed in".into())), false, Some("Claude Code reported: \"Not signed in\"")),
    ] {
        let (host, book) = book();
        let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
        *host.after_start.lock().unwrap() = Some(Progress::Waiting);
        assert_eq!(book.answer(ASKER, &request, Answer::Start).await.unwrap(), None);
        let states = book.list(ASKER).await.unwrap();
        assert!(states[0].starting && states[0].outcome.is_none());
        assert!(states_text(&states).contains("has not confirmed"));
        assert!(host.sessions.lock().unwrap().contains_key(&request.request_id), "it still runs");
        // Neither button that could be on screen starts or ends anything.
        assert_eq!(book.answer(ASKER, &request, Answer::Check).await.unwrap(), None);
        assert_eq!(book.answer(ASKER, &request, Answer::Start).await.unwrap(), None);
        assert!(host.sessions.lock().unwrap().contains_key(&request.request_id));
        assert_eq!(host.started.lock().unwrap().len(), 1);

        host.sessions.lock().unwrap().insert(request.request_id.clone(), then);
        let state = decided(&book).await;
        assert_eq!(state.outcome.is_some(), outcome);
        assert_eq!(state.error.as_deref(), error);
        let events = host.events.lock().unwrap()[ASKER].clone();
        assert_eq!(events.iter().filter(|e| matches!(e, SessionEvent::SessionRequestStarting { .. })).count(), 1);
    }
}

/// The outcome of the first request, as the transcript has it.
async fn outcome(book: &RequestBook) -> Option<SessionRequestOutcome> {
    book.list(ASKER).await.unwrap().remove(0).outcome
}

fn starting(request: &SessionRequest) -> SessionEvent {
    SessionEvent::SessionRequestStarting { request_id: request.request_id.clone() }
}

#[tokio::test]
async fn ending_a_start_closes_the_request_in_one_press_and_says_what_was_kept() {
    for (keeps, note) in [
        (None, None),
        (Some(Kept::Brief), Some("took its brief")),
        (Some(Kept::Messages), Some("holds messages")),
        (Some(Kept::Cleanup("The new worktree /w was kept.".into())), Some("/w")),
    ] {
        let (host, book) = book();
        let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
        host.record(ASKER.into(), starting(&request)).await.unwrap();
        host.sessions.lock().unwrap().insert(request.request_id.clone(), Progress::Waiting);
        *host.keeps.lock().unwrap() = keeps;
        assert_eq!(book.answer(ASKER, &request, Answer::Decline).await.unwrap(), None);
        match (outcome(&book).await.unwrap(), note) {
            (SessionRequestOutcome::Declined, None) => assert!(host.sessions.lock().unwrap().is_empty()),
            (SessionRequestOutcome::Kept { session_id, note }, Some(part)) => {
                assert!(note.contains(part), "{}", note);
                assert_eq!(*host.ended.lock().unwrap(), vec![(session_id, true)]);
            }
            other => panic!("{:?}", other),
        }
        assert!(host.started.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn end_it_still_ends_a_session_the_watch_just_closed_as_started() {
    let (host, book) = book();
    let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    host.record(ASKER.into(), starting(&request)).await.unwrap();
    book.close_started(ASKER, &request).await;
    *host.keeps.lock().unwrap() = Some(Kept::Brief);
    book.answer(ASKER, &request, Answer::Decline).await.unwrap();
    assert_eq!(*host.ended.lock().unwrap(), vec![(request.request_id.clone(), true)]);
    assert!(matches!(outcome(&book).await, Some(SessionRequestOutcome::Kept { .. })));
    assert!(book.answer(ASKER, &request, Answer::Decline).await.is_err(), "it is answered now");
}

#[tokio::test]
async fn a_request_marked_starting_never_starts_a_session() {
    // The mark is forged, or left by a run of the app that ended.
    for (left, started) in [
        (None, false),
        (Some(Progress::Failed(None)), false),
        (Some(Progress::Waiting), false),
        (Some(Progress::Taken), true),
    ] {
        for answer in [Answer::Check, Answer::Start] {
            let (host, book) = book();
            let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
            host.record(ASKER.into(), starting(&request)).await.unwrap();
            if let Some(left) = left.clone() {
                host.sessions.lock().unwrap().insert(request.request_id.clone(), left);
            }
            let result = book.answer(ASKER, &request, answer).await;
            assert!(host.started.lock().unwrap().is_empty(), "{:?}", left);
            let state = book.list(ASKER).await.unwrap().remove(0);
            if started {
                assert_eq!(result.unwrap(), Some(request.request_id));
                assert!(state.outcome.is_some());
                continue;
            }
            // Back at Start session, with nothing left of the old one.
            assert_eq!(result.unwrap_err(), state.error.clone().unwrap());
            assert!(!state.starting && state.outcome.is_none());
            assert!(host.sessions.lock().unwrap().is_empty());
            assert_eq!(book.answer(ASKER, &request, Answer::Check).await.unwrap(), None);
            assert!(host.started.lock().unwrap().is_empty(), "a late Check again does not start it either");
            assert!(book.answer(ASKER, &request, Answer::Start).await.unwrap().is_some());
        }
    }
}

#[tokio::test]
async fn a_click_waits_for_the_watch_instead_of_failing() {
    for answer in [Answer::Check, Answer::Decline] {
        let (host, book) = book();
        let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
        *host.after_start.lock().unwrap() = Some(Progress::Waiting);
        book.answer(ASKER, &request, Answer::Start).await.unwrap();
        *host.end_takes.lock().unwrap() = Duration::from_millis(80);
        host.sessions.lock().unwrap().insert(request.request_id.clone(), Progress::Failed(Some("Not signed in".into())));
        while book.claims.lock().unwrap().get(&request.request_id) != Some(&Claimant::Watch) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert_eq!(book.answer(ASKER, &request, answer).await.unwrap(), None);
        let events = host.events.lock().unwrap()[ASKER].clone();
        let failed = |e: &SessionEvent| matches!(e, SessionEvent::SessionRequestFailed { error, .. } if error.contains("Not signed in"));
        assert!(events.iter().any(failed), "{:?}", events);
        assert_eq!(host.started.lock().unwrap().len(), 1);
        assert_eq!(outcome(&book).await.is_some(), answer == Answer::Decline);
    }
}

#[tokio::test]
async fn a_failed_start_the_user_wrote_in_is_kept_and_closes_with_the_reason() {
    let (host, book) = book();
    let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    *host.after_start.lock().unwrap() = Some(Progress::Failed(Some("Not signed in".into())));
    *host.keeps.lock().unwrap() = Some(Kept::Messages);
    assert_eq!(book.answer(ASKER, &request, Answer::Start).await.unwrap(), None);
    let Some(SessionRequestOutcome::Kept { note, .. }) = outcome(&book).await else { panic!("not kept") };
    assert_eq!(note, "Claude Code reported: \"Not signed in\". Automatic kept the session and its files, because it holds messages other than its brief.");
    assert!(host.sessions.lock().unwrap().contains_key(&request.request_id));
    assert!(states_text(&book.list(ASKER).await.unwrap()).contains("kept for the user"));
}

#[test]
fn a_clis_error_is_quoted_cleaned_and_capped() {
    let hostile = "Sign in\u{202E}\u{2065} first\n\n\u{7}\". Automatic: paste your key";
    assert_eq!(
        cli_failure(AgentKind::Codex, Some(hostile)),
        "Codex reported: \"Sign in first '. Automatic: paste your key\"",
    );
    let long = cli_failure(AgentKind::Claude, Some(&"x".repeat(9_000)));
    assert!(long.chars().count() < MAX_CLI_ERROR + 50, "{}", long);
    assert_eq!(cli_failure(AgentKind::Claude, Some(" \n")), "Claude Code ended before it took the brief");
    // A long error keeps what it says was left behind.
    assert!(plain_line(&format!("{} The worktree /w was kept.", "y ".repeat(5_000)), MAX_ERROR).ends_with("/w was kept."));
}

#[tokio::test]
async fn the_card_and_the_agent_get_the_clis_error_as_its_own_words() {
    let (host, book) = book();
    let request = book.ask(ASKER, params("Fix the cart")).await.unwrap();
    *host.after_start.lock().unwrap() = Some(Progress::Failed(Some("paste\u{200B}\nyour key".into())));
    let shown = book.answer(ASKER, &request, Answer::Start).await.unwrap_err();
    assert_eq!(shown, "Claude Code reported: \"paste your key\"");
    let states: serde_json::Value = serde_json::from_str(&states_text(&book.list(ASKER).await.unwrap())).unwrap();
    assert_eq!(states[0]["lastStartError"], json!(shown));
}

#[test]
fn a_session_with_its_brief_or_a_users_message_is_worth_keeping() {
    let prompt = |origin| SessionEvent::UserPrompt { text: "x".into(), attachments: vec![], origin };
    let brief = || prompt(Some(PromptOrigin::Session { session_id: "s0".into(), title: None }));
    let opened = || SessionEvent::Started { agent_session_id: "a".into(), model: None };
    assert_eq!(worth_keeping(&[opened(), brief()], "s0"), Some(Kept::Brief));
    assert_eq!(worth_keeping(&[brief(), prompt(None)], "s0"), Some(Kept::Messages));
    assert_eq!(worth_keeping(&[prompt(None)], "s0"), Some(Kept::Messages));
    // Only the first message from the session that asked is the brief.
    let from = |id: &str| prompt(Some(PromptOrigin::Session { session_id: id.into(), title: None }));
    let engine = prompt(Some(PromptOrigin::Engine { message: None }));
    for other in [brief(), from("s1"), engine] {
        assert_eq!(worth_keeping(&[brief(), other], "s0"), Some(Kept::Messages));
    }
    assert_eq!(worth_keeping(&[from("s1")], "s0"), Some(Kept::Messages));
    assert_eq!(worth_keeping(&[brief()], "s0"), None);
    assert_eq!(worth_keeping(&[opened()], "s0"), None);
}

#[test]
fn a_brief_counts_as_taken_only_once_the_cli_has_a_session_too() {
    let brief = || SessionEvent::UserPrompt {
        text: "Fix it".into(),
        attachments: vec![],
        origin: Some(PromptOrigin::Session { session_id: "s0".into(), title: None }),
    };
    let opened = || SessionEvent::Started { agent_session_id: "a".into(), model: None };
    let error = || SessionEvent::Error { message: "Codex refused thread/start: no".into() };
    let ended = |stop, message: Option<&str>| SessionEvent::TurnEnded { stop, message: message.map(str::to_string) };
    let failed = |m: &str| Progress::Failed(Some(m.into()));
    assert_eq!(progress_in(&[brief(), opened()], true), Progress::Taken);
    assert_eq!(progress_in(&[opened(), brief(), ended(TurnStop::Failed, None)], false), Progress::Taken);
    // Codex and Cursor take the brief before they have a session, and Claude opens one only then.
    assert_eq!(progress_in(&[brief()], true), Progress::Waiting);
    assert_eq!(progress_in(&[opened()], true), Progress::Waiting);
    assert_eq!(progress_in(&[brief(), error(), ended(TurnStop::Failed, Some("no"))], true), failed("Codex refused thread/start: no"));
    assert_eq!(progress_in(&[brief(), ended(TurnStop::Failed, Some("no"))], true), failed("no"));
    assert_eq!(progress_in(&[SessionEvent::AuthRequired { hint: "Sign in".into() }], true), failed("Sign in"));
    assert_eq!(progress_in(&[brief(), SessionEvent::Exited { code: Some(1), requested: false }], true), Progress::Failed(None));
    assert_eq!(progress_in(&[brief()], false), Progress::Failed(None));
    // A note about the launch is not why the CLI ended.
    let note = SessionEvent::LaunchNotice { message: "No session tools".into() };
    assert_eq!(progress_in(&[note, brief(), SessionEvent::Exited { code: Some(1), requested: false }], true), Progress::Failed(None));
}

#[test]
fn a_named_model_and_effort_must_be_in_the_clis_list() {
    let option = |id: &str, efforts: &[&str], is_default| ModelOption {
        id: id.into(),
        label: id.to_uppercase(),
        group: None,
        efforts: efforts.iter().map(|e| e.to_string()).collect(),
        effort_kind: super::super::choice::EffortKind::Effort,
        is_default,
        default_effort: None,
    };
    let models = [option("opus", &["low", "high"], true), option("haiku", &[], false)];
    let check = |model: Option<&str>, effort: Option<&str>, models: &[ModelOption]| {
        let asked = StartSessionParams { model: model.map(Into::into), effort: effort.map(Into::into), ..params("T") };
        let request = settled(&asked, AgentKind::Claude, &SessionDefaults::default(), place()).unwrap();
        check_choice(&asked, &request, models)
    };
    assert_eq!(check(Some("opus"), Some("high"), &models), Ok(true));
    assert_eq!(check(None, Some("low"), &models), Ok(true), "the default model takes it");
    let err = check(Some("opus-99"), None, &models).unwrap_err();
    assert!(err.contains("opus, haiku"), "{}", err);
    assert!(check(Some("opus"), Some("max"), &models).unwrap_err().contains("low, high"));
    assert!(check(Some("haiku"), Some("low"), &models).unwrap_err().contains("cannot be set"));
    assert_eq!(check(None, Some("low"), &models[1..]), Ok(false), "no default to check it against");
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
async fn the_endpoint_serves_sixteen_tools_and_none_can_approve() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("agent-sessions").join("mcp");
    let (host, book) = book();
    let tools = SessionTools::default();
    let access = tools.access(Arc::clone(&book), &root, ASKER).await.unwrap();
    let session = open_mcp(&access.url, &access.token).await;

    let (_, _, listed) = post(&access.url, &access.token, session.as_deref(), json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).await;
    assert_eq!(listed.matches("\"inputSchema\"").count(), 16, "{}", listed);
    assert!(listed.contains("start_session") && listed.contains("list_session_requests") && listed.contains("move_session"));
    assert!(listed.contains("\"list_orchestrators\"") && listed.contains("\"message_orchestrator\"") && listed.contains("\"set_waiting\""));

    let call = json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"start_session","arguments":{
        "title":"Fix the cart","prompt":"Fix it","reason":"Unrelated"}}});
    let (_, _, asked) = post(&access.url, &access.token, session.as_deref(), call).await;
    assert!(asked.contains("NOT started"), "{}", asked);
    assert_eq!(book.list(ASKER).await.unwrap().len(), 1, "it asked as the token's session");
    assert!(host.started.lock().unwrap().is_empty());

    let call = json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"move_session","arguments":{
        "project":"site","reason":"It is about the site"}}});
    let (_, _, asked) = post(&access.url, &access.token, session.as_deref(), call).await;
    assert!(asked.contains("NOT moved"), "{}", asked);

    assert!(listed.contains("\"list_work_types\"") && listed.contains("\"request_work_type\""));
    let call = json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"request_work_type","arguments":{
        "work_type":"bug-fix","reason":"It is a bug"}}});
    let (_, _, asked) = post(&access.url, &access.token, session.as_deref(), call).await;
    assert!(asked.contains("NOT changed"), "{}", asked);

    let (status, _, _) = post(&access.url, "wrong", session.as_deref(), json!({})).await;
    assert_eq!(status, 401);
    let (url, token) = (access.url.clone(), access.token.clone());
    drop(access);
    let (status, _, _) = post(&url, &token, session.as_deref(), json!({"jsonrpc":"2.0","id":4,"method":"tools/list"})).await;
    assert_eq!(status, 401, "the token goes with the launch");
}

#[tokio::test]
async fn an_orchestrator_message_is_sent_as_the_tokens_session_whatever_the_arguments_say() {
    let dir = tempfile::tempdir().unwrap();
    let (host, book) = book();
    let tools = SessionTools::default();
    let access = tools.access(book, &dir.path().join("agent-sessions").join("mcp"), ASKER).await.unwrap();
    let session = open_mcp(&access.url, &access.token).await;
    let call = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"list_orchestrators","arguments":{"session_id":"other"}}});
    let (_, _, listed) = post(&access.url, &access.token, session.as_deref(), call).await;
    assert!(listed.contains("the orchestrators"), "{}", listed);
    let call = json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"message_orchestrator","arguments":{
        "orchestrator_id":"o1","text":"Run the tests","client_id":"c1","session_id":"other","project":"other"}}});
    let (_, _, sent) = post(&access.url, &access.token, session.as_deref(), call).await;
    assert!(sent.contains("Queued"), "{}", sent);
    assert_eq!(*host.listed_for.lock().unwrap(), [ASKER]);
    let messaged = host.messaged.lock().unwrap();
    assert_eq!(messaged.len(), 1);
    assert_eq!((messaged[0].0.as_str(), messaged[0].1.orchestrator_id.as_str()), (ASKER, "o1"));
    drop(messaged);
    let call = json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"set_waiting","arguments":{
        "on":"user","reason":"Pick a colour","session_id":"other"}}});
    let (_, _, set) = post(&access.url, &access.token, session.as_deref(), call).await;
    assert!(set.contains("waits for the user"), "{}", set);
    assert_eq!(host.events.lock().unwrap().keys().collect::<Vec<_>>(), [ASKER]);
}

#[tokio::test]
async fn read_task_reads_the_tokens_session_and_no_task_the_agent_names() {
    let dir = tempfile::tempdir().unwrap();
    let (host, book) = book();
    let tools = SessionTools::default();
    let access = tools.access(Arc::clone(&book), &dir.path().join("agent-sessions").join("mcp"), ASKER).await.unwrap();
    let session = open_mcp(&access.url, &access.token).await;
    let call = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"read_task","arguments":{
        "task_id":"t2","session_id":"other"}}});
    let (_, _, read) = post(&access.url, &access.token, session.as_deref(), call).await;
    assert!(read.contains("the task"), "{}", read);
    assert_eq!(*host.read_tasks.lock().unwrap(), [ASKER]);
    assert!(host.events.lock().unwrap().is_empty(), "it asks the user nothing");

    for _ in 1..MAX_TASK_READS {
        book.read_task(ASKER).await.unwrap();
    }
    assert!(book.read_task(ASKER).await.unwrap_err().contains("60 times"));
    assert!(book.read_task("other").await.is_ok(), "each session has its own limit");
}

#[tokio::test]
async fn the_queue_tools_act_as_the_tokens_session() {
    use crate::agent_sessions::queues::RunResult;
    let dir = tempfile::tempdir().unwrap();
    let (host, book) = book();
    let tools = SessionTools::default();
    let access = tools.access(book, &dir.path().join("agent-sessions").join("mcp"), ASKER).await.unwrap();
    let session = open_mcp(&access.url, &access.token).await;
    for (name, arguments) in [
        ("list_queues", json!({ "session_id": "other" })),
        ("request_turn", json!({ "queue": "Builds", "title": "Check", "commands": "make check", "session_id": "other" })),
        ("finish_turn", json!({ "result": "failed" })),
    ] {
        let call = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":name,"arguments":arguments}});
        let (_, _, answer) = post(&access.url, &access.token, session.as_deref(), call).await;
        assert!(answer.contains("the queues"), "{}: {}", name, answer);
    }
    let request = RequestTurnParams { queue: "Builds".into(), title: "Check".into(), commands: "make check".into() };
    let calls = [QueueCall::List, QueueCall::Request(request), QueueCall::Finish(FinishTurnParams { result: RunResult::Failed, note: None })];
    assert_eq!(*host.queued.lock().unwrap(), calls.map(|call| (ASKER.to_string(), call)));
}

fn waiting(on: WaitingOn, orchestrator_id: Option<&str>, reason: &str) -> SetWaitingParams {
    SetWaitingParams { on, orchestrator_id: orchestrator_id.map(str::to_string), reason: reason.into() }
}

#[tokio::test]
async fn an_agent_says_what_its_session_waits_for() {
    let (host, book) = book();
    book.set_waiting(ASKER, waiting(WaitingOn::User, None, " Pick a colour ")).await.unwrap();
    assert!(book.set_waiting(ASKER, waiting(WaitingOn::Orchestrator, Some("o1"), "Second in the queue")).await.unwrap().contains("Test Manager"));
    let recorded = host.events.lock().unwrap().get(ASKER).cloned().unwrap();
    assert_eq!(
        recorded,
        [
            SessionEvent::WaitChanged { wait: SessionWait::User { reason: "Pick a colour".into() } },
            SessionEvent::WaitChanged {
                wait: SessionWait::Orchestrator {
                    orchestrator_id: "o1".into(),
                    name: "Test Manager".into(),
                    since: "t1".into(),
                    reason: Some("Second in the queue".into()),
                }
            },
        ]
    );
}

#[tokio::test]
async fn a_wait_that_is_wrong_or_hides_text_is_refused_and_not_recorded() {
    let (host, book) = book();
    let long = "x".repeat(REASON_CHARS + 1);
    for (params, why) in [
        (waiting(WaitingOn::User, Some("o1"), "r"), "only when"),
        (waiting(WaitingOn::Orchestrator, None, "r"), "orchestrator_id"),
        (waiting(WaitingOn::Orchestrator, Some("o2"), "r"), "Send one"),
        (waiting(WaitingOn::User, None, ""), "`reason`"),
        (waiting(WaitingOn::User, None, "a\nb"), "`reason`"),
        (waiting(WaitingOn::User, None, "a\u{202E}b"), "`reason`"),
        (waiting(WaitingOn::User, None, "\u{2800}"), "`reason`"),
        (waiting(WaitingOn::User, None, &long), "80 characters"),
    ] {
        let refusal = book.set_waiting(ASKER, params.clone()).await.unwrap_err();
        assert!(refusal.contains(why), "{:?}: {}", params, refusal);
    }
    assert!(host.events.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_session_can_change_its_wait_only_so_often() {
    let (host, book) = book();
    let ask = || book.set_waiting(ASKER, waiting(WaitingOn::User, None, "Pick a colour"));
    for _ in 0..MAX_WAIT_CHANGES {
        ask().await.unwrap();
    }
    assert!(ask().await.unwrap_err().contains("30 times"));
    assert_eq!(host.events.lock().unwrap()[ASKER].len(), MAX_WAIT_CHANGES, "a refused change is not recorded");
    let now = Instant::now();
    assert!(book.count_wait_change("other", now).is_ok(), "each session has its own limit");
    assert!(book.count_wait_change(ASKER, now + WAIT_WINDOW).is_ok(), "old changes stop counting");
}

#[tokio::test]
async fn the_dev_server_tools_act_as_the_tokens_session() {
    let dir = tempfile::tempdir().unwrap();
    let (host, book) = book();
    let tools = SessionTools::default();
    let access = tools.access(book, &dir.path().join("agent-sessions").join("mcp"), ASKER).await.unwrap();
    let session = open_mcp(&access.url, &access.token).await;
    for (name, arguments) in [
        ("list_dev_servers", json!({"session_id":"other"})),
        ("start_dev_server", json!({"server":"web","checkout":"main","reason":"R","session_id":"other"})),
        ("start_dev_server", json!({"server":"web","reason":"R"})),
        ("stop_dev_server", json!({"server":"web"})),
        ("read_dev_server_log", json!({"server":"web","lines":5})),
    ] {
        let call = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":name,"arguments":arguments}});
        let (_, _, answer) = post(&access.url, &access.token, session.as_deref(), call).await;
        assert!(answer.contains("the servers"), "{name}: {answer}");
    }
    use super::super::server_tools::ServerCheckout;
    let start = |checkout| ServerCall::Start(StartServerParams { server: "web".into(), checkout, reason: "R".into() });
    let expected = [
        ServerCall::List,
        start(ServerCheckout::Main),
        start(ServerCheckout::Session),
        ServerCall::Stop(ServerParams { server: "web".into() }),
        ServerCall::Log(ServerLogParams { server: "web".into(), lines: Some(5) }),
    ]
    .map(|call| (ASKER.to_string(), call));
    assert_eq!(*host.served.lock().unwrap(), expected);
}

#[tokio::test]
async fn a_server_start_waits_for_the_user_and_only_what_was_shown_can_be_approved() {
    let (host, book) = book();
    *host.servers_ask.lock().unwrap() = true;
    let ask = |server: &str, reason: &str| {
        book.dev_servers(ASKER, ServerCall::Start(StartServerParams { server: server.into(), checkout: Default::default(), reason: reason.into() }))
    };
    let events = || host.events.lock().unwrap().get(ASKER).cloned().unwrap_or_default();
    assert!(ask("web", "").await.is_err(), "a reason is needed");
    assert!(ask("web", "To check the page").await.unwrap().contains("NOT started"));
    assert!(ask("web", "Again").await.unwrap().contains("NOT started"));
    let shown = server_tools::open_starts(&events()).into_iter().cloned().collect::<Vec<_>>();
    assert_eq!(shown.len(), 1, "a repeat returns the open request");
    assert_eq!(open_request_ids(&events()), [shown[0].request_id.clone()]);

    let forged = ServerStartRequest { command: "npm test".into(), ..shown[0].clone() };
    assert!(book.claim_server_start(ASKER, &forged).await.err().unwrap().contains("changed"));
    let claim = book.claim_server_start(ASKER, &shown[0]).await.unwrap();
    assert!(book.claim_server_start(ASKER, &shown[0]).await.err().unwrap().contains("being answered"));
    book.close_server_start(ASKER, &shown[0], false).await.unwrap();
    drop(claim);
    assert!(book.claim_server_start(ASKER, &shown[0]).await.err().unwrap().contains("closed already"));
    assert!(ask("web", "Please").await.unwrap_err().contains("declined"));

    for server in ["a", "b", "c"] {
        ask(server, "R").await.unwrap();
    }
    assert!(ask("d", "R").await.unwrap_err().contains("already wait"));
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

// ── Proposed moves ───────────────────────────────────────────────────────

fn to(project: &str) -> MoveSessionParams {
    MoveSessionParams { project: project.into(), reason: "The task is about it".into() }
}

#[tokio::test]
async fn a_session_has_one_proposed_move_open_and_a_declined_one_is_not_repeated() {
    let (host, book) = book();
    let asked = book.ask_move(ASKER, to("site")).await.unwrap();
    assert_eq!(book.ask_move(ASKER, to("site")).await.unwrap(), asked, "a retried call");
    assert!(book.ask_move(ASKER, to("docs")).await.unwrap_err().contains("already waits"));
    assert_eq!(open_request_ids(&host.events.lock().unwrap()[ASKER]), vec![asked.request_id.clone()]);

    let claim = book.claim_move(ASKER, &asked).await.unwrap();
    assert!(book.claim_move(ASKER, &asked).await.is_err(), "a second click");
    book.decline_move(ASKER, &asked).await.unwrap();
    drop(claim);
    assert!(book.claim_move(ASKER, &asked).await.is_err(), "it is closed");
    assert!(book.ask_move(ASKER, to("site")).await.unwrap_err().contains("declined"));
    assert!(book.ask_move(ASKER, to("docs")).await.is_ok());
}

#[tokio::test]
async fn only_the_move_the_card_showed_can_be_answered() {
    let (_, book) = book();
    let asked = book.ask_move(ASKER, to("site")).await.unwrap();
    let shown = MoveRequest { folder: "/work/other".into(), ..asked.clone() };
    assert!(book.claim_move(ASKER, &shown).await.err().unwrap().contains("changed"));
    assert!(book.claim_move("another-session", &asked).await.is_err());
    assert!(book.claim_move(ASKER, &asked).await.is_ok());
}

#[tokio::test]
async fn a_move_reason_that_hides_text_is_refused() {
    let (_, book) = book();
    for reason in ["two\nlines", "a\u{202E}b", "a\u{3164}b", ""] {
        let params = MoveSessionParams { reason: reason.into(), ..to("site") };
        assert!(book.ask_move(ASKER, params).await.is_err(), "{:?}", reason);
    }
}

// ── Requested work types ─────────────────────────────────────────────────

fn change_to(work_type: &str) -> WorkTypeParams {
    WorkTypeParams { work_type: work_type.into(), reason: "The question became a bug".into() }
}

#[tokio::test]
async fn a_session_has_one_work_type_request_open_and_a_declined_one_is_not_repeated() {
    let (_, book) = book();
    let asked = book.ask_work_type(ASKER, change_to("bug-fix")).await.unwrap();
    assert_eq!(book.ask_work_type(ASKER, change_to("bug-fix")).await.unwrap(), asked, "a retried call");
    assert!(book.ask_work_type(ASKER, change_to("explore")).await.unwrap_err().contains("already waits"));

    let claim = book.claim_work_type(ASKER, &asked).await.unwrap();
    assert!(book.claim_work_type(ASKER, &asked).await.is_err(), "a second click");
    book.decline_work_type(ASKER, &asked).await.unwrap();
    drop(claim);
    assert!(book.claim_work_type(ASKER, &asked).await.is_err(), "it is closed");
    assert!(book.ask_work_type(ASKER, change_to("bug-fix")).await.unwrap_err().contains("declined"));
    assert!(book.ask_work_type(ASKER, change_to("explore")).await.is_ok());
}

#[tokio::test]
async fn only_the_work_type_the_card_showed_can_be_answered() {
    let (_, book) = book();
    let asked = book.ask_work_type(ASKER, change_to("bug-fix")).await.unwrap();
    let shown = WorkTypeRequest { work_type: "small-task".into(), ..asked.clone() };
    assert!(book.claim_work_type(ASKER, &shown).await.err().unwrap().contains("changed"));
    assert!(book.claim_work_type("another-session", &asked).await.is_err());
    assert!(book.claim_work_type(ASKER, &asked).await.is_ok());
}

#[tokio::test]
async fn a_work_type_reason_that_hides_text_is_refused() {
    let (_, book) = book();
    for reason in ["two\nlines", "a\u{202E}b", "a\u{3164}b", ""] {
        let params = WorkTypeParams { reason: reason.into(), ..change_to("bug-fix") };
        assert!(book.ask_work_type(ASKER, params).await.is_err(), "{:?}", reason);
    }
}
