//! Permission modes: how much a session asks before the agent acts.
//!
//! Automatic offers one set of modes and maps each onto the CLI's own
//! setting, so the CLI decides what to ask about. Anything it still asks
//! reaches the GUI as a permission request, as before.
//!
//! | Mode         | Claude Code         | Codex approval / sandbox / reviewer       |
//! |--------------|---------------------|-------------------------------------------|
//! | Ask          | `default`           | `untrusted` / workspace write / user      |
//! | Accept edits | `acceptEdits`       | `on-request` / workspace write / user     |
//! | Auto         | `auto`              | `on-request` / workspace write / auto review |
//! | Plan         | `plan`              | `on-request` / read only / user           |
//! | Allow all    | `bypassPermissions` | `never` / full access / user              |
//!
//! Codex has no plan or accept-edits mode. A read-only sandbox and
//! `on-request` approvals are its nearest equivalents. Claude's `auto` and
//! Codex's `auto_review` reviewer both let a model judge each request.
//!
//! The values were checked against Claude Code 2.1.332 (`--permission-mode`
//! and the `set_permission_mode` control request) and the Codex 0.172.0
//! app-server schema (`thread/start` and `turn/start`).

use serde::{Deserialize, Serialize};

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

impl PermissionMode {
    /// The name the GUI shows, as in `modeLabel` in `src/lib/agentSessions.ts`.
    pub fn label(self) -> &'static str {
        match self {
            PermissionMode::Ask => "Ask",
            PermissionMode::AcceptEdits => "Accept edits",
            PermissionMode::Auto => "Auto",
            PermissionMode::Plan => "Plan",
            PermissionMode::AllowAll => "Allow all",
        }
    }

    /// Claude Code's name for this mode, for `--permission-mode` and
    /// `set_permission_mode`. Claude reports Ask as `default`.
    pub fn claude(self) -> &'static str {
        match self {
            PermissionMode::Ask => "default",
            PermissionMode::AcceptEdits => "acceptEdits",
            PermissionMode::Auto => "auto",
            PermissionMode::Plan => "plan",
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

    /// Codex's settings for this mode.
    pub fn codex(self) -> CodexMode {
        const WRITE: (&str, &str) = ("workspace-write", "workspaceWrite");
        let (approval_policy, (sandbox_mode, sandbox_policy), reviewer) = match self {
            PermissionMode::Ask => ("untrusted", WRITE, "user"),
            PermissionMode::AcceptEdits => ("on-request", WRITE, "user"),
            PermissionMode::Auto => ("on-request", WRITE, "auto_review"),
            PermissionMode::Plan => ("on-request", ("read-only", "readOnly"), "user"),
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

    #[test]
    fn every_mode_round_trips_through_claude_names() {
        for mode in ALL {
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
    fn serialises_in_the_shape_the_frontend_reads() {
        assert_eq!(serde_json::to_value(PermissionMode::AllowAll).unwrap(), serde_json::json!("allowAll"));
        assert_eq!(serde_json::to_value(PermissionMode::AcceptEdits).unwrap(), serde_json::json!("acceptEdits"));
        assert_eq!(PermissionMode::default(), PermissionMode::Ask);
    }
}
