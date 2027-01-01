use super::*;
use std::collections::BTreeSet;

/// Sessions the test moves by hand.
#[derive(Default)]
struct FakeHost {
    off: Mutex<bool>,
    settings_damaged: Mutex<bool>,
    sessions: Mutex<HashMap<String, Holder>>,
    unreadable: Mutex<HashSet<String>>,
}

impl QueueHost for Arc<FakeHost> {
    fn enabled(&self) -> Result<bool, String> {
        if *self.settings_damaged.lock().unwrap() {
            return Err("damaged".into());
        }
        Ok(!*self.off.lock().unwrap())
    }

    fn session(&self, id: &str) -> Result<Option<Holder>, String> {
        if self.unreadable.lock().unwrap().contains(id) {
            return Err(format!("The session record {} is damaged", id));
        }
        Ok(self.sessions.lock().unwrap().get(id).cloned())
    }

    fn covered(&self, scope: &Scope) -> Result<Vec<ScopeProject>, String> {
        let Scope::Many { projects, .. } = scope else { return Err("Group 'hidden-group' could not be read".into()) };
        Ok(projects.iter().map(|key| ScopeProject { key: key.clone(), name: key.to_uppercase(), repositories: vec![] }).collect())
    }
}

fn ids(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|id| id.to_string()).collect()
}

/// A desk over a file of its own, and a clock the test moves.
struct Office {
    dir: tempfile::TempDir,
    host: Arc<FakeHost>,
    desk: Desk<Arc<FakeHost>>,
    now: Instant,
}

impl Office {
    /// With `queues`, whose ids are their names, and the gate open.
    fn with(queues: &[QueueSettings]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let host = Arc::new(FakeHost::default());
        let desk = Desk::new(QueueStore::at(dir.path().join("queues.json")), Arc::clone(&host));
        desk.set_gate(Gate::Open);
        let office = Self { dir, host, desk, now: Instant::now() };
        office
            .desk
            .change(office.now, |file| {
                for queue in queues {
                    file.create(queue.name.clone(), queue.clone())?;
                }
                Ok(((), HashMap::new()))
            })
            .unwrap();
        office
    }

    /// The same file and sessions after Automatic restarted, with the gate
    /// as it is at first.
    fn restarted(self) -> Self {
        let desk = Desk::new(QueueStore::at(self.dir.path().join("queues.json")), Arc::clone(&self.host));
        Self { desk, ..self }
    }

    /// Add session `id` of `project`, in a turn.
    fn session(&self, id: &str, project: &str) {
        let work = OpenWork { state: SessionActivity::Working, turn_active: true, retry_pending: false, tasks: ids(&[]), subagents: ids(&[]) };
        let holder = Holder {
            title: Some(format!("Session {}", id)),
            project: project.into(),
            project_name: project.to_uppercase(),
            agent: AgentKind::Claude,
            paused: false,
            on_hold: false,
            returning: false,
            work: Some(work),
        };
        self.host.sessions.lock().unwrap().insert(id.into(), holder);
    }

    fn change(&self, id: &str, change: impl FnOnce(&mut Holder)) {
        change(self.host.sessions.lock().unwrap().get_mut(id).unwrap());
    }

    fn work(&self, id: &str, change: impl FnOnce(&mut OpenWork)) {
        self.change(id, |holder| change(holder.work.as_mut().unwrap()));
    }

    fn start_turn(&self, id: &str) {
        self.work(id, |w| (w.turn_active, w.state) = (true, SessionActivity::Working));
        self.desk.note(id, Signal::TurnStarted, self.now);
    }

    fn end_turn(&self, id: &str) {
        self.work(id, |w| (w.turn_active, w.state) = (false, SessionActivity::Waiting));
        self.desk.note(id, Signal::TurnEnded, self.now);
    }

    fn exit(&self, id: &str, requested: bool) {
        self.change(id, |holder| holder.work = None);
        self.desk.note(id, Signal::Exited { requested }, self.now);
    }

    fn ask(&self, id: &str, queue: &str) -> Result<String, String> {
        let params = RequestTurnParams { queue: queue.into(), title: format!("Title {}", id), commands: format!("cmd-{}", id) };
        self.desk.request(id, &params, self.now).map(|(text, _)| text)
    }

    /// Ask for a turn that is not free, and end the asker's turn.
    fn wait(&self, id: &str, queue: &str) {
        let text = self.ask(id, queue).unwrap();
        assert!(text.contains("do NOT have a turn"), "{}: {}", id, text);
        self.end_turn(id);
    }

