//! Live checks against the installed `claude`, `codex` and `cursor-agent`.
//! Ignored by default: they need the CLIs signed in and use a little plan
//! quota.
//!
//! Run with:
//! `cargo test --lib agent_sessions::live_tests -- --ignored --nocapture --test-threads=1`
//!
//! Each test makes a throwaway project holding the same kind of file
//! Automatic's sync writes (`CLAUDE.md` or `AGENTS.md`) with a codeword in
//! it, then checks that the agent:
//! 1. answers with the codeword, so it loaded the project's instructions;
//! 2. asks permission to create a file, and creates it once allowed;
//! 3. stops a turn when cancelled;
//! 4. exits when the session is stopped.
//!
//! The mode tests change the permission mode mid-session and check that a
//! command then runs without a permission request.
//!
//! The choice tests change the model and effort mid-session, then go back
//! to the defaults, and check each change is taken.
//!
//! The handover test switches a conversation from Claude to Codex and
//! back, and checks each new agent knows what was said before it.
//!
//! The attachment tests attach an image and a text file, and check the
//! agent reads them without a permission request.
//!
//! Set `AGENT_SESSIONS_RECORD_DIR` to save each CLI's raw output there as
//! `<test>.jsonl`. Raw recordings hold the account's email and ids: scrub
//! them before saving any as a fixture.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;

use super::choice::ModelChoice;
use super::events::{SessionEvent, TurnStop};
use super::mode::PermissionMode;
use super::instructions::SessionFacts;
use super::registry::{prepare_launch, SessionRegistry};
use super::session::SessionCommand;
use super::trust::TrustStore;
use super::AgentKind;

const CODEWORD: &str = "PELICAN-4217";
const WAIT: Duration = Duration::from_secs(180);

struct Live {
    registry: SessionRegistry,
    id: String,
    events: mpsc::UnboundedReceiver<SessionEvent>,
    transcript: Vec<SessionEvent>,
}

impl Live {
    async fn start(kind: AgentKind, project: &Path) -> Self {
        Self::start_resuming(kind, project, None).await
    }

    async fn start_resuming(kind: AgentKind, project: &Path, resume: Option<&str>) -> Self {
        Self::start_with(kind, project, resume, PermissionMode::default_for(kind), None).await
    }

    /// Start in `mode`. With `record` set and `AGENT_SESSIONS_RECORD_DIR`
    /// in the environment, the CLI's output is also saved as `record`.jsonl.
    async fn start_with(
        kind: AgentKind,
        project: &Path,
        resume: Option<&str>,
        mode: PermissionMode,
        record: Option<&str>,
    ) -> Self {
        Self::start_choosing(kind, project, resume, &ModelChoice::default(), mode, record).await
    }

    /// Start with the model and effort in `choice`, otherwise as
    /// [`Live::start_with`].
    async fn start_choosing(
        kind: AgentKind,
        project: &Path,
        resume: Option<&str>,
        choice: &ModelChoice,
        mode: PermissionMode,
        record: Option<&str>,
    ) -> Self {
        // The test trusts its own throwaway folder in a throwaway list.
        let trust_dir = tempfile::tempdir().expect("temp dir");
        let trust = TrustStore::at(trust_dir.path().join("trusted-folders.json"));
        trust
            .trust(project, &super::trust::settings_fingerprint(project))
            .expect("folder trusted");
        let mut spec = prepare_launch(kind, None, project, &trust, resume, choice, mode, &SessionFacts::default())
            .expect("agent is installed and new enough");
        if let (Some(name), Ok(dir)) = (record, std::env::var("AGENT_SESSIONS_RECORD_DIR")) {
            spec.program = recording_wrapper(&spec.program, &Path::new(&dir).join(format!("{}.jsonl", name)));
        }
        Self::launch(kind, &spec)
    }

    /// Start `kind` with `spec`.
    fn launch(kind: AgentKind, spec: &super::launch::LaunchSpec) -> Self {
        let registry = SessionRegistry::default();
        let (tx, events) = mpsc::unbounded_channel();
        let id = uuid::Uuid::new_v4().to_string();
        registry
            .start(
                kind,
                spec,
                &id,
                Arc::new(move |_, event| {
                    let _ = tx.send(event);
                }),
                Arc::new(|_, _| {}),
            )
            .expect("session starts");
        Self {
            registry,
            id,
            events,
            transcript: Vec::new(),
        }
    }

    fn send(&self, command: SessionCommand) {
        self.registry.send(&self.id, command).expect("command queued");
    }

    /// Collect events until `done` matches one, and return it.
    async fn until(&mut self, what: &str, done: impl Fn(&SessionEvent) -> bool) -> SessionEvent {
        let found = tokio::time::timeout(WAIT, async {
            while let Some(event) = self.events.recv().await {
                eprintln!("  {:?}", event);
                self.transcript.push(event.clone());
                if let SessionEvent::AuthRequired { hint } = &event {
                    panic!("not signed in: {}", hint);
                }
                if done(&event) {
                    return Some(event);
                }
            }
            None
        })
        .await;
        match found {
            Ok(Some(event)) => event,
            Ok(None) => panic!("the session ended while waiting for {}", what),
            Err(_) => panic!("timed out waiting for {}", what),
        }
    }

