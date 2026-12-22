//! Permission modes: how much a session asks before the agent acts.
//!
//! Automatic offers one set of modes and maps each onto the CLI's own
//! setting, so the CLI decides what to ask about. Anything it still asks
//! reaches the GUI as a permission request, as before.
//!
//! | Mode         | Claude Code         | Codex approval / sandbox / reviewer          | Cursor            |
//! |--------------|---------------------|----------------------------------------------|-------------------|
//! | Ask          | `default`           | `untrusted` / workspace write / user         | not offered       |
//! | Accept edits | `acceptEdits`       | `on-request` / workspace write / user        | `agent`           |
//! | Auto         | `auto`              | `on-request` / workspace write / auto review | not offered       |
//! | Plan         | `plan`              | `on-request` / read only / user              | `plan`            |
//! | Read only    | not offered         | not offered                                  | `ask`             |
//! | Allow all    | `bypassPermissions` | `never` / full access / user                 | `agent`, see below |
//!
//! Codex has no plan or accept-edits mode. A read-only sandbox and
//! `on-request` approvals are its nearest equivalents. Claude's `auto` and
//! Codex's `auto_review` reviewer both let a model judge each request.
//!
//! Cursor's `agent` mode edits files without asking and asks before a shell
//! command outside the user's Cursor allowlist, which is Accept edits. It
//! cannot ask before every edit, so it offers no Ask or Auto. Its `ask`
//! mode answers questions and neither edits nor runs commands: Read only.
//! For Allow all, Cursor runs in `agent` mode and Automatic answers every
//! permission request with "allow once", noting each in the transcript.
//! [`PermissionMode::offered_by`] lists each agent's modes; a mode an agent
//! does not offer is refused before it reaches the CLI.
//!
//! The values were checked against Claude Code 2.1.332 (`--permission-mode`
//! and the `set_permission_mode` control request), the Codex 0.172.0
//! app-server schema (`thread/start` and `turn/start`), and
//! `cursor-agent` 2026.10.22 (`session/set_mode`).

use serde::{Deserialize, Serialize};

use super::AgentKind;

/// How much the agent asks before it acts. Chosen when a session starts,
/// changeable while it runs, and saved on the record for resume.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PermissionMode {
    /// Ask before anything the CLI does not know to be safe.
    #[default]
    Ask,
    /// File edits go ahead; other actions still ask.
    AcceptEdits,
    /// A model reviews each request and asks only about risky ones.
    Auto,
    /// The agent plans and does not change files.
    Plan,
    /// The agent answers questions. It neither changes files nor runs
    /// commands. Cursor only.
    ReadOnly,
    /// Nothing asks. The CLI's own safety checks and sandbox are off.
    AllowAll,
}

/// The Codex settings for one mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodexMode {
    /// `approvalPolicy` on `thread/start` and `turn/start`.
    pub approval_policy: &'static str,
    /// `sandbox` on `thread/start` and `thread/resume`.
    pub sandbox_mode: &'static str,
    /// The `type` of `sandboxPolicy` on `turn/start`.
    pub sandbox_policy: &'static str,
    /// `approvalsReviewer` on `thread/start` and `turn/start`.
    pub reviewer: &'static str,
}

/// The mode for the user's saved default, which can never be Allow all.
impl From<crate::core::DefaultPermissionMode> for PermissionMode {
    fn from(saved: crate::core::DefaultPermissionMode) -> Self {
        use crate::core::DefaultPermissionMode as Saved;
        match saved {
            Saved::Ask => Self::Ask,
            Saved::AcceptEdits => Self::AcceptEdits,
            Saved::Auto => Self::Auto,
            Saved::Plan => Self::Plan,
        }
    }
}