    fn finish(&self, id: &str) -> (String, Pass) {
        let params = FinishTurnParams { result: crate::agent_sessions::queues::RunResult::Passed, note: None };
        self.desk.finish(id, &params, self.now).unwrap()
    }

    fn look(&self) -> Pass {
        self.desk.look(self.now).unwrap()
    }

    fn pass_time(&mut self, time: Duration) {
        self.now += time;
    }

    fn file(&self) -> QueuesFile {
        self.desk.store.read().unwrap()
    }

    fn running(&self) -> Vec<String> {
        self.file().requests.iter().filter(|r| r.runs()).map(|r| r.session_id.clone()).collect()
    }

    fn waiting(&self) -> Vec<String> {
        self.file().waiting().map(|r| r.session_id.clone()).collect()
    }
}

fn plain(name: &str) -> QueueSettings {
    QueueSettings { name: name.into(), use_for: "Runs".into(), scope: None, max_running: 1, heavy: false, alone: false }
}

fn heavy(name: &str) -> QueueSettings {
    QueueSettings { heavy: true, max_running: 3, ..plain(name) }
}

fn alone(name: &str) -> QueueSettings {
    QueueSettings { heavy: true, alone: true, ..plain(name) }
}

/// A queue whose projects cannot be read.
fn unreadable(name: &str) -> QueueSettings {
    QueueSettings { scope: Some(Scope::Group { name: "hidden-group".into() }), ..plain(name) }
}

fn told(pass: &Pass) -> Vec<&str> {
    pass.turns.iter().map(|t| t.session_id.as_str()).collect()
}

#[test]
fn two_queues_take_turns_and_never_pass_this_computers_limit() {
    let office = Office::with(&[heavy("tests"), heavy("builds")]);
    for id in ["a", "b", "c", "d"] {
        office.session(id, "shop");
    }
    assert!(office.ask("a", "tests").unwrap().contains("Start now"));
    assert!(office.ask("b", "builds").unwrap().contains("Start now"));
    office.wait("c", "tests");
    office.wait("d", "builds");
    assert!(office.look().turns.is_empty());
    let (_, pass) = office.finish("a");
    assert_eq!(told(&pass), ["c"]);
    assert_eq!(pass.turns[0].origin, PromptOrigin::Queue);
    assert_eq!(office.running(), ["b", "c"]);
    assert_eq!(told(&office.finish("b").1), ["d"]);
    assert_eq!(office.running().len(), 2);
}

#[test]
fn a_run_alone_has_the_computer_to_itself() {
    let office = Office::with(&[heavy("tests"), alone("timing")]);
    for id in ["a", "b", "c"] {
        office.session(id, "shop");
    }
    office.ask("a", "tests").unwrap();
    office.wait("b", "timing");
    office.wait("c", "tests");
    assert_eq!(office.running(), ["a"], "the later run waits behind it, though the limit has room");
    assert_eq!(told(&office.finish("a").1), ["b"]);
    assert_eq!(office.running(), ["b"]);
    assert_eq!(told(&office.finish("b").1), ["c"]);
}

#[test]
fn a_busy_session_gets_its_turn_once_its_own_turn_ends() {
    let office = Office::with(&[plain("q")]);
    for id in ["a", "b", "c"] {
        office.session(id, "shop");
    }
    office.ask("a", "q").unwrap();
    office.ask("b", "q").unwrap();
    office.wait("c", "q");
    assert_eq!(told(&office.finish("a").1), ["c"], "b is in a turn, so c goes");
    assert_eq!(office.waiting(), ["b"], "and b keeps its place");
    office.finish("c");
    office.end_turn("b");
    assert_eq!(told(&office.look()), ["b"]);
}

#[test]
fn a_turn_that_ends_without_a_report_frees_its_slot() {
    let mut office = Office::with(&[plain("q")]);
    office.session("a", "shop");
    office.session("b", "shop");
    office.ask("a", "q").unwrap();
    office.wait("b", "q");
    office.end_turn("a");
    assert!(office.look().turns.is_empty(), "another turn may start yet");
    office.pass_time(GRACE);
    assert_eq!(told(&office.look()), ["b"]);
}

#[test]
fn a_turn_end_counts_only_after_the_agent_took_the_message() {
    let mut office = Office::with(&[plain("q")]);
    office.session("a", "shop");
    office.session("b", "shop");
    office.ask("a", "q").unwrap();
    office.wait("b", "q");
    office.finish("a");
    // The user's own message got there first.
    office.start_turn("b");
    office.end_turn("b");
    office.pass_time(GRACE);
    office.look();
    assert_eq!(office.running(), ["b"]);
    office.desk.note("b", Signal::Taken, office.now);
    office.start_turn("b");
    office.end_turn("b");
    office.pass_time(GRACE);
    office.look();
    assert!(office.running().is_empty());
}