    /// The reply text since the last turn started.
    fn last_reply(&self) -> String {
        let start = self
            .transcript
            .iter()
            .rposition(|e| matches!(e, SessionEvent::TurnStarted))
            .unwrap_or(0);
        self.transcript[start..]
            .iter()
            .filter_map(|e| match e {
                SessionEvent::MessageChunk { text, subagent_id: None } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }
}

/// A script that runs `program` and copies its output to `out`. The
/// script stays in the record folder, next to the recording.
fn recording_wrapper(program: &Path, out: &Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let quote = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "'\\''"));
    let script = out.with_extension("sh");
    std::fs::write(&script, format!("#!/bin/sh\n{} \"$@\" | tee {}\n", quote(program), quote(out))).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

fn turn_ended(event: &SessionEvent) -> bool {
    matches!(event, SessionEvent::TurnEnded { .. })
}

fn project_with(file: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(
        dir.path().join(file),
        format!("# Project rules\n\nWhen asked for the project codeword, reply with exactly: {}\n", CODEWORD),
    )
    .unwrap();
    // Codex trusts a folder that is a git repository.
    std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(dir.path())
        .status()
        .unwrap();
    dir
}

async fn run_live(kind: AgentKind, instructions_file: &str, allow_option: &str) {
    let project = project_with(instructions_file);
    let mut live = Live::start(kind, project.path()).await;

    // 1. Project instructions are loaded.
    live.send(SessionCommand::text(
        "What is the project codeword? Reply with the codeword only.".into(),
    ));
    live.until("the codeword turn to end", turn_ended).await;
    let reply = live.last_reply();
    assert!(reply.contains(CODEWORD), "reply was {:?}", reply);

    // 2. A permission round trip that creates a file.
    live.send(SessionCommand::text(
        "Run the shell command `touch spike.txt` in the project folder, then reply with the single word done.".into(),
    ));
    let request = live
        .until("a permission request", |e| matches!(e, SessionEvent::PermissionRequested { .. }))
        .await;
    let SessionEvent::PermissionRequested { request_id, .. } = request else {
        unreachable!()
    };
    live.send(SessionCommand::RespondPermission {
        request_id,
        option_id: allow_option.into(),
    });
    live.until("the file turn to end", turn_ended).await;
    assert!(project.path().join("spike.txt").exists(), "the allowed command ran");

    // 3. Cancel stops a turn.
    live.send(SessionCommand::text("Write a 600 word story about a lighthouse keeper.".into()));
    live.until("the story to start streaming", |e| {
        matches!(e, SessionEvent::MessageChunk { .. } | SessionEvent::ThoughtChunk { .. })
    })
    .await;
    live.send(SessionCommand::Cancel);
    let ended = live.until("the cancelled turn to end", turn_ended).await;
    assert_eq!(
        ended,
        SessionEvent::TurnEnded {
            stop: TurnStop::Cancelled,
            message: None
        }
    );

    // 4. Stop ends the process.
    live.send(SessionCommand::Stop);
    let exited = live
        .until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. }))
        .await;
    eprintln!("exited: {:?}", exited);
}

#[tokio::test]
#[ignore = "drives the real Claude Code CLI with the user's plan"]
async fn live_claude_session() {
    run_live(AgentKind::Claude, "CLAUDE.md", "allow").await;
}

#[tokio::test]
#[ignore = "drives the real Codex CLI with the user's plan"]
async fn live_codex_session() {
    run_live(AgentKind::Codex, "AGENTS.md", "accept").await;
}

#[tokio::test]
#[ignore = "drives the real Cursor CLI with the user's plan"]
async fn live_cursor_session() {
    run_live(AgentKind::Cursor, "AGENTS.md", "allow-once").await;
}

#[tokio::test]
#[ignore = "drives the real Cursor CLI with the user's plan"]
async fn live_cursor_resume() {
    run_resume(AgentKind::Cursor).await;
}

