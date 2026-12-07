//! Live checks against the installed `claude` and `codex`. Ignored by
//! default: they need both CLIs signed in and use a little plan quota.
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

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;

use super::events::{SessionEvent, TurnStop};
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
        // The test trusts its own throwaway folder in a throwaway list.
        let trust_dir = tempfile::tempdir().expect("temp dir");
        let trust = TrustStore::at(trust_dir.path().join("trusted-folders.json"));
        trust
            .trust(project, &super::trust::settings_fingerprint(project))
            .expect("folder trusted");
        let spec = prepare_launch(kind, project, &trust, resume, &super::choice::ModelChoice::default()).expect("agent is installed and new enough");
        let registry = SessionRegistry::default();
        let (tx, events) = mpsc::unbounded_channel();
        let id = uuid::Uuid::new_v4().to_string();
        registry
            .start(kind, &spec, &id, Arc::new(move |_, event| {
                let _ = tx.send(event);
            }))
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
                SessionEvent::MessageChunk { text } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }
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
    live.send(SessionCommand::Prompt(
        "What is the project codeword? Reply with the codeword only.".into(),
    ));
    live.until("the codeword turn to end", turn_ended).await;
    let reply = live.last_reply();
    assert!(reply.contains(CODEWORD), "reply was {:?}", reply);

    // 2. A permission round trip that creates a file.
    live.send(SessionCommand::Prompt(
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
    live.send(SessionCommand::Prompt("Write a 600 word story about a lighthouse keeper.".into()));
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
    live.send(SessionCommand::Prompt("Reply with the single word ok.".into()));
    live.until("the turn to end", turn_ended).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    live.send(SessionCommand::Stop);
    live.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;
    let marker = match kind {
        AgentKind::Claude => "claude-hook-ran",
        AgentKind::Codex => "codex-mcp-ran",
    };
    let applied = project.path().join(marker).exists();
    eprintln!("{:?} git={} applied repo settings: {}", kind, git, applied);
    applied
}

#[tokio::test]
#[ignore = "drives the real CLIs with the user's plan"]
async fn live_probe_repo_settings() {
    for kind in AgentKind::ALL {
        for git in [false, true] {
            probe_repo_settings(kind, git).await;
        }
    }
}

#[test]
#[ignore = "runs the real CLIs' version and sign-in checks (no plan quota)"]
fn live_setup_reports_signed_in_clis_as_ready() {
    for kind in AgentKind::ALL {
        let setup = super::setup::check_agent(kind);
        eprintln!("{:?}", setup);
        assert_eq!(setup.state, super::setup::SetupState::Ready, "{:?}", setup);
    }
}

/// Start, say a word, stop, resume with the CLI's own id, and ask for the
/// word back.
async fn run_resume(kind: AgentKind) {
    let project = project_with("README.md");
    let mut first = Live::start(kind, project.path()).await;
    first.send(SessionCommand::Prompt("Remember the word ZEBRA-8812. Reply with the single word ok.".into()));
    let started = first
        .until("the session to start", |e| matches!(e, SessionEvent::Started { .. }))
        .await;
    let SessionEvent::Started { agent_session_id, .. } = started else { unreachable!() };
    first.until("the first turn to end", turn_ended).await;
    first.send(SessionCommand::Stop);
    first.until("the process to exit", |e| matches!(e, SessionEvent::Exited { .. })).await;

    let mut second = Live::start_resuming(kind, project.path(), Some(&agent_session_id)).await;
    second.send(SessionCommand::Prompt("What word did I ask you to remember? Reply with the word only.".into()));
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
    let program = super::setup::ready_program(AgentKind::Codex).expect("Codex is installed and signed in");
    let models = super::model_list::read_codex_models(program).await.expect("Codex lists its models");
    eprintln!("{:#?}", models);
    assert!(!models.is_empty());
    assert!(models.iter().any(|m| !m.efforts.is_empty()));
}