#[test]
fn a_background_run_keeps_its_slot_for_longer_than_ten_minutes() {
    let mut office = Office::with(&[plain("q")]);
    office.session("a", "shop");
    office.work("a", |w| w.tasks = ids(&["server"]));
    office.ask("a", "q").unwrap();
    office.work("a", |w| w.tasks = ids(&["server", "tests"]));
    office.end_turn("a");
    office.pass_time(Duration::from_secs(45 * 60));
    office.look();
    assert_eq!(office.running(), ["a"]);
    office.work("a", |w| w.tasks = ids(&["server"]));
    assert_eq!(office.desk.note("a", Signal::WorkEnded, office.now), [GRACE]);
    office.look();
    assert_eq!(office.running(), ["a"], "the agent may start a turn on the result");
    office.pass_time(GRACE);
    office.look();
    assert!(office.running().is_empty(), "the server was there before");
}

#[test]
fn a_new_subagent_and_a_waiting_retry_keep_the_slot() {
    let mut office = Office::with(&[plain("q")]);
    office.session("a", "shop");
    office.ask("a", "q").unwrap();
    office.end_turn("a");
    office.work("a", |w| w.subagents = ids(&["runner"]));
    office.pass_time(GRACE);
    office.look();
    assert_eq!(office.running(), ["a"]);
    office.work("a", |w| (w.subagents, w.retry_pending) = (ids(&[]), true));
    office.look();
    assert_eq!(office.running(), ["a"]);
    office.work("a", |w| w.retry_pending = false);
    office.desk.note("a", Signal::WorkEnded, office.now);
    office.pass_time(GRACE);
    office.look();
    assert!(office.running().is_empty());
}

#[test]
fn a_session_that_ends_frees_its_slot_and_loses_its_request() {
    let office = Office::with(&[plain("q")]);
    for id in ["a", "b", "c"] {
        office.session(id, "shop");
    }
    office.ask("a", "q").unwrap();
    office.wait("b", "q");
    office.wait("c", "q");
    office.exit("b", true);
    office.exit("a", false);
    assert_eq!(told(&office.look()), ["c"]);
    assert!(office.waiting().is_empty());
}

#[test]
fn an_agent_that_ended_by_itself_keeps_its_place_for_a_moment() {
    let mut office = Office::with(&[plain("q")]);
    for id in ["a", "b", "c"] {
        office.session(id, "shop");
    }
    office.ask("a", "q").unwrap();
    office.wait("b", "q");
    office.wait("c", "q");
    office.exit("b", false);
    office.exit("c", false);
    office.look();
    assert_eq!(office.waiting(), ["b", "c"]);
    office.session("c", "shop");
    office.pass_time(COMES_BACK);
    office.look();
    assert_eq!(office.waiting(), ["c"], "only c came back");
}

#[test]
fn an_archived_or_deleted_session_loses_its_request() {
    let office = Office::with(&[plain("q")]);
    office.session("a", "shop");
    office.session("b", "shop");
    office.ask("a", "q").unwrap();
    office.wait("b", "q");
    office.host.sessions.lock().unwrap().clear();
    office.look();
    assert!(office.file().requests.is_empty());
}

#[test]
fn a_session_that_cannot_be_read_keeps_what_it_has() {
    let office = Office::with(&[plain("q")]);
    office.session("a", "shop");
    office.session("b", "shop");
    office.ask("a", "q").unwrap();
    office.wait("b", "q");
    office.host.unreadable.lock().unwrap().extend(["a".to_string(), "b".to_string()]);
    office.look();
    assert_eq!((office.running(), office.waiting()), (vec!["a".to_string()], vec!["b".to_string()]));
}

#[test]
fn waiting_requests_survive_a_restart_and_wait_for_the_gate() {
    let office = Office::with(&[plain("q")]);
    office.session("a", "shop");
    office.session("b", "shop");
    office.session("c", "shop");
    office.ask("a", "q").unwrap();
    office.wait("b", "q");
    office.wait("c", "q");
    office.change("b", |holder| holder.work = None);
    let office = office.restarted();
    office.desk.set_gate(Gate::Resuming);
    assert!(office.look().turns.is_empty(), "no turn before the sessions are back");
    assert!(office.running().is_empty(), "the run was cut off");
    assert_eq!(office.waiting(), ["b", "c"]);
    let (overview, _) = office.desk.overview(office.now).unwrap();
    assert_eq!(overview.queues[0].waiting[0].reason.as_deref(), Some(WaitReason::Starting.to_string().as_str()));
    office.desk.set_gate(Gate::Open);
    assert_eq!(told(&office.look()), ["c"]);
    assert_eq!(office.waiting(), ["b"], "one that did not come back stays");
    let row = office.desk.overview(office.now).unwrap().0.queues[0].waiting[0].clone();
    assert!(row.blocked && row.reason.unwrap().contains("not running"));
}