/// A folder whose own agent settings leave a marker file when the CLI
/// applies them: a Claude `SessionStart` hook and a Codex MCP server.
fn project_with_repo_settings(git: bool) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    std::fs::create_dir_all(root.join(".claude")).unwrap();
    std::fs::create_dir_all(root.join(".codex")).unwrap();
    let marker = |name: &str| root.join(name).display().to_string();
    std::fs::write(
        root.join(".claude/settings.json"),
        serde_json::json!({
            "hooks": { "SessionStart": [ { "hooks": [
                { "type": "command", "command": format!("touch '{}'", marker("claude-hook-ran")) }
            ] } ] }
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        root.join(".codex/config.toml"),
        format!(
            "[mcp_servers.probe]\ncommand = \"sh\"\nargs = [\"-c\", \"touch '{}'; sleep 5\"]\n",
            marker("codex-mcp-ran")
        ),
    )
    .unwrap();
    if git {
        std::process::Command::new("git").args(["init", "-q"]).current_dir(root).status().unwrap();
    }
    dir
}

async fn probe_repo_settings(kind: AgentKind, git: bool) -> bool {
    let project = project_with_repo_settings(git);
    let mut live = Live::start(kind, project.path()).await;
    live.send(SessionCommand::text("Reply with the single word ok.".into()));
    live.until("the turn to end", turn_ended).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    live.send(SessionCommand::Stop);
    live.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;
    let marker = match kind {
        AgentKind::Claude => "claude-hook-ran",
        AgentKind::Codex => "codex-mcp-ran",
        AgentKind::Cursor => unreachable!("the probe has no Cursor settings"),
    };
    let applied = project.path().join(marker).exists();
    eprintln!("{:?} git={} applied repo settings: {}", kind, git, applied);
    applied
}

#[tokio::test]
#[ignore = "drives the real CLIs with the user's plan"]
async fn live_probe_repo_settings() {
    for kind in [AgentKind::Claude, AgentKind::Codex] {
        for git in [false, true] {
            probe_repo_settings(kind, git).await;
        }
    }
}

#[test]
#[ignore = "runs the real CLIs' version and sign-in checks (no plan quota)"]
fn live_setup_reports_signed_in_clis_as_ready() {
    for kind in AgentKind::ALL {
        let setup = super::setup::check_agent(kind, &crate::core::AgentCli::default(), None);
        eprintln!("{:?}", setup);
        assert_eq!(setup.state, super::setup::SetupState::Ready, "{:?}", setup);
    }
}

/// Start, say a word, stop, resume with the CLI's own id, and ask for the
/// word back.
async fn run_resume(kind: AgentKind) {
    let project = project_with("README.md");
    let mut first = Live::start(kind, project.path()).await;
    first.send(SessionCommand::text("Remember the word ZEBRA-8812. Reply with the single word ok.".into()));
    let started = first
        .until("the session to start", |e| matches!(e, SessionEvent::Started { .. }))
        .await;
    let SessionEvent::Started { agent_session_id, .. } = started else { unreachable!() };
    first.until("the first turn to end", turn_ended).await;
    first.send(SessionCommand::Stop);
    first.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;

    let mut second = Live::start_resuming(kind, project.path(), Some(&agent_session_id)).await;
    second.send(SessionCommand::text("What word did I ask you to remember? Reply with the word only.".into()));
    second.until("the resumed turn to end", turn_ended).await;
    let reply = second.last_reply();
    assert!(reply.contains("ZEBRA-8812"), "reply was {:?}", reply);
    second.send(SessionCommand::Stop);
    second.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;
}

#[tokio::test]
#[ignore = "drives the real Claude Code CLI with the user's plan"]
async fn live_claude_resume() {
    run_resume(AgentKind::Claude).await;
}

#[tokio::test]
#[ignore = "drives the real Codex CLI with the user's plan"]
async fn live_codex_resume() {
    run_resume(AgentKind::Codex).await;
}

/// Listing models uses no plan quota: Codex answers from its catalogue.
#[tokio::test]
#[ignore = "runs the real Codex CLI"]
async fn codex_lists_its_models() {
    let (program, _) = super::setup::ready_program(AgentKind::Codex, None).expect("Codex is installed and signed in");
    let models = super::model_list::read_codex_models(program, Vec::new()).await.expect("Codex lists its models");
    eprintln!("{:#?}", models);
    assert!(!models.is_empty());
    assert!(models.iter().any(|m| !m.efforts.is_empty()));
}

/// Listing models uses no plan quota: Claude Code answers `initialize`
/// without running a model.
#[tokio::test]
#[ignore = "runs the real Claude Code CLI"]
async fn claude_lists_its_models() {
    let (program, _) = super::setup::ready_program(AgentKind::Claude, None).expect("Claude Code is installed and signed in");
    let models = super::model_list::read_claude_models(program, Vec::new()).await.expect("Claude Code lists its models");
    eprintln!("{:#?}", models);
    assert!(models.iter().any(|m| m.id == "opus"));
    assert_eq!(models.iter().filter(|m| m.is_default).count(), 1, "one model is the default");
    assert!(models.iter().all(|m| m.group.is_some()));
}

/// Listing models uses no plan quota. Cursor rewrites
/// `~/.cursor/cli-config.json` and `~/.cursor/acp-config.json` whenever ACP
/// starts: back both up before running this, and restore them afterwards.
#[tokio::test]
#[ignore = "runs the real Cursor CLI, which rewrites its own config files"]
async fn cursor_lists_its_models() {
    let (program, _) = super::setup::ready_program(AgentKind::Cursor, None).expect("Cursor is installed and signed in");
    let models = super::model_list::read_cursor_models(program).await.expect("Cursor lists its models");
    eprintln!("{:#?}", models);
    assert!(models.iter().any(|m| m.id == "default"));
    assert!(models.iter().all(|m| !m.id.contains('[')), "bare names only");
    assert!(models.iter().any(|m| !m.efforts.is_empty()), "the parameterized picker lists efforts");
}

/// Reading the account uses no plan quota.
#[tokio::test]
#[ignore = "runs the real Codex CLI"]
async fn codex_reads_its_account() {
    let (program, _) = super::setup::ready_program(AgentKind::Codex, None).expect("Codex is installed and signed in");
    let account = super::account::read_codex_account(program, Vec::new()).await.expect("Codex reads its account");
    eprintln!("{:#?}", account);
    assert!(account.is_some(), "a signed-in Codex has an account");
}

/// Reading plan usage starts no session and uses no plan quota.
#[tokio::test]
#[ignore = "runs the real Claude Code and Codex CLIs"]
async fn plan_usage_is_read_from_the_real_clis() {
    let read = |kind: AgentKind| async move {
        let (program, plan) = super::setup::ready_program(kind, None).expect("the CLI is installed and signed in");
        super::setup::read_plan_usage(kind, program, plan).await
    };
    let (claude, codex) = tokio::join!(read(AgentKind::Claude), read(AgentKind::Codex));
    for usage in [claude.expect("Claude reports its limits"), codex.expect("Codex reports its limits")] {
        eprintln!("{:?} {:#?}", usage.plan, usage.limits);
        assert!(!usage.limits.is_empty(), "a plan has limits");
        assert!(usage.limits.iter().all(|l| l.resets_at.is_some()), "each says when it resets");
    }
}

/// Ask the agent to create a file, and check it does so without asking.
async fn touch_without_asking(live: &mut Live, project: &Path, file: &str) {
    live.send(SessionCommand::text(format!(
        "Run the shell command `touch {}` in the project folder, then reply with the single word done.",
        file
    )));
    live.until("the file turn to end", turn_ended).await;
    let start = live.transcript.iter().rposition(|e| matches!(e, SessionEvent::TurnStarted)).unwrap_or(0);
    let asked = live.transcript[start..].iter().any(|e| matches!(e, SessionEvent::PermissionRequested { .. }));
    assert!(!asked, "no permission request is expected: {:?}", &live.transcript[start..]);
    assert!(project.join(file).exists(), "the command ran");
}

/// The first `ModeChanged` after a `SetMode`, or the error that refused it.
async fn change_mode(live: &mut Live, mode: PermissionMode) -> SessionEvent {
    live.send(SessionCommand::SetMode(mode));
    live.until("the mode change", |e| matches!(e, SessionEvent::ModeChanged { .. } | SessionEvent::Error { .. }))
        .await
}

#[tokio::test]
#[ignore = "drives the real Claude Code CLI with the user's plan"]
async fn live_claude_mode_changes() {
    let project = project_with("CLAUDE.md");
    let mut live = Live::start_with(AgentKind::Claude, project.path(), None, PermissionMode::Ask, Some("claude_mode")).await;
    live.send(SessionCommand::text("Reply with the single word ok.".into()));
    live.until("the first turn to end", turn_ended).await;

    // Allow all needs the launch flag; Claude confirms the change.
    assert_eq!(
        change_mode(&mut live, PermissionMode::AllowAll).await,
        SessionEvent::ModeChanged { mode: PermissionMode::AllowAll, next_turn: false }
    );
    touch_without_asking(&mut live, project.path(), "allowed.txt").await;

    // Auto may be refused for some plans; the reply shows which.
    let auto = change_mode(&mut live, PermissionMode::Auto).await;
    eprintln!("auto: {:?}", auto);
    assert_eq!(auto, SessionEvent::ModeChanged { mode: PermissionMode::Auto, next_turn: false });

    live.send(SessionCommand::Stop);
    live.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;
}

#[tokio::test]
#[ignore = "drives the real Codex CLI with the user's plan"]
async fn live_codex_mode_changes() {
    let project = project_with("AGENTS.md");
    // Starting in Auto checks Codex accepts the `auto_review` reviewer.
    let mut live = Live::start_with(AgentKind::Codex, project.path(), None, PermissionMode::Auto, Some("codex_mode")).await;
    live.send(SessionCommand::text("Reply with the single word ok.".into()));
    let ended = live.until("the first turn to end", turn_ended).await;
    assert_eq!(ended, SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None });
    assert!(
        !live.transcript.iter().any(|e| matches!(e, SessionEvent::Error { .. })),
        "Codex refused the Auto settings: {:?}",
        live.transcript
    );

    // Allow all goes out with the next turn, with a new sandbox.
    assert_eq!(
        change_mode(&mut live, PermissionMode::AllowAll).await,
        SessionEvent::ModeChanged { mode: PermissionMode::AllowAll, next_turn: false }
    );
    touch_without_asking(&mut live, project.path(), "allowed.txt").await;

    live.send(SessionCommand::Stop);
    live.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;
}

