//! Changes of work type that an agent asks for.
//!
//! Work can outgrow the type the user chose, such as a question that turns
//! into a bug to fix. The agent then calls `request_work_type`, which only
//! records a request. Automatic draws it as a card in the chat, in every
//! permission mode, and only the user's press of Change work type switches
//! anything. A type can replace the project's rule to send a plan first, so
//! an agent must never choose it by itself.
//!
//! Requests live in the session's transcript. Any switch closes the open
//! one, also a switch the user makes in the message box.

use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use serde_json::json;

use super::events::{PromptOrigin, SessionEvent, WorkTypeRequest};
use super::work_types::{ChosenWorkType, WorkType, WorkTypeList, GENERAL};

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct WorkTypeParams {
    /// The work type to change to, by its exact name or its id from
    /// list_work_types.
    pub work_type: String,
    /// Why the work needs it, in one line, for the user.
    pub reason: String,
}

/// Whether `event` is a switch of the session's work type, which closes any
/// open request. Pure.
pub fn is_switch(event: &SessionEvent) -> bool {
    matches!(event, SessionEvent::UserPrompt { origin: Some(PromptOrigin::WorkType { .. }), .. })
}

/// The request in `events` that still waits for the user. Pure.
pub fn open_work_type(events: &[SessionEvent]) -> Option<&WorkTypeRequest> {
    events.iter().fold(None, |open, event| match event {
        SessionEvent::WorkTypeRequested { request } => Some(request),
        SessionEvent::WorkTypeDeclined { .. } => None,
        switch if is_switch(switch) => None,
        _ => open,
    })
}

/// Whether the user declined the type `id` and has written nothing since, so
/// asking for it again would only nag. A message from Automatic or another
/// agent does not count as the user's. Pure.
pub fn just_declined(events: &[SessionEvent], id: &str) -> bool {
    events
        .iter()
        .rev()
        .take_while(|event| !matches!(event, SessionEvent::UserPrompt { origin: None, .. }))
        .any(|event| matches!(event, SessionEvent::WorkTypeDeclined { work_type, .. } if work_type == id))
}

/// The name of the type a session has: `chosen`, or General without one. Pure.
fn current_name(types: &[WorkType], chosen: Option<&ChosenWorkType>) -> String {
    match chosen {
        Some(chosen) => chosen.name.clone(),
        None => types.iter().find(|t| t.id == GENERAL).map_or_else(|| "General".into(), |t| t.name.clone()),
    }
}

/// The request `params` make in a session whose type is `chosen`. Its errors
/// go to the agent. Pure.
pub fn requested(
    list: &WorkTypeList,
    chosen: Option<&ChosenWorkType>,
    params: &WorkTypeParams,
    request_id: String,
) -> Result<WorkTypeRequest, String> {
    let asked = params.work_type.trim();
    let found = match list.types.iter().find(|t| t.id == asked) {
        Some(found) => found,
        None => {
            let named: Vec<&WorkType> = list.types.iter().filter(|t| t.name.to_lowercase() == asked.to_lowercase()).collect();
            match named.as_slice() {
                [only] => *only,
                [] => return Err("There is no such work type. Call list_work_types for the names.".into()),
                _ => return Err("Several work types have this name. Pass the id from list_work_types.".into()),
            }
        }
    };
    let current = current_name(&list.types, chosen);
    if found.name == current {
        return Err(format!("This session already has the work type {}.", current));
    }
    Ok(WorkTypeRequest {
        request_id,
        work_type: found.id.clone(),
        name: found.name.clone(),
        summary: found.summary.clone(),
        current,
        reason: params.reason.trim().to_string(),
    })
}

/// Refuse the approved `request` when its card no longer says what would
/// happen, because a type changed since the agent asked. Its errors go to
/// the user. Pure.
pub fn check_unchanged(list: &WorkTypeList, chosen: Option<&ChosenWorkType>, request: &WorkTypeRequest) -> Result<(), String> {
    let same = list
        .types
        .iter()
        .any(|t| (&t.id, &t.name, &t.summary) == (&request.work_type, &request.name, &request.summary));
    if same && current_name(&list.types, chosen) == request.current {
        return Ok(());
    }
    Err("The work types changed since the agent asked. Choose Not now, then pick the work type in the message box.".into())
}

/// The type the user last declined, unless the type switched since. The
/// decline itself sends the agent nothing. Pure.
fn last_declined(events: &[SessionEvent]) -> Option<&str> {
    events.iter().rev().take_while(|event| !is_switch(event)).find_map(|event| match event {
        SessionEvent::WorkTypeDeclined { name, .. } => Some(name.as_str()),
        _ => None,
    })
}

/// The list tool's reply, as JSON: the types, the current one, and what
/// became of the requests in `events`.
pub fn types_text(list: &WorkTypeList, chosen: Option<&ChosenWorkType>, events: &[SessionEvent]) -> String {
    let types: Vec<serde_json::Value> =
        list.types.iter().map(|t| json!({ "id": t.id, "name": t.name, "summary": t.summary })).collect();
    json!({
        "current": current_name(&list.types, chosen),
        "types": types,
        "waitingForUser": open_work_type(events).map(|request| &request.name),
        "lastDeclined": last_declined(events),
        "someAreMissing": list.problem.is_some(),
    })
    .to_string()
}

