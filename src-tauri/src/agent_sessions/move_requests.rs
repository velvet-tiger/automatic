//! Moves to another project that an agent proposes.
//!
//! The user can open a session in the wrong project. Its agent then calls
//! `move_session`, which only records a proposal. Automatic draws it as a
//! card in the chat, in every permission mode, and only the user's press of
//! Move session moves anything. See [`super::session_requests`] for why the
//! agent CLI's own permission prompt is not the gate.
//!
//! Any registered project that is open can be proposed, not only those in
//! the session's groups: a session opened in the wrong place often belongs
//! to an unrelated project.
//!
//! Proposals live in the session's transcript. Any move closes the open
//! one, also a move the user makes from the session list.

use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;

use super::events::{MoveRequest, SessionEvent};

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct MoveSessionParams {
    /// The project this session belongs in, by its exact name or its key.
    /// Any open project on this machine works, also one that
    /// automatic_list_projects does not list. Ask the user for the name if
    /// you do not know it.
    pub project: String,
    /// Why the session belongs there, in one line, for the user.
    pub reason: String,
}

/// The proposal in `events` that still waits for the user. Pure.
pub fn open_move(events: &[SessionEvent]) -> Option<&MoveRequest> {
    events.iter().fold(None, |open, event| match event {
        SessionEvent::MoveRequested { request } => Some(request),
        SessionEvent::MoveDeclined { .. } | SessionEvent::ProjectMoved { .. } => None,
        _ => open,
    })
}

/// Whether the user declined a move to `project` and has sent nothing
/// since, so proposing it again would only nag. Pure.
pub fn just_declined(events: &[SessionEvent], project: &str) -> bool {
    events
        .iter()
        .rev()
        .take_while(|event| !matches!(event, SessionEvent::UserPrompt { .. }))
        .any(|event| matches!(event, SessionEvent::MoveDeclined { project: declined, .. } if declined == project))
}

/// What the agent hears after it proposed `request`. It leaves out the
/// folder, since the agent may have no right to read about that project
/// until the user moves the session there.
pub fn asked_text(request: &MoveRequest) -> String {
    format!(
        "Asked the user to move this session to {}. It has NOT moved. Only the user can move it, from the card in the \
         chat, once your turn has ended, and they may decline. End your turn now, and do not work on the task here or \
         say that the session moved. After a move you start again in that project's folder, and the user's next message carries this \
         conversation over.",
        request.project_name
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(id: &str) -> SessionEvent {
        SessionEvent::MoveRequested {
            request: MoveRequest {
                request_id: id.into(),
                project: "site-key".into(),
                project_name: "Site".into(),
                folder: "/work/site".into(),
                reason: "R".into(),
            },
        }
    }

    fn declined() -> SessionEvent {
        SessionEvent::MoveDeclined { request_id: "m1".into(), project: "site-key".into(), project_name: "Site".into() }
    }

    fn moved() -> SessionEvent {
        SessionEvent::ProjectMoved { project: "docs-key".into(), project_name: "Docs".into(), folder: "/work/docs".into(), running: true }
    }

    #[test]
    fn a_proposal_is_open_until_it_is_declined_or_the_session_moves() {
        assert_eq!(open_move(&[asked("m1"), SessionEvent::TurnStarted]).unwrap().request_id, "m1");
        assert!(open_move(&[asked("m1"), declined()]).is_none());
        assert!(open_move(&[asked("m1"), moved()]).is_none(), "a move by hand closes it too");
        assert_eq!(open_move(&[asked("m1"), declined(), asked("m2")]).unwrap().request_id, "m2");
    }

    #[test]
    fn the_agent_is_not_told_the_projects_folder() {
        let events = [asked("m1")];
        let text = asked_text(open_move(&events).unwrap());
        assert!(text.contains("Site") && !text.contains("/work/site"), "{}", text);
    }

    #[test]
    fn a_declined_project_is_off_the_table_until_the_user_writes_again() {
        let prompt = SessionEvent::UserPrompt { text: "ok, move it".into(), attachments: vec![], origin: None };
        assert!(just_declined(&[asked("m1"), declined(), SessionEvent::TurnStarted], "site-key"));
        assert!(!just_declined(&[asked("m1"), declined()], "docs-key"));
        assert!(!just_declined(&[asked("m1"), declined(), prompt], "site-key"));
    }
}