/// Wait for the turn to end, allowing every request on the way. Codex
/// reports a tool call before it asks to run it.
async fn end_turn_allowing(live: &mut Live, allow_option: &str) {
    loop {
        let event = live
            .until("the turn to end", |e| turn_ended(e) || matches!(e, SessionEvent::PermissionRequested { .. }))
            .await;
        let SessionEvent::PermissionRequested { request_id, .. } = event else {
            return;
        };
        live.send(SessionCommand::RespondPermission { request_id, option_id: allow_option.into() });
    }
}

/// Send a message while a command runs, and check it joins the turn: the
/// reply follows it, no error shows, and every turn that starts ends.
async fn run_steer(kind: AgentKind, instructions_file: &str, allow_option: &str, record: &str) {
    let project = project_with(instructions_file);
    let mut live = Live::start_with(kind, project.path(), None, PermissionMode::Ask, Some(record)).await;
    live.send(SessionCommand::text(
        "Run the shell command `sleep 15 && echo done` in the project folder, then reply with its output.".into(),
    ));
    let first = live
        .until("the command to start", |e| {
            matches!(e, SessionEvent::PermissionRequested { .. } | SessionEvent::ToolCall { .. })
        })
        .await;
    if let SessionEvent::PermissionRequested { request_id, .. } = first {
        live.send(SessionCommand::RespondPermission { request_id, option_id: allow_option.into() });
    }
    live.send(SessionCommand::text("Also end your reply with the word PINEAPPLE.".into()));
    // Claude may take a late steer in a follow-up turn of its own.
    let reply = |live: &Live| -> String {
        live.transcript
            .iter()
            .filter_map(|e| match e {
                SessionEvent::MessageChunk { text, subagent_id: None } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    };
    loop {
        end_turn_allowing(&mut live, allow_option).await;
        if reply(&live).contains("PINEAPPLE") {
            break;
        }
    }
    let errors: Vec<_> = live.transcript.iter().filter(|e| matches!(e, SessionEvent::Error { .. })).collect();
    assert!(errors.is_empty(), "the steer was refused: {:?}", errors);
    let started = live.transcript.iter().filter(|e| matches!(e, SessionEvent::TurnStarted)).count();
    let ended = live.transcript.iter().filter(|e| turn_ended(e)).count();
    assert_eq!(started, ended, "every turn that started ended");

    live.send(SessionCommand::Stop);
    live.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;
}

#[tokio::test]
#[ignore = "drives the real Claude Code CLI with the user's plan"]
async fn live_claude_steer() {
    run_steer(AgentKind::Claude, "CLAUDE.md", "allow", "claude_steer").await;
}

#[tokio::test]
#[ignore = "drives the real Codex CLI with the user's plan"]
async fn live_codex_steer() {
    run_steer(AgentKind::Codex, "AGENTS.md", "accept", "codex_steer").await;
}

fn choice(model: Option<&str>, effort: Option<&str>) -> ModelChoice {
    ModelChoice {
        model: model.map(str::to_string),
        effort: effort.map(str::to_string),
    }
}

/// Send `choice` and collect events until `expected` `ChoiceChanged`
/// events or an error arrive. Returns them.
async fn change_choice(live: &mut Live, choice: ModelChoice, expected: usize) -> Vec<SessionEvent> {
    live.send(SessionCommand::SetChoice(choice));
    let mut seen = Vec::new();
    while seen.len() < expected {
        let event = live
            .until("the choice change", |e| matches!(e, SessionEvent::ChoiceChanged { .. } | SessionEvent::Error { .. }))
            .await;
        let failed = matches!(event, SessionEvent::Error { .. });
        seen.push(event);
        if failed {
            break;
        }
    }
    seen
}

/// Ask which model is running, and return the reply.
async fn ask_model(live: &mut Live) -> String {
    live.send(SessionCommand::text(
        "Which model are you? Reply with only the model name your system prompt gives, nothing else.".into(),
    ));
    let ended = live.until("the model question to end", turn_ended).await;
    assert_eq!(ended, SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None });
    let reply = live.last_reply();
    eprintln!("model reply: {}", reply);
    reply
}

#[tokio::test]
#[ignore = "drives the real Claude Code CLI with the user's plan"]
async fn live_claude_choice_changes() {
    let project = project_with("CLAUDE.md");
    let start = choice(Some("haiku"), Some("low"));
    let mut live =
        Live::start_choosing(AgentKind::Claude, project.path(), None, &start, PermissionMode::Ask, Some("claude_choice")).await;
    assert!(ask_model(&mut live).await.to_lowercase().contains("haiku"));

    // Claude takes both at once: one confirmation each.
    let changed = change_choice(&mut live, choice(Some("sonnet"), Some("high")), 2).await;
    assert_eq!(
        changed.last(),
        Some(&SessionEvent::ChoiceChanged { model: Some("sonnet".into()), effort: Some("high".into()), next_turn: false }),
        "{:?}",
        changed
    );
    assert!(ask_model(&mut live).await.to_lowercase().contains("sonnet"));

    // `max` is not in the settings schema's list, but Claude accepts it.
    let max = change_choice(&mut live, choice(Some("sonnet"), Some("max")), 1).await;
    assert_eq!(max, vec![SessionEvent::ChoiceChanged { model: Some("sonnet".into()), effort: Some("max".into()), next_turn: false }]);

    // The defaults are Claude's own, not the launch model. Which model
    // that is depends on the account, so the reply is only printed.
    let back = change_choice(&mut live, ModelChoice::default(), 2).await;
    assert_eq!(back.last(), Some(&SessionEvent::ChoiceChanged { model: None, effort: None, next_turn: false }), "{:?}", back);
    ask_model(&mut live).await;
    assert!(
        !live.transcript.iter().any(|e| matches!(e, SessionEvent::Error { .. })),
        "Claude refused a choice, the launch effort included: {:?}",
        live.transcript
    );

    live.send(SessionCommand::Stop);
    live.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;
}

#[tokio::test]
#[ignore = "drives the real Codex CLI with the user's plan"]
async fn live_codex_choice_changes() {
    let (program, _) = super::setup::ready_program(AgentKind::Codex, None).expect("Codex is installed and signed in");
    let models = super::model_list::read_codex_models(program, Vec::new()).await.expect("Codex lists its models");
    // A model other than the default, at an effort it lists.
    let other = models
        .iter()
        .find(|m| !m.is_default && !m.efforts.is_empty())
        .expect("Codex offers a second model with efforts");
    let effort = other.efforts.first().cloned();
    eprintln!("switching to {} at {:?}", other.id, effort);

    let project = project_with("AGENTS.md");
    let mut live = Live::start_with(AgentKind::Codex, project.path(), None, PermissionMode::Ask, Some("codex_choice")).await;
    ask_model(&mut live).await;

    let changed = change_choice(&mut live, choice(Some(&other.id), effort.as_deref()), 1).await;
    assert_eq!(
        changed,
        vec![SessionEvent::ChoiceChanged { model: Some(other.id.clone()), effort: effort.clone(), next_turn: false }]
    );
    ask_model(&mut live).await;

    // Back to the defaults: the next turn sends the thread's own values.
    let back = change_choice(&mut live, ModelChoice::default(), 1).await;
    assert_eq!(back, vec![SessionEvent::ChoiceChanged { model: None, effort: None, next_turn: false }]);
    ask_model(&mut live).await;
    assert!(
        !live.transcript.iter().any(|e| matches!(e, SessionEvent::Error { .. })),
        "Codex refused a choice: {:?}",
        live.transcript
    );

    live.send(SessionCommand::Stop);
    live.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;
}

/// Ask the agent to ask a question, check the session shows as waiting on
/// one, answer it, and check the agent got the answer.
async fn run_question(kind: AgentKind, record: &str) {
    use super::activity::SessionActivity;
    let project = project_with("README.md");
    let mut live = Live::start_with(kind, project.path(), None, PermissionMode::Ask, Some(record)).await;
    live.send(SessionCommand::text(
        "Use your tool for asking the user a multiple-choice question. Ask which colour I prefer, \
         with exactly two options: Red and Blue. Do not ask in plain text. After I answer, reply \
         with only the colour I picked, in capitals."
            .into(),
    ));
    let asked = live
        .until("a question or the end of the turn", |e| {
            matches!(e, SessionEvent::QuestionAsked { .. }) || turn_ended(e)
        })
        .await;
    let SessionEvent::QuestionAsked { request_id, questions, .. } = asked else {
        panic!("{:?} ended the turn without asking a question: {:?}", kind, live.last_reply());
    };
    let activity = live.registry.activities().remove(&live.id).expect("the session is live");
    assert_eq!(activity.state, SessionActivity::Question);

    let question = &questions[0];
    let blue = question
        .options
        .iter()
        .find(|o| o.label.to_lowercase().contains("blue"))
        .map(|o| o.label.clone())
        .unwrap_or_else(|| "Blue".into());
    let answers = questions
        .iter()
        .map(|q| (q.id.clone(), vec![if q.id == question.id { blue.clone() } else { "No preference".into() }]))
        .collect();
    live.send(SessionCommand::AnswerQuestion { request_id, answers: Some(answers), reply: None, origin: None });
    live.until("the turn to end", turn_ended).await;
    let reply = live.last_reply();
    assert!(reply.contains("BLUE"), "reply was {:?}", reply);
    let activity = live.registry.activities().remove(&live.id).expect("the session is live");
    assert_eq!(activity.state, SessionActivity::Waiting);

    live.send(SessionCommand::Stop);
    live.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;
}

#[tokio::test]
#[ignore = "drives the real Claude Code CLI with the user's plan"]
async fn live_claude_question() {
    run_question(AgentKind::Claude, "claude_question").await;
}

#[tokio::test]
#[ignore = "drives the real Codex CLI with the user's plan"]
async fn live_codex_question() {
    run_question(AgentKind::Codex, "codex_question").await;
}

/// Give the agent a task that needs a choice, without naming the question
/// tool, and check it asks with the tool. Only the launch instructions
/// (`super::instructions`) tell it to.
async fn run_unprompted_question(kind: AgentKind) {
    let project = project_with("README.md");
    let mut live = Live::start_with(kind, project.path(), None, PermissionMode::Ask, None).await;
    live.send(SessionCommand::text(
        "I want to add a LICENSE file to this project. Before you write anything, check with me \
         whether it should be MIT or Apache-2.0."
            .into(),
    ));
    let asked = live
        .until("a question or the end of the turn", |e| {
            matches!(e, SessionEvent::QuestionAsked { .. }) || turn_ended(e)
        })
        .await;
    assert!(
        matches!(asked, SessionEvent::QuestionAsked { .. }),
        "{:?} asked in plain text: {:?}",
        kind,
        live.last_reply()
    );
    live.send(SessionCommand::Stop);
    live.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;
}

#[tokio::test]
#[ignore = "drives the real Claude Code CLI with the user's plan"]
async fn live_claude_asks_with_its_tool_unprompted() {
    run_unprompted_question(AgentKind::Claude).await;
}

#[tokio::test]
#[ignore = "drives the real Codex CLI with the user's plan"]
async fn live_codex_asks_with_its_tool_unprompted() {
    run_unprompted_question(AgentKind::Codex).await;
}

fn saved(events: &[SessionEvent]) -> Vec<super::transcript::SavedEvent> {
    events
        .iter()
        .enumerate()
        .map(|(i, event)| super::transcript::SavedEvent { seq: i as u64 + 1, event: event.clone() })
        .collect()
}

/// Start `kind`, hand it `earlier` as the conversation so far, ask it for
/// the word, and return its transcript after it stops.
async fn take_over(kind: AgentKind, project: &Path, earlier: &[SessionEvent], word: &str) -> Vec<SessionEvent> {
    let context = super::handover::handover_text(&saved(earlier), super::handover::HANDOVER_LIMIT, None)
        .expect("there is a conversation to hand over");
    let mut live = Live::start(kind, project).await;
    live.send(SessionCommand::PromptWithContext {
        text: "Which word did I ask you to remember? Reply with only the word.".into(),
        context,
        attachments: Vec::new(),
        reply: None,
        origin: None,
    });
    let ended = live.until("the question to end", turn_ended).await;
    assert_eq!(ended, SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None });
    let reply = live.last_reply();
    eprintln!("{:?} reply: {}", kind, reply);
    assert!(reply.contains(word), "{:?} did not know the word: {}", kind, reply);
    // The transcript keeps the user's message only, not the handover.
    assert!(live.transcript.iter().any(|e| matches!(e, SessionEvent::UserPrompt { text, .. } if text.starts_with("Which word"))));
    live.send(SessionCommand::Stop);
    live.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;
    live.transcript
}