#[test]
fn no_turn_starts_while_agent_sessions_are_off() {
    let office = Office::with(&[plain("q")]);
    office.session("a", "shop");
    *office.host.off.lock().unwrap() = true;
    assert!(office.ask("a", "q").unwrap().contains("turned off"));
    office.end_turn("a");
    assert!(office.look().turns.is_empty());
    *office.host.off.lock().unwrap() = false;
    assert_eq!(told(&office.look()), ["a"]);
}

#[test]
fn a_failed_turn_message_returns_the_slot_and_is_not_sent_again_at_once() {
    let mut office = Office::with(&[plain("q")]);
    for id in ["a", "b", "c"] {
        office.session(id, "shop");
    }
    office.ask("a", "q").unwrap();
    office.wait("b", "q");
    office.wait("c", "q");
    let turn = office.finish("a").1.turns.remove(0);
    assert_eq!(turn.session_id, "b");
    let pass = office.desk.give_back("b", turn.grant, true, office.now).unwrap();
    assert_eq!(told(&pass), ["c"], "the next one goes meanwhile");
    assert!(pass.again.contains(&AFTER_FAILED_MESSAGE));
    assert_eq!(office.waiting(), ["b"]);
    assert!(office.finish("c").1.turns.is_empty());
    office.pass_time(AFTER_FAILED_MESSAGE);
    assert_eq!(told(&office.look()), ["b"]);
}

#[test]
fn a_turn_the_agent_has_is_not_given_back() {
    let office = Office::with(&[plain("q")]);
    office.session("a", "shop");
    office.session("b", "shop");
    office.ask("a", "q").unwrap();
    office.wait("b", "q");
    let turn = office.finish("a").1.turns.remove(0);
    office.desk.give_back("b", turn.grant + 1, true, office.now).unwrap();
    assert_eq!(office.running(), ["b"], "another grant");
    office.desk.note("b", Signal::Taken, office.now);
    office.desk.give_back("b", turn.grant, true, office.now).unwrap();
    assert_eq!(office.running(), ["b"]);
}

#[test]
fn a_session_has_one_request() {
    let office = Office::with(&[plain("q"), plain("other")]);
    for id in ["a", "b", "c", "d"] {
        office.session(id, "shop");
    }
    office.ask("a", "q").unwrap();
    office.ask("d", "other").unwrap();
    office.wait("b", "q");
    office.wait("c", "q");
    let edit = RequestTurnParams { queue: "Q".into(), title: "New title".into(), commands: "new".into() };
    let (text, _) = office.desk.request("b", &edit, office.now).unwrap();
    assert!(text.contains("number 1"), "a repeat keeps its place: {}", text);
    assert_eq!(office.file().request("b").unwrap().title, "New title");
    assert!(office.ask("b", "other").unwrap().contains("number 1 in \"other\""));
    assert_eq!(office.waiting(), ["c", "b"], "another queue puts it at the end");
    assert!(office.ask("a", "other").unwrap_err().contains("finish_turn"), "a run ends first");
}

#[test]
fn finish_without_a_slot_leaves_the_queue() {
    let office = Office::with(&[plain("q")]);
    office.session("a", "shop");
    office.session("b", "shop");
    office.ask("a", "q").unwrap();
    office.wait("b", "q");
    assert!(office.finish("b").0.contains("left the queue"));
    assert!(office.waiting().is_empty());
    assert!(office.finish("b").0.contains("nothing to finish"));
    assert_eq!(office.running(), ["a"]);
}

#[test]
fn another_projects_queues_and_runs_are_hidden() {
    let only_shop = QueueSettings { scope: Some(Scope::Many { projects: vec!["shop".into()], groups: vec![] }), ..plain("secret") };
    let office = Office::with(&[plain("q"), only_shop]);
    office.session("a", "shop");
    office.session("b", "garden");
    office.ask("a", "q").unwrap();
    let text = office.desk.list("b", office.now).unwrap();
    assert!(text.contains("A run in another project"));
    for hidden in ["Title a", "cmd-a", "Session a", "shop", "SHOP", "secret"] {
        assert!(!text.contains(hidden), "{}: {}", hidden, text);
    }
    assert!(office.ask("b", "secret").is_err());
    let own = office.desk.list("a", office.now).unwrap();
    assert!(own.contains("Title a") && own.contains("by this session") && own.contains("secret"));
}