impl PermissionMode {
    /// The name the GUI shows, as in `modeLabel` in `src/lib/agentSessions.ts`.
    pub fn label(self) -> &'static str {
        match self {
            PermissionMode::Ask => "Ask",
            PermissionMode::AcceptEdits => "Accept edits",
            PermissionMode::Auto => "Auto",
            PermissionMode::Plan => "Plan",
            PermissionMode::ReadOnly => "Read only",
            PermissionMode::AllowAll => "Allow all",
        }
    }

    /// The modes `kind` offers, in the order the GUI lists them.
    pub fn offered_by(kind: AgentKind) -> &'static [PermissionMode] {
        use PermissionMode::*;
        match kind {
            AgentKind::Claude | AgentKind::Codex => &[Ask, AcceptEdits, Auto, Plan, AllowAll],
            AgentKind::Cursor => &[AcceptEdits, Plan, ReadOnly, AllowAll],
        }
    }

    /// The mode a new session of `kind` starts in when none is chosen.
    pub fn default_for(kind: AgentKind) -> Self {
        match kind {
            AgentKind::Claude | AgentKind::Codex => PermissionMode::Ask,
            AgentKind::Cursor => PermissionMode::AcceptEdits,
        }
    }

    /// The mode a new session of `kind` starts in when the user's default
    /// is `wanted`: `wanted` when `kind` offers it. Else, when `wanted` asks
    /// before acting (Ask or Auto) and the agent cannot (Cursor), its
    /// strictest mode, Read only, so a user who asked to be asked never gets
    /// a session that edits without asking. Else the agent's own default.
    /// The same rule as `modeFor` in `src/lib/agentSessions.ts`; both are
    /// tested against `src/lib/modeFallback.fixture.json`.
    pub fn for_new_session(kind: AgentKind, wanted: Self) -> Self {
        if Self::offered_by(kind).contains(&wanted) {
            return wanted;
        }
        match (kind, wanted) {
            (AgentKind::Cursor, PermissionMode::Ask | PermissionMode::Auto) => PermissionMode::ReadOnly,
            _ => Self::default_for(kind),
        }
    }

    /// Refuse a mode `kind` does not offer.
    pub fn check(self, kind: AgentKind) -> Result<(), String> {
        if Self::offered_by(kind).contains(&self) {
            Ok(())
        } else {
            Err(format!("{} has no {} mode. Choose another mode.", kind.label(), self.label()))
        }
    }

    /// Cursor's mode id for this mode, for `session/set_mode`. `None` for a
    /// mode Cursor does not offer. Accept edits and Allow all share
    /// `agent`; see the module docs.
    pub fn cursor(self) -> Option<&'static str> {
        match self {
            PermissionMode::AcceptEdits | PermissionMode::AllowAll => Some("agent"),
            PermissionMode::Plan => Some("plan"),
            PermissionMode::ReadOnly => Some("ask"),
            PermissionMode::Ask | PermissionMode::Auto => None,
        }
    }

    /// The mode Cursor reports. `current` decides `agent`: it stays Allow
    /// all when that is the mode now, else it is Accept edits. `None` for a
    /// mode id this code does not know.
    pub fn from_cursor(id: &str, current: PermissionMode) -> Option<Self> {
        match id {
            "agent" if current == PermissionMode::AllowAll => Some(PermissionMode::AllowAll),
            "agent" => Some(PermissionMode::AcceptEdits),
            "plan" => Some(PermissionMode::Plan),
            "ask" => Some(PermissionMode::ReadOnly),
            _ => None,
        }
    }

    /// Claude Code's name for this mode, for `--permission-mode` and
    /// `set_permission_mode`. Claude reports Ask as `default`. Claude has no
    /// Read only mode: [`PermissionMode::check`] refuses it before it
    /// reaches Claude, and `plan`, which also changes nothing, stands in
    /// should one get past.
    pub fn claude(self) -> &'static str {
        match self {
            PermissionMode::Ask => "default",
            PermissionMode::AcceptEdits => "acceptEdits",
            PermissionMode::Auto => "auto",
            PermissionMode::Plan | PermissionMode::ReadOnly => "plan",
            PermissionMode::AllowAll => "bypassPermissions",
        }
    }

    /// The mode Claude Code reports, or `None` for one Automatic does not
    /// offer, such as `dontAsk`.
    pub fn from_claude(name: &str) -> Option<Self> {
        match name {
            "default" | "manual" => Some(PermissionMode::Ask),
            "acceptEdits" => Some(PermissionMode::AcceptEdits),
            "auto" => Some(PermissionMode::Auto),
            "plan" => Some(PermissionMode::Plan),
            "bypassPermissions" => Some(PermissionMode::AllowAll),
            _ => None,
        }
    }

    /// Codex's settings for this mode. Codex has no Read only mode:
    /// [`PermissionMode::check`] refuses it before it reaches Codex, and
    /// Plan's read-only sandbox stands in should one get past.
    pub fn codex(self) -> CodexMode {
        const WRITE: (&str, &str) = ("workspace-write", "workspaceWrite");
        let (approval_policy, (sandbox_mode, sandbox_policy), reviewer) = match self {
            PermissionMode::Ask => ("untrusted", WRITE, "user"),
            PermissionMode::AcceptEdits => ("on-request", WRITE, "user"),
            PermissionMode::Auto => ("on-request", WRITE, "auto_review"),
            PermissionMode::Plan | PermissionMode::ReadOnly => ("on-request", ("read-only", "readOnly"), "user"),
            PermissionMode::AllowAll => ("never", ("danger-full-access", "dangerFullAccess"), "user"),
        };
        CodexMode {
            approval_policy,
            sandbox_mode,
            sandbox_policy,
            reviewer,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [PermissionMode; 5] = [
        PermissionMode::Ask,
        PermissionMode::AcceptEdits,
        PermissionMode::Auto,
        PermissionMode::Plan,
        PermissionMode::AllowAll,
    ];

    /// The frontend's `modeFor` is tested against the same file.
    #[test]
    fn a_new_sessions_mode_follows_the_table_the_frontend_uses() {
        #[derive(Deserialize)]
        struct Row {
            agent: String,
            wanted: PermissionMode,
            mode: PermissionMode,
        }
        let rows: Vec<Row> = serde_json::from_str(include_str!("../../../src/lib/modeFallback.fixture.json")).unwrap();
        assert_eq!(rows.len(), AgentKind::ALL.len() * 6, "every agent with every mode");
        for row in rows {
            let kind = AgentKind::parse(&row.agent).unwrap();
            assert_eq!(PermissionMode::for_new_session(kind, row.wanted), row.mode, "{} {:?}", row.agent, row.wanted);
        }
    }

    #[test]
    fn every_mode_round_trips_through_claude_names() {
        for mode in PermissionMode::offered_by(AgentKind::Claude).iter().copied() {
            assert_eq!(PermissionMode::from_claude(mode.claude()), Some(mode));
        }
        assert_eq!(PermissionMode::from_claude("manual"), Some(PermissionMode::Ask));
        assert_eq!(PermissionMode::from_claude("dontAsk"), None);
    }

    #[test]
    fn codex_modes_use_the_schema_values() {
        for mode in ALL {
            let codex = mode.codex();
            assert!(["untrusted", "on-request", "never"].contains(&codex.approval_policy));
            assert!(["read-only", "workspace-write", "danger-full-access"].contains(&codex.sandbox_mode));
            assert!(["readOnly", "workspaceWrite", "dangerFullAccess"].contains(&codex.sandbox_policy));
            assert!(["user", "auto_review"].contains(&codex.reviewer));
        }
        assert_eq!(PermissionMode::Ask.codex().approval_policy, "untrusted");
        assert_eq!(PermissionMode::Auto.codex().reviewer, "auto_review");
        assert_eq!(PermissionMode::AllowAll.codex().sandbox_policy, "dangerFullAccess");
    }

    #[test]
    fn read_only_is_cursor_only_and_cursor_offers_no_ask_or_auto() {
        assert!(PermissionMode::ReadOnly.check(AgentKind::Cursor).is_ok());
        for kind in [AgentKind::Claude, AgentKind::Codex] {
            assert!(PermissionMode::ReadOnly.check(kind).is_err());
            assert!(!PermissionMode::offered_by(kind).contains(&PermissionMode::ReadOnly));
        }
        for mode in [PermissionMode::Ask, PermissionMode::Auto] {
            assert_eq!(mode.check(AgentKind::Cursor).unwrap_err(), format!("Cursor has no {} mode. Choose another mode.", mode.label()));
        }
        for kind in AgentKind::ALL {
            assert!(PermissionMode::default_for(kind).check(kind).is_ok());
        }
        assert_eq!(PermissionMode::default_for(AgentKind::Cursor), PermissionMode::AcceptEdits);
    }

    #[test]
    fn cursor_modes_map_to_cursors_own_ids() {
        for mode in ALL.iter().copied().chain([PermissionMode::ReadOnly]) {
            assert_eq!(mode.cursor().is_some(), mode.check(AgentKind::Cursor).is_ok(), "{:?}", mode);
        }
        assert_eq!(PermissionMode::AllowAll.cursor(), Some("agent"));
        assert_eq!(PermissionMode::ReadOnly.cursor(), Some("ask"));
        assert_eq!(PermissionMode::from_cursor("agent", PermissionMode::AllowAll), Some(PermissionMode::AllowAll));
        assert_eq!(PermissionMode::from_cursor("agent", PermissionMode::Plan), Some(PermissionMode::AcceptEdits));
        assert_eq!(PermissionMode::from_cursor("ask", PermissionMode::AcceptEdits), Some(PermissionMode::ReadOnly));
        assert_eq!(PermissionMode::from_cursor("debug", PermissionMode::AcceptEdits), None);
    }

    #[test]
    fn serialises_in_the_shape_the_frontend_reads() {
        assert_eq!(serde_json::to_value(PermissionMode::ReadOnly).unwrap(), serde_json::json!("readOnly"));
        assert_eq!(serde_json::to_value(PermissionMode::AllowAll).unwrap(), serde_json::json!("allowAll"));
        assert_eq!(serde_json::to_value(PermissionMode::AcceptEdits).unwrap(), serde_json::json!("acceptEdits"));
        assert_eq!(PermissionMode::default(), PermissionMode::Ask);
    }
}