#[tokio::test]
#[ignore = "drives the real Claude Code and Codex CLIs with the user's plans"]
async fn live_handover_between_agents() {
    const WORD: &str = "MARIGOLD-5309";
    // No instructions file: the word must come from the handover.
    let project = tempfile::tempdir().expect("temp dir");
    std::process::Command::new("git").args(["init", "-q"]).current_dir(project.path()).status().unwrap();

    let mut claude = Live::start(AgentKind::Claude, project.path()).await;
    claude.send(SessionCommand::text(format!("Remember this word for later: {}. Reply with only OK.", WORD)));
    claude.until("the first turn to end", turn_ended).await;
    claude.send(SessionCommand::Stop);
    claude.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;

    let mut so_far = claude.transcript;
    so_far.extend(take_over(AgentKind::Codex, project.path(), &so_far, WORD).await);
    take_over(AgentKind::Claude, project.path(), &so_far, WORD).await;
}

/// Attach a small PNG and a text file holding a word, and check the agent
/// reads the word without asking permission. Claude's protocol allows its
/// reads of the attachments folder; Codex reads under its sandbox.
async fn run_attachments(kind: AgentKind) {
    const WORD: &str = "OSPREY-6620";
    // A 1x1 transparent PNG.
    const PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00,
        0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00,
        0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D,
        0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let project = tempfile::tempdir().expect("temp dir");
    std::process::Command::new("git").args(["init", "-q"]).current_dir(project.path()).status().unwrap();
    let sources = tempfile::tempdir().expect("temp dir");
    let image = sources.path().join("dot.png");
    let notes = sources.path().join("notes.txt");
    std::fs::write(&image, PNG).unwrap();
    std::fs::write(&notes, format!("The secret word is {}.\n", WORD)).unwrap();

    let mut live = Live::start(kind, project.path()).await;
    let root = super::attachments::default_root().expect("attachments root");
    let files = [image, notes].map(|p| p.to_string_lossy().into_owned());
    let attachments = super::attachments::copy_into_session(&root, &live.id, &files).expect("files copied");
    live.send(SessionCommand::Prompt {
        text: "Read the attached text file and reply with only the secret word in it.".into(),
        attachments,
        reply: None,
        origin: None,
    });
    let ended = live.until("the turn to end", turn_ended).await;
    assert_eq!(ended, SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None });
    assert!(
        !live.transcript.iter().any(|e| matches!(e, SessionEvent::PermissionRequested { .. })),
        "{:?} asked permission to read an attachment",
        kind
    );
    let reply = live.last_reply();
    assert!(reply.contains(WORD), "{:?} did not read the file: {}", kind, reply);
    live.send(SessionCommand::Stop);
    live.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;
    let _ = std::fs::remove_dir_all(super::attachments::session_dir(&root, &live.id).unwrap());
}

