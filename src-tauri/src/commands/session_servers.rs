// ── Dev servers for agent sessions ───────────────────────────────────────────
//
// The app's side of `crate::agent_sessions::server_tools`: a session's agent
// lists, starts and stops the dev servers the user saved for its project.

use std::path::Path;

use super::session_requests::may_request_sessions;
use crate::agent_sessions::events::ServerStartRequest;
use crate::agent_sessions::server_tools::{
    list_text, log_text, named, starts_unasked, status_text, ServerAnswer, ServerCall, ServerCheckout, StartServerParams,
};
use crate::agent_sessions::transcript::SessionRecord;
use crate::plugins::dev_servers::commands::{list_dev_server_statuses, project_directory, start_in, stop_dev_server};
use crate::plugins::dev_servers::{process, registry, Checkout, DevServerStatus, ServerConfig, PLUGIN_ID};

/// Do `call` for `record`'s session, on its own project's servers only.
/// `record` is read again for every call, since the user can move or archive
/// the session, or change its mode. A start blocks for a few seconds.
pub(super) fn answer(record: &SessionRecord, call: &ServerCall) -> Result<ServerAnswer, String> {
    check_may_use(record)?;
    call.check_mode(record.permission_mode)?;
    check_plugin_on()?;
    let project = crate::core::project_store_local_key(&record.project)?;
    let configs = registry::list_configs(&project)?;
    let text = match call {
        ServerCall::Start(params) => return start(record, &project, named(&configs, &params.server)?, params),
        ServerCall::List => list_text(&configs, &list_dev_server_statuses(Some(project))?),
        ServerCall::Stop(params) => {
            let config = named(&configs, &params.server)?;
            status_text(config, &stop_dev_server(config.id.clone())?)
        }
        ServerCall::Log(params) => log_text(&process::get_log(&named(&configs, &params.server)?.id), params.lines),
    };
    Ok(ServerAnswer::Done(text))
}

fn check_plugin_on() -> Result<(), String> {
    if crate::core::is_app_plugin_enabled(PLUGIN_ID)? {
        return Ok(());
    }
    Err("The Dev Servers plugin is off. The user can turn it on in Settings > Plugins".into())
}

fn check_may_use(record: &SessionRecord) -> Result<(), String> {
    if !may_request_sessions(record) {
        return Err("An orchestrator directs this session, so it cannot use the dev servers here".into());
    }
    if record.archived {
        return Err("This session is archived, so it cannot use the dev servers".into());
    }
    Ok(())
}

/// Start `config` in the checkout `params` names, or ask for approval when
/// the session's mode needs it. One that already runs there is left alone,
/// so a repeated call changes nothing.
fn start(record: &SessionRecord, project: &str, config: &ServerConfig, params: &StartServerParams) -> Result<ServerAnswer, String> {
    let checkout = checkout_for(record, project, params.checkout)?;
    if let Some(status) = running(project, config)? {
        if process::checkout_of(&config.id).as_ref() == Some(&checkout) {
            return Ok(ServerAnswer::Done(status_text(config, &status)));
        }
        let place = status.checkout.unwrap_or_default();
        return Err(format!("'{}' is already running in {}. It runs once at a time", config.display_name(), place));
    }
    if starts_unasked(record.permission_mode) {
        return Ok(ServerAnswer::Done(status_text(config, &start_in(project, config, checkout)?)));
    }
    Ok(ServerAnswer::Ask(ServerStartRequest {
        request_id: uuid::Uuid::new_v4().to_string(),
        server_id: config.id.clone(),
        name: config.display_name(),
        command: config.command_line(),
        checkout: params.checkout,
        folder: checkout.folder_for(&config.subdirectory)?.to_string_lossy().into_owned(),
        reason: params.reason.trim().to_string(),
    }))
}

/// Start the server of `request`, which the user approved for `record`'s
/// session. Refused when it would not run what the card showed, because the
/// server or the session changed since. Returns its status, as text for the
/// agent. Its errors go to the user. Blocks for a few seconds.
pub(super) fn start_approved(record: &SessionRecord, request: &ServerStartRequest) -> Result<String, String> {
    check_may_use(record)?;
    check_plugin_on()?;
    let changed = || "The server or the session changed since the agent asked. Choose Not now, then start the server in the Servers panel.";
    let project = crate::core::project_store_local_key(&record.project)?;
    let configs = registry::list_configs(&project)?;
    let config = configs.iter().find(|config| config.id == request.server_id).ok_or_else(changed)?;
    let checkout = checkout_for(record, &project, request.checkout)?;
    let folder = checkout.folder_for(&config.subdirectory)?;
    if (config.display_name(), config.command_line()) != (request.name.clone(), request.command.clone()) || folder != Path::new(&request.folder) {
        return Err(changed().into());
    }
    if let Some(status) = running(&project, config)?.filter(|_| process::checkout_of(&config.id).as_ref() == Some(&checkout)) {
        return Ok(status_text(config, &status));
    }
    Ok(status_text(config, &start_in(&project, config, checkout)?))
}

/// Where a server runs for `record`'s session, given what was `asked`.
fn checkout_for(record: &SessionRecord, project: &str, asked: ServerCheckout) -> Result<Checkout, String> {
    let directory = project_directory(project)?;
    match asked {
        ServerCheckout::Main => Ok(Checkout::from(directory.as_str())),
        ServerCheckout::Session => Checkout::of_session(&directory, Path::new(&record.folder), record.runs_in_set()),
    }
}

/// The status of `config` while it runs.
fn running(project: &str, config: &ServerConfig) -> Result<Option<DevServerStatus>, String> {
    let statuses = list_dev_server_statuses(Some(project.to_string()))?;
    Ok(statuses.into_iter().find(|status| status.id == config.id && status.running))
}