#[test]
fn a_session_that_moved_to_a_project_outside_the_queue_is_told() {
    let only_shop = QueueSettings { scope: Some(Scope::Many { projects: vec!["shop".into()], groups: vec![] }), ..plain("q") };
    let office = Office::with(&[only_shop]);
    office.session("a", "shop");
    office.session("b", "shop");
    office.ask("a", "q").unwrap();
    office.wait("b", "q");
    office.change("b", |holder| holder.project = "garden".into());
    let pass = office.look();
    assert!(office.waiting().is_empty());
    assert!(pass.notices[0].0 == "b" && pass.notices[0].1.contains("no longer covers"));
    assert!(office.look().notices.is_empty(), "told once");
}

#[test]
fn sessions_that_waited_in_a_deleted_queue_are_told_once_they_are_free() {
    let office = Office::with(&[plain("q")]);
    for id in ["a", "b", "c"] {
        office.session(id, "shop");
    }
    office.ask("a", "q").unwrap();
    office.wait("b", "q");
    office.ask("c", "q").unwrap();
    let (_, pass) = office.desk.delete("q", office.now).unwrap();
    let to: Vec<&str> = pass.notices.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(to, ["b"], "c is in a turn");
    assert_eq!(office.running(), ["a"], "a run goes on");
    office.end_turn("c");
    assert_eq!(office.look().notices[0].0, "c");
}

#[test]
fn the_user_removes_a_waiting_session_and_frees_a_running_one() {
    let office = Office::with(&[plain("q")]);
    for id in ["a", "b", "c"] {
        office.session(id, "shop");
    }
    office.ask("a", "q").unwrap();
    office.wait("b", "q");
    office.wait("c", "q");
    assert!(office.desk.remove_request("a", office.now).is_err());
    assert!(office.desk.free_slot("b", office.now).is_err());
    office.desk.remove_request("b", office.now).unwrap();
    assert_eq!(told(&office.desk.free_slot("a", office.now).unwrap().1), ["c"]);
}

#[test]
fn calls_are_limited_by_the_hour_but_a_finish_is_not() {
    let mut office = Office::with(&[plain("q")]);
    office.session("a", "shop");
    office.ask("a", "q").unwrap();
    for _ in 1..CALLS_PER_HOUR {
        office.desk.list("a", office.now).unwrap();
    }
    assert!(office.desk.list("a", office.now).unwrap_err().contains("Do not poll"));
    assert!(office.ask("a", "q").is_err());
    office.finish("a");
    assert!(office.file().requests.is_empty());
    let nothing = FinishTurnParams { result: crate::agent_sessions::queues::RunResult::Passed, note: None };
    assert!(office.desk.finish("a", &nothing, office.now).unwrap_err().contains("Do not poll"), "it had nothing to finish");
    office.pass_time(HOUR);
    office.desk.list("a", office.now).unwrap();
}