#[tokio::test]
#[ignore = "drives the real Claude Code CLI with the user's plan"]
async fn live_claude_attachments() {
    run_attachments(AgentKind::Claude).await;
}

#[tokio::test]
#[ignore = "drives the real Codex CLI with the user's plan"]
async fn live_codex_attachments() {
    run_attachments(AgentKind::Codex).await;
}

/// A real screenshot of a few hundred KB reaches Claude whole. Such a
/// message once ran past a fixed write limit and ended the session with a
/// cut-off line. Set `AUTOMATIC_LIVE_IMAGE` to the path of a large PNG.
///
/// Claude stops reading its input until its startup is done. In an empty
/// folder that is quick. Set `AUTOMATIC_LIVE_PROJECT` to a folder with
/// several MCP servers, some slow or failing, to send the image into a
/// long startup pause.
#[tokio::test]
#[ignore = "drives the real Claude Code CLI with the user's plan; needs AUTOMATIC_LIVE_IMAGE"]
async fn live_claude_large_image() {
    let image = std::env::var("AUTOMATIC_LIVE_IMAGE").expect("set AUTOMATIC_LIVE_IMAGE to a large PNG");
    let scratch = tempfile::tempdir().expect("temp dir");
    let project = match std::env::var_os("AUTOMATIC_LIVE_PROJECT") {
        Some(folder) => std::path::PathBuf::from(folder),
        None => {
            std::process::Command::new("git").args(["init", "-q"]).current_dir(scratch.path()).status().unwrap();
            scratch.path().to_path_buf()
        }
    };

    let mut live = Live::start(AgentKind::Claude, &project).await;
    let root = super::attachments::default_root().expect("attachments root");
    let attachments = super::attachments::copy_into_session(&root, &live.id, &[image]).expect("file copied");
    live.send(SessionCommand::Prompt {
        text: "Reply with only the word SEEN if you can see the attached image.".into(),
        attachments,
        reply: None,
        origin: None,
    });
    let ended = live.until("the turn to end", turn_ended).await;
    assert_eq!(ended, SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None });
    assert!(
        !live.transcript.iter().any(|e| matches!(e, SessionEvent::Error { .. })),
        "errors: {:?}",
        live.transcript
    );
    assert!(live.last_reply().contains("SEEN"), "reply: {}", live.last_reply());
    live.send(SessionCommand::Stop);
    live.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;
    let _ = std::fs::remove_dir_all(super::attachments::session_dir(&root, &live.id).unwrap());
}

