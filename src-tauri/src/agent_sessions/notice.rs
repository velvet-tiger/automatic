//! The words of the system notification that tells the user a session
//! waits for them.
//!
//! The body names only the project and the branch. It never shows the
//! session title or any message text, because a notification can appear on
//! a locked screen.

use super::activity::Attention;
use super::AgentKind;

/// The title and body of one notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

/// The notification for `attention` in a session of `agent`, running in
/// `project`, on worktree `branch` when it has one.
pub fn notice_for(attention: Attention, agent: AgentKind, project: &str, branch: Option<&str>) -> Notice {
    let agent = agent.label();
    let title = match attention {
        Attention::TurnFinished => format!("{} finished", agent),
        Attention::TurnFailed => format!("{} stopped with an error", agent),
        Attention::NeedsApproval => format!("{} needs your approval", agent),
        Attention::Question => format!("{} has a question", agent),
    };
    let body = match branch {
        Some(branch) => format!("In {}, on branch {}", project, branch),
        None => format!("In {}", project),
    };
    Notice { title, body }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_agent_what_happened_and_the_project() {
        let notice = notice_for(Attention::TurnFinished, AgentKind::Claude, "Shop", None);
        assert_eq!(notice.title, "Claude Code finished");
        assert_eq!(notice.body, "In Shop");
    }

    #[test]
    fn names_the_branch_of_a_worktree_session() {
        let notice = notice_for(Attention::NeedsApproval, AgentKind::Codex, "Shop", Some("fix/cart"));
        assert_eq!(notice.title, "Codex needs your approval");
        assert_eq!(notice.body, "In Shop, on branch fix/cart");
    }

    #[test]
    fn has_a_title_for_every_kind_of_attention() {
        let title = |a| notice_for(a, AgentKind::Claude, "P", None).title;
        assert_eq!(title(Attention::TurnFailed), "Claude Code stopped with an error");
        assert_eq!(title(Attention::Question), "Claude Code has a question");
    }
}