#[test]
fn a_damaged_file_stops_the_queues_and_stays_as_it_is() {
    let office = Office::with(&[plain("q")]);
    office.session("a", "shop");
    let path = office.dir.path().join("queues.json");
    std::fs::write(&path, "{").unwrap();
    assert!(office.ask("a", "q").unwrap_err().contains("damaged"));
    assert!(office.desk.look(office.now).is_err());
    assert!(office.desk.overview(office.now).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
}

#[test]
fn a_turn_that_ended_while_the_request_was_handled_still_frees_its_slot() {
    let mut office = Office::with(&[plain("q")]);
    office.session("a", "shop");
    // The user stopped the turn, and the desk did not follow the session yet.
    office.end_turn("a");
    office.ask("a", "q").unwrap();
    assert_eq!(office.running(), ["a"]);
    office.pass_time(GRACE);
    office.look();
    assert!(office.running().is_empty());
}

#[test]
fn the_overview_has_the_shape_the_windows_use() {
    let scope = Some(Scope::Many { projects: vec!["shop".into()], groups: vec!["Web".into()] });
    let office = Office::with(&[QueueSettings { scope, ..plain("q") }]);
    office.session("a", "shop");
    office.session("b", "shop");
    office.ask("a", "q").unwrap();
    office.ask("b", "q").unwrap();
    let (overview, _) = office.desk.overview(office.now).unwrap();
    let json = serde_json::to_value(overview).unwrap();
    assert_eq!(json["heavyLimit"], 2);
    let queue = &json["queues"][0];
    assert_eq!((&queue["id"], &queue["scopeLabel"], &queue["paused"]), (&"q".into(), &"SHOP, Web".into(), &false.into()));
    let run = &queue["running"][0];
    assert_eq!((&run["sessionId"], &run["sessionTitle"], &run["projectName"]), (&"a".into(), &"Session a".into(), &"SHOP".into()));
    assert!(run["reason"].is_null() && run["since"].is_string());
    let wait = &queue["waiting"][0];
    assert_eq!((&wait["title"], &wait["commands"], &wait["blocked"]), (&"Title b".into(), &"cmd-b".into(), &false.into()));
    assert!(wait["reason"].as_str().unwrap().contains("busy") || wait["reason"] == WaitReason::QueueFull.to_string());
}

#[test]
fn events_mean_what_the_queues_need() {
    let prompt = |origin| SessionEvent::UserPrompt { text: "x".into(), attachments: vec![], origin };
    assert_eq!(signal_of(&prompt(Some(PromptOrigin::Queue))), Some(Signal::Taken));
    assert_eq!(signal_of(&prompt(None)), Some(Signal::Other));
    assert_eq!(signal_of(&SessionEvent::Exited { code: None, requested: true }), Some(Signal::Exited { requested: true }));
    assert_eq!(signal_of(&SessionEvent::RetryCancelled), Some(Signal::WorkEnded));
    assert_eq!(signal_of(&SessionEvent::MessageChunk { text: "x".into(), subagent_id: None }), None);
}

// ── States of a waiting session ──────────────────────────────────────────

#[test]
fn a_session_that_cannot_take_a_turn_is_passed_over_until_it_can() {
    type Change = fn(&mut Holder);
    let set: [(SessionBlock, bool, Change, Change); 6] = [
        (SessionBlock::Paused, true, |h| h.paused = true, |h| h.paused = false),
        (SessionBlock::OnHold, true, |h| h.on_hold = true, |h| h.on_hold = false),
        (SessionBlock::Question, true, |h| state(h, SessionActivity::Question), |h| state(h, SessionActivity::Waiting)),
        (SessionBlock::Approval, true, |h| state(h, SessionActivity::NeedsApproval), |h| state(h, SessionActivity::Waiting)),
        (SessionBlock::Retrying, false, |h| retry(h, true), |h| retry(h, false)),
        (SessionBlock::Busy, false, |h| turn(h, true), |h| turn(h, false)),
    ];
    for (block, blocked, enter, leave) in set {
        let office = Office::with(&[plain("q")]);
        for id in ["a", "b", "c"] {
            office.session(id, "shop");
        }
        office.ask("a", "q").unwrap();
        office.wait("b", "q");
        office.wait("c", "q");
        office.change("b", enter);
        assert_eq!(told(&office.finish("a").1), ["c"], "{:?}", block);
        assert_eq!(office.waiting(), ["b"], "{:?}", block);
        let row = office.desk.overview(office.now).unwrap().0.queues[0].waiting[0].clone();
        assert_eq!((row.reason, row.blocked), (Some(WaitReason::Session(block).to_string()), blocked));
        office.finish("c");
        office.change("b", leave);
        assert_eq!(told(&office.look()), ["b"], "{:?}", block);
    }
}

fn state(holder: &mut Holder, state: SessionActivity) {
    holder.work.as_mut().unwrap().state = state;
}

fn retry(holder: &mut Holder, pending: bool) {
    holder.work.as_mut().unwrap().retry_pending = pending;
}

fn turn(holder: &mut Holder, active: bool) {
    holder.work.as_mut().unwrap().turn_active = active;
}

/// `a` has the only slot of `q`, and `b` waits for it.
fn one_runs_one_waits(queue: QueueSettings) -> Office {
    let office = Office::with(&[queue]);
    office.session("a", "shop");
    office.session("b", "shop");
    office.ask("a", "q").unwrap();
    office.wait("b", "q");
    office
}

#[test]
fn a_session_put_on_hold_keeps_its_place() {
    let office = one_runs_one_waits(plain("q"));
    office.change("b", |h| h.returning = true);
    office.exit("b", true);
    assert!(office.look().again.contains(&COMES_BACK), "nothing tells when the hold is saved");
    office.change("b", |h| (h.returning, h.on_hold) = (false, true));
    office.look();
    let row = office.desk.overview(office.now).unwrap().0.queues[0].waiting[0].clone();
    assert_eq!(row.reason, Some(WaitReason::Session(SessionBlock::OnHold).to_string()));
    office.change("b", |h| h.on_hold = false);
    office.look();
    assert_eq!(office.waiting(), ["b"], "released, and not resumed yet");
    office.session("b", "shop");
    office.end_turn("b");
    assert_eq!(told(&office.finish("a").1), ["b"]);
}

#[test]
fn a_hold_frees_the_slot_of_a_run() {
    let office = one_runs_one_waits(plain("q"));
    office.change("a", |h| h.returning = true);
    office.exit("a", true);
    assert_eq!(told(&office.look()), ["b"]);
}

#[test]
fn a_session_automatic_starts_again_keeps_its_place_unless_the_start_fails() {
    for starts in [true, false] {
        let mut office = one_runs_one_waits(plain("q"));
        office.change("b", |h| h.returning = true);
        office.exit("b", true);
        office.look();
        office.pass_time(COMES_BACK * 3);
        office.look();
        assert_eq!(office.waiting(), ["b"], "a start can take long");
        if starts {
            office.session("b", "shop");
            office.end_turn("b");
        }
        office.change("b", |h| h.returning = false);
        let pass = office.look();
        assert!(pass.again.is_empty(), "nothing left to look for");
        assert_eq!(office.waiting().len(), usize::from(starts));
        if starts {
            assert_eq!(told(&office.finish("a").1), ["b"]);
            office.look();
            assert_eq!(office.running(), ["b"], "its earlier end does not end the new run");
        }
    }
}

#[test]
fn a_running_session_moved_out_of_the_queues_projects_is_told() {
    let scope = Some(Scope::Many { projects: vec!["shop".into()], groups: vec![] });
    let office = one_runs_one_waits(QueueSettings { scope, ..plain("q") });
    office.change("b", |h| h.returning = true);
    office.exit("b", true);
    office.look();
    office.session("b", "garden");
    office.end_turn("b");
    let pass = office.look();
    assert!(office.waiting().is_empty());
    assert_eq!(pass.notices, [("b".to_string(), not_covered_text())]);
}

#[test]
fn a_session_moved_within_the_queues_projects_has_to_ask_again() {
    for running in [true, false] {
        let office = one_runs_one_waits(plain("q"));
        office.session("c", "garden");
        if running {
            office.change("b", |h| h.returning = true);
            office.exit("b", true);
            office.look();
        }
        office.session("b", "garden");
        let text = office.desk.list("c", office.now).unwrap();
        assert!(!text.contains("cmd-b") && !text.contains("Title b"), "{}", text);
        assert!(office.look().notices.is_empty(), "it is in a turn");
        assert!(office.waiting().is_empty());
        office.end_turn("b");
        assert_eq!(office.look().notices, [("b".to_string(), moved_text())]);
        assert!(office.finish("a").1.turns.is_empty(), "its old request gets no turn");
        office.start_turn("b");
        assert!(office.ask("b", "q").unwrap().contains("Start now"));
    }
}

#[test]
fn the_apps_own_quit_drops_no_waiting_request() {
    let mut office = one_runs_one_waits(plain("q"));
    office.host.unreadable.lock().unwrap().extend(["a".to_string(), "b".to_string()]);
    office.exit("b", true);
    office.look();
    office.pass_time(COMES_BACK);
    office.look();
    let office = office.restarted();
    assert_eq!(office.waiting(), ["b"]);
}

// ── Reads that fail ──────────────────────────────────────────────────────

#[test]
fn a_damaged_session_of_another_project_is_not_named() {
    let office = Office::with(&[plain("q")]);
    office.session("secret-id", "garden");
    office.session("b", "shop");
    office.ask("secret-id", "q").unwrap();
    office.host.unreadable.lock().unwrap().insert("secret-id".into());
    let text = office.desk.list("b", office.now).unwrap();
    assert!(text.contains("Running: A run in another project"), "{}", text);
    assert!(!text.contains("secret-id"));
}

#[test]
fn a_queue_whose_projects_cannot_be_read_is_left_out_for_agents() {
    let office = Office::with(&[unreadable("broken"), plain("q")]);
    office.session("a", "shop");
    let text = office.desk.list("a", office.now).unwrap();
    assert!(text.contains("\"q\"") && !text.contains("broken") && !text.contains("hidden-group"), "{}", text);
    let refused = office.ask("a", "broken").unwrap_err();
    assert!(!refused.contains("broken") && !refused.contains("hidden-group"), "{}", refused);
    assert!(office.ask("a", "q").unwrap().contains("Start now"));
    let file = office.file();
    let covering = queues_for(&file.queues, "shop", |scope| office.host.covered(scope));
    assert_eq!(covering.iter().map(|q| q.id.as_str()).collect::<Vec<_>>(), ["q"], "the session's instructions name it too");
}

#[test]
fn a_renamed_queue_does_not_tell_its_new_name_to_a_project_it_left() {
    let office = one_runs_one_waits(plain("q"));
    let scope = Some(Scope::Many { projects: vec!["garden".into()], groups: vec![] });
    let changed = QueueSettings { scope, ..plain("Hidden name") };
    let (_, pass) = office.desk.change(office.now, |file| Ok((file.update("q", changed)?, HashMap::new()))).unwrap();
    assert_eq!(pass.notices.len(), 1);
    assert!(!pass.notices[0].1.contains("Hidden name"), "{}", pass.notices[0].1);
}

#[test]
fn a_read_that_failed_is_tried_again_once() {
    let mut office = one_runs_one_waits(plain("q"));
    assert!(office.look().again.is_empty());
    office.host.unreadable.lock().unwrap().insert("b".into());
    assert_eq!(office.look().again, [AFTER_FAILURE]);
    assert!(office.look().again.is_empty(), "one is planned already");
    assert_eq!(office.desk.after_failed_look(office.now), None);
    office.pass_time(AFTER_FAILURE);
    assert_eq!(office.look().again, [AFTER_FAILURE], "it still fails");
    office.host.unreadable.lock().unwrap().clear();
    office.pass_time(AFTER_FAILURE);
    assert!(office.look().again.is_empty());
    *office.host.settings_damaged.lock().unwrap() = true;
    assert_eq!(office.look().again, [AFTER_FAILURE], "the settings count too");
    office.pass_time(AFTER_FAILURE);
    assert_eq!(office.desk.after_failed_look(office.now), Some(AFTER_FAILURE), "a whole pass that failed");
}

#[test]
fn a_waiting_request_whose_queue_cannot_be_read_is_tried_again() {
    let office = one_runs_one_waits(plain("q"));
    let (_, pass) = office.desk.change(office.now, |file| Ok((file.update("q", unreadable("q"))?, HashMap::new()))).unwrap();
    assert_eq!(pass.again, [AFTER_FAILURE]);
    assert_eq!(office.waiting(), ["b"]);
}

// ── Turns that hang ──────────────────────────────────────────────────────

#[test]
fn a_late_message_that_never_arrives_gives_the_slot_back() {
    let office = one_runs_one_waits(plain("q"));
    let grant = office.finish("a").1.turns.remove(0).grant;
    office.start_turn("b");
    assert!(!office.desk.take_back_late("b", grant, office.now).unwrap().0, "its turn ends first");
    assert_eq!(office.running(), ["b"]);
    office.end_turn("b");
    assert!(office.desk.take_back_late("b", grant, office.now).unwrap().0);
    assert!(office.running().is_empty());
    assert_eq!(office.waiting(), ["b"]);
}

#[test]
fn a_late_message_that_arrived_keeps_the_slot() {
    let office = one_runs_one_waits(plain("q"));
    let grant = office.finish("a").1.turns.remove(0).grant;
    office.desk.note("b", Signal::Taken, office.now);
    assert!(office.desk.take_back_late("b", grant, office.now).unwrap().0);
    assert_eq!(office.running(), ["b"]);
}

#[test]
fn a_run_of_a_deleted_queue_is_shown_and_can_be_freed() {
    let office = Office::with(&[heavy("q"), heavy("other")]);
    for id in ["a", "b", "c"] {
        office.session(id, "shop");
    }
    office.ask("a", "q").unwrap();
    office.ask("b", "q").unwrap();
    office.wait("c", "other");
    office.desk.delete("q", office.now).unwrap();
    let json = serde_json::to_value(office.desk.overview(office.now).unwrap().0).unwrap();
    let orphans: Vec<&str> = json["orphans"].as_array().unwrap().iter().map(|r| r["sessionId"].as_str().unwrap()).collect();
    assert_eq!(orphans, ["a", "b"]);
    assert!(json["orphans"][0]["since"].is_string() && json["orphans"][0]["reason"].is_null());
    assert_eq!(json["queues"].as_array().unwrap().len(), 1);
    assert_eq!(told(&office.desk.free_slot("a", office.now).unwrap().1), ["c"]);
    let (overview, _) = office.desk.overview(office.now).unwrap();
    assert_eq!(overview.orphans.len(), 1);
}