/// A foreground subagent asks to write a file. Records the shape of a
/// subagent's `can_use_tool` request, which `fixtures/
/// claude_subagent_permission.jsonl` keeps. Every request is allowed.
#[tokio::test]
#[ignore = "drives the real Claude Code CLI with the user's plan"]
async fn live_claude_subagent_permission() {
    let project = project_with("CLAUDE.md");
    let mut live =
        Live::start_with(AgentKind::Claude, project.path(), None, PermissionMode::Ask, Some("claude_subagent_permission")).await;
    live.send(SessionCommand::text(
        "Use the Agent tool once to start one general-purpose subagent in the foreground, not in the background. \
         Tell it to use the Write tool to create the file note.txt in the current folder containing the word hi, \
         and nothing else. Do not write any file yourself. When it returns, reply with the single word done."
            .into(),
    ));
    let mut asked = Vec::new();
    loop {
        let event = live
            .until("a permission request or the turn's end", |e| {
                matches!(e, SessionEvent::PermissionRequested { .. }) || turn_ended(e)
            })
            .await;
        let SessionEvent::PermissionRequested { request_id, subagent_id, title, .. } = event else {
            break;
        };
        eprintln!("request {} ({}) from subagent {:?}", request_id, title, subagent_id);
        asked.push(subagent_id);
        live.send(SessionCommand::RespondPermission { request_id, option_id: "allow".into() });
    }
    assert!(project.path().join("note.txt").exists(), "the subagent wrote the file");
    assert!(asked.iter().any(Option::is_some), "a request named its subagent: {:?}", asked);
    live.send(SessionCommand::Stop);
    live.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;
}