/// What the agent hears after it made `request`.
pub fn asked_text(request: &WorkTypeRequest) -> String {
    format!(
        "Asked the user to change this session's work type from {} to {}. It has NOT changed. Only the user can change \
         it, from the card in the chat, and they may decline. Keep to the current work type until a message says that \
         the user changed it. If your next step needs the new type, end your turn now.",
        request.current, request.name
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> WorkTypeList {
        let named = |id: &str, name: &str| WorkType { id: id.into(), name: name.into(), summary: format!("About {}", name), ..WorkType::default() };
        WorkTypeList { types: vec![named(GENERAL, "General"), named("bug-fix", "Bug fix"), named("u1", "Docs"), named("u2", "Docs")], problem: None }
    }

    fn explore() -> ChosenWorkType {
        ChosenWorkType { name: "Explore".into(), instructions: "Look.".into() }
    }

    fn ask(name: &str, chosen: Option<&ChosenWorkType>) -> Result<WorkTypeRequest, String> {
        requested(&list(), chosen, &WorkTypeParams { work_type: name.into(), reason: " It is a bug ".into() }, "w1".into())
    }

    fn asked() -> SessionEvent {
        SessionEvent::WorkTypeRequested { request: ask("bug-fix", None).unwrap() }
    }

    fn declined() -> SessionEvent {
        SessionEvent::WorkTypeDeclined { request_id: "w1".into(), work_type: "bug-fix".into(), name: "Bug fix".into() }
    }

    fn prompt(origin: Option<PromptOrigin>) -> SessionEvent {
        SessionEvent::UserPrompt { text: "T".into(), attachments: vec![], origin }
    }

    #[test]
    fn a_type_is_found_by_id_or_by_a_name_only_it_has() {
        let request = ask(" bug FIX ", Some(&explore())).unwrap();
        assert_eq!((request.work_type.as_str(), request.name.as_str(), request.current.as_str()), ("bug-fix", "Bug fix", "Explore"));
        assert_eq!((request.summary.as_str(), request.reason.as_str()), ("About Bug fix", "It is a bug"));
        assert_eq!(ask("u2", None).unwrap().current, "General");
        assert!(ask("Docs", None).unwrap_err().contains("id"));
        assert!(ask("", None).unwrap_err().contains("no such work type"));
    }

    #[test]
    fn the_type_the_session_has_is_refused() {
        assert!(ask("general", None).unwrap_err().contains("already"));
        assert!(ask("general", Some(&explore())).is_ok());
        let bug = ChosenWorkType { name: "Bug fix".into(), instructions: "Find it.".into() };
        assert!(ask("bug-fix", Some(&bug)).unwrap_err().contains("already"));
    }

    #[test]
    fn a_request_is_open_until_it_is_declined_or_the_type_switches() {
        assert_eq!(open_work_type(&[asked(), SessionEvent::TurnStarted, prompt(None)]).unwrap().request_id, "w1");
        assert!(open_work_type(&[asked(), declined()]).is_none());
        let switch = prompt(Some(PromptOrigin::WorkType { chosen: None }));
        assert!(open_work_type(&[asked(), switch]).is_none(), "a switch by hand closes it too");
    }

    #[test]
    fn a_declined_type_is_off_the_table_until_the_user_writes_again() {
        assert!(just_declined(&[asked(), declined(), SessionEvent::TurnStarted], "bug-fix"));
        assert!(!just_declined(&[asked(), declined()], "general"));
        assert!(just_declined(&[asked(), declined(), prompt(Some(PromptOrigin::Automatic))], "bug-fix"));
        assert!(!just_declined(&[asked(), declined(), prompt(None)], "bug-fix"));
    }

    #[test]
    fn a_request_is_refused_once_its_card_is_out_of_date() {
        let request = ask("bug-fix", None).unwrap();
        assert!(check_unchanged(&list(), None, &request).is_ok());
        assert!(check_unchanged(&list(), Some(&explore()), &request).is_err(), "the session has another type");
        let changes: [fn(&mut WorkType); 3] = [|t| t.name = "Bugs".into(), |t| t.summary = "Other".into(), |t| t.id = "x".into()];
        for change in changes {
            let mut changed = list();
            change(&mut changed.types[1]);
            assert!(check_unchanged(&changed, None, &request).is_err());
        }
    }

    #[test]
    fn the_list_names_the_current_type_and_leaves_the_instructions_out() {
        let mut types = list();
        types.types[1].instructions = "Secret steps".into();
        let text = types_text(&types, Some(&explore()), &[]);
        assert!(text.contains("\"current\":\"Explore\"") && text.contains("\"id\":\"bug-fix\""), "{}", text);
        assert!(!text.contains("Secret steps"));
    }

    #[test]
    fn the_list_says_whether_a_request_waits_or_was_declined() {
        let text = |events: &[SessionEvent]| types_text(&list(), None, events);
        let waiting = text(&[asked()]);
        assert!(waiting.contains("\"waitingForUser\":\"Bug fix\"") && waiting.contains("\"lastDeclined\":null"), "{}", waiting);
        let no = text(&[asked(), declined(), prompt(None)]);
        assert!(no.contains("\"waitingForUser\":null") && no.contains("\"lastDeclined\":\"Bug fix\""), "{}", no);
        let switch = prompt(Some(PromptOrigin::WorkType { chosen: None }));
        assert!(text(&[asked(), declined(), switch]).contains("\"lastDeclined\":null"));
    }
}
