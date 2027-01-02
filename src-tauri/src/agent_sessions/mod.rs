//! Agent sessions: run an installed agent CLI inside Automatic.
//!
//! Automatic drives the CLI the user installed and signed in to, so a
//! session uses the user's own plan (Claude Pro/Max, ChatGPT, Cursor)
//! rather than an API key. Nothing here talks to a model directly.
//!
//! The layers, outside in:
//!
//! - [`registry`] keeps the live sessions and owns their processes.
//! - [`session`] runs one session: it reads the CLI's output, writes its
//!   input, and takes commands from the GUI. It is the only layer that does
//!   I/O, and it works over any byte streams so tests can drive it.
//! - [`claude`], [`codex`] and [`cursor`] are the protocols. Each is a
//!   state machine with no I/O: it turns the CLI's messages into
//!   [`events::SessionEvent`]s and the GUI's commands into messages for the
//!   CLI. [`acp`] holds the parts of the Agent Client Protocol that
//!   [`cursor`] uses and a later ACP agent could share.
//! - [`launch`] builds and starts the CLI process.
//! - [`setup`] checks each CLI is installed, new enough and signed in,
//!   and [`account`] reads which account it is signed in to.
//! - [`transcript`] saves each session's events, for the session list,
//!   for pages that reattach, and for resume.
//! - [`usage`] turns each CLI's plan limits and context use into one
//!   shape.
//! - [`activity`] tracks what each session is doing, and [`notice`] words
//!   the system notification when a session starts to wait for the user.
//! - [`session_merge_queue`] merges the sessions the user queued, one at a
//!   time, and [`queued_merge`] does the git part of each.
//! - [`session_requests`] lets an agent ask the user to start a new
//!   session.
//! - [`task_links`] links sessions to tasks of a tracker, and compares the
//!   two. [`session_work`] tells it whether a session's work is merged.
//! - [`naming`] asks a small model to name a new session after its first
//!   message.
//! - [`attachments`] copies the files the user attaches to a message.
//! - [`next_step`] reads what a session's work needs next, for the Next
//!   Step bar.
//! - [`waiting`] is what a session waits for between turns: the user, or an
//!   orchestrator's reply.
//! - [`rail`] serves the Context Rail: project docs to attach, and the git
//!   state of a session's worktree.
//! - [`changes`] lists the files a session changed and their diffs, for
//!   the Changes view. It and [`next_step`] read git through
//!   [`guarded_git`].
//! - [`trust`] keeps the folders the user trusts. A session starts only in
//!   a trusted folder, because the CLIs apply a folder's own settings. The
//!   same trust covers the folder's git repository.
//! - [`folder_git`] reads what that repository would run, for the review.
//! - [`git_trust_pass`] gives folders trusted before reviews covered git
//!   their git trust, once.
//!
//! Shown only when the user turns on the beta `agent_sessions_enabled` setting. See
//! automatic-meta/general/plans/harness/exploration.md for the findings.

pub mod account;
pub mod acp;
pub mod activity;
pub mod archive_retention;
pub mod attachments;
pub mod before_session;
pub mod choice;
pub mod cli_updates;
pub mod defaults;
pub mod claude;
pub mod codex;
pub mod cursor;
pub mod cursor_mcp;
pub mod changes;
pub mod events;
pub mod extra_mcp;
pub mod file_refs;
pub mod folder_git;
pub mod git_trust_pass;
pub(crate) mod guarded_git;
pub mod handover;
pub mod hold;
pub mod pause;
pub mod instructions;
pub mod jsonl;
pub mod launch;
pub mod mode;
pub mod model_list;
pub mod move_requests;
pub mod naming;
pub mod next_step;
pub mod rail;
pub mod notice;
// The live tests wrap the CLI in a shell script, so they run on Unix only.
#[cfg(all(test, unix))]
mod live_tests;
pub mod queued_merge;
pub mod queues;
pub mod registry;
pub mod restart;
pub mod retry;
pub mod session;
pub mod session_git;
pub mod session_merge_queue;
pub mod set_merge;
pub mod server_tools;
pub mod session_requests;
pub mod session_work;
pub mod setup;
pub mod task_links;
pub mod task_move_log;
pub mod task_moves;
mod task_press;
pub mod transcript;
pub mod trust;
pub mod usage;
pub mod waiting;
pub mod work_type_requests;
pub mod work_types;

use serde::{Deserialize, Serialize};

/// The agent CLIs Automatic can run a session with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentKind {
    Claude,
    Codex,
    Cursor,
}

impl From<crate::core::SessionAgent> for AgentKind {
    fn from(agent: crate::core::SessionAgent) -> Self {
        match agent {
            crate::core::SessionAgent::Claude => Self::Claude,
            crate::core::SessionAgent::Codex => Self::Codex,
            crate::core::SessionAgent::Cursor => Self::Cursor,
        }
    }
}

impl From<crate::core::NamingAgent> for AgentKind {
    fn from(agent: crate::core::NamingAgent) -> Self {
        match agent {
            crate::core::NamingAgent::Claude => Self::Claude,
            crate::core::NamingAgent::Codex => Self::Codex,
        }
    }
}

impl AgentKind {
    pub const ALL: [AgentKind; 3] = [AgentKind::Claude, AgentKind::Codex, AgentKind::Cursor];

    /// Parse the agent id the frontend sends. Matches Automatic's agent ids.
    pub fn parse(id: &str) -> Result<Self, String> {
        match id {
            "claude" => Ok(Self::Claude),
            "codex" => Ok(Self::Codex),
            "cursor" => Ok(Self::Cursor),
            other => Err(format!("Agent sessions do not support '{}'", other)),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
        }
    }

    /// The executable looked up on the login shell's `PATH`. Cursor's CLI
    /// also installs itself as `agent`, a name too generic to trust, so
    /// only `cursor-agent` is looked up.
    pub fn binary(self) -> &'static str {
        match self {
            Self::Claude | Self::Codex => self.id(),
            Self::Cursor => "cursor-agent",
        }
    }

    /// The oldest CLI version the protocol code was tested against. The
    /// protocols are not formally versioned, so anything older is refused
    /// rather than half-working.
    pub fn minimum_version(self) -> (u32, u32, u32) {
        match self {
            Self::Claude => (2, 1, 332),
            Self::Codex => (0, 172, 0),
            // Versions are dates, such as `2026.10.22-27dcf5f`.
            Self::Cursor => (2026, 10, 22),
        }
    }

    /// Whether Automatic can keep more than one sign-in of this CLI apart.
    /// No variable keeps a second Cursor sign-in apart: only another `HOME`
    /// does, and that also changes the shell, git and SSH. So Cursor has
    /// only its Default plan.
    pub fn has_plans(self) -> bool {
        !matches!(self, Self::Cursor)
    }

    /// The command that signs the user in, for the "needs login" message.
    pub fn login_hint(self) -> &'static str {
        match self {
            Self::Claude => "Run `claude` in a terminal and sign in with your Claude plan.",
            Self::Codex => "Run `codex login` in a terminal and sign in with ChatGPT.",
            Self::Cursor => "Run `cursor-agent login` in a terminal and sign in to Cursor.",
        }
    }
}