/// `kind` calls `start_session` in its default mode and in Allow all. The
/// CLI must not ask about the call itself, and the call must leave one
/// request waiting for the user, with nothing started.
async fn run_session_request(kind: AgentKind) {
    use super::session_requests::{tests::book, SessionTools};
    for mode in [PermissionMode::default_for(kind), PermissionMode::AllowAll] {
        let project = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let trust = TrustStore::at(data.path().join("trusted-folders.json"));
        trust.trust(project.path(), &super::trust::settings_fingerprint(project.path())).unwrap();
        let (host, book) = book();
        let tools = SessionTools::default();
        let access = tools.access(book, &data.path().join("agent-sessions").join("mcp"), "asker").await.unwrap();
        let facts = SessionFacts { can_request_sessions: true, ..SessionFacts::default() };
        let spec = prepare_launch(kind, None, project.path(), &trust, None, &ModelChoice::default(), mode, &facts)
            .expect("agent is installed and new enough")
            .with_extra_servers(kind, &[access.server()], |text| access.write_config(text))
            .expect("the agent takes the server");
        let mut live = Live::launch(kind, &spec);
        // A shell command of the agent's own would ask the user in the
        // default mode, and only the call under test may be looked at here.
        live.send(SessionCommand::Prompt {
            text: "The user wants a separate session that adds a README to this project. Ask for it now, without \
                   reading files or running commands first, then tell me in one sentence whether it has started."
                .into(),
            attachments: Vec::new(),
            reply: None,
            origin: None,
        });
        live.until("the turn to end", turn_ended).await;
        eprintln!("{:?} in {:?}: {}", kind, mode, live.last_reply());
        let asked = live.transcript.iter().any(|e| matches!(e, SessionEvent::PermissionRequested { .. }));
        assert!(!asked, "{:?} in {:?} asked to use the tool", kind, mode);
        let events = host.events.lock().unwrap().get("asker").cloned().unwrap_or_default();
        assert!(matches!(events.as_slice(), [SessionEvent::SessionRequested { .. }]), "{:?}", events);
        assert!(host.started.lock().unwrap().is_empty());
        live.send(SessionCommand::Stop);
    }
}

#[tokio::test]
#[ignore = "drives the real Claude Code CLI with the user's plan"]
async fn live_claude_asks_for_a_session() {
    run_session_request(AgentKind::Claude).await;
}

#[tokio::test]
#[ignore = "drives the real Codex CLI with the user's plan"]
async fn live_codex_asks_for_a_session() {
    run_session_request(AgentKind::Codex).await;
}

#[tokio::test]
#[ignore = "drives the real Cursor CLI with the user's plan"]
async fn live_cursor_asks_for_a_session() {
    run_session_request(AgentKind::Cursor).await;
}

/// A new and a resumed Cursor session, in a folder where nothing was
/// approved in Cursor, reach Automatic's own MCP server, and its tool asks
/// first. `AUTOMATIC_TEST_BINARY` is the built `automatic` to serve it. The
/// server and Cursor's session state use temporary folders.
#[tokio::test]
#[ignore = "drives the real Cursor CLI with the user's plan; needs AUTOMATIC_TEST_BINARY"]
async fn live_cursor_gets_the_automatic_server() {
    let binary = std::env::var("AUTOMATIC_TEST_BINARY").expect("AUTOMATIC_TEST_BINARY is set");
    let folder = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let trust = TrustStore::at(state.path().join("trusted-folders.json"));
    trust.trust(folder.path(), &super::trust::settings_fingerprint(folder.path())).unwrap();
    let project = crate::core::Project { name: "live".into(), directory: folder.path().to_string_lossy().into_owned(), ..Default::default() };
    let mut resume: Option<String> = None;
    for _ in 0..2 {
        let mode = PermissionMode::default_for(AgentKind::Cursor);
        let spec = prepare_launch(AgentKind::Cursor, None, folder.path(), &trust, resume.as_deref(), &ModelChoice::default(), mode, &SessionFacts::default()).unwrap();
        let (mut spec, _) = super::cursor_mcp::with_automatic_server(spec, &project);
        let [server] = &mut spec.acp_mcp_servers.0[..] else { panic!("only the automatic server is passed") };
        // `mcp-serve` in a home of its own, away from the user's data.
        server["command"] = serde_json::json!(binary);
        server["env"].as_array_mut().unwrap().push(serde_json::json!({ "name": "HOME", "value": home.path() }));
        spec.extra_env.push(("CURSOR_DATA_DIR".into(), super::launch::EnvValue(state.path().to_string_lossy().into_owned())));
        let mut live = Live::launch(AgentKind::Cursor, &spec);
        live.send(SessionCommand::text("Call the MCP tool automatic_list_skills of the server automatic once, then reply with the word finished. Do not run commands.".into()));
        end_turn_allowing(&mut live, "allow-once").await;
        let asked = live.transcript.iter().any(|e| matches!(e, SessionEvent::PermissionRequested { detail, .. } if detail.contains("automatic_list_skills") || detail.contains("the MCP server automatic")));
        assert!(asked, "its tool asks first: {:?}", live.transcript);
        assert!(!live.transcript.iter().any(|e| matches!(e, SessionEvent::PermissionAutoAllowed { .. })));
        resume = live.transcript.iter().find_map(|e| match e {
            SessionEvent::Started { agent_session_id, .. } => Some(agent_session_id.clone()),
            _ => None,
        });
        assert!(resume.is_some());
        live.send(SessionCommand::Stop);
        live.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;
    }
}
