//! Ask Codex which models the signed-in account can use.
//!
//! [`read_codex_models`] starts `codex app-server` in a new private folder
//! ([`launch::private_check_folder`]), sends `initialize` and `model/list`, and ends the process. It
//! never starts a thread, so no project's settings are loaded.
//! [`app_server_call`] does the same for any one call, such as
//! `account/read`.
//!
//! [`read_cursor_models`] asks Cursor the same way: `cursor-agent acp` in
//! a new private folder, `initialize`, then `session/new`, whose reply
//! holds the model list, and the process ends. A session is the only place
//! ACP lists models. `cursor-agent models` prints other ids (such as
//! `gpt-5.3-codex-high`) than the parameterised ones `session/set_model`
//! takes, so it cannot be used. A session that never got a prompt is not
//! kept: a later `session/list` in the folder did not show it (checked
//! with 2026.10.22). It takes about 5 seconds.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::acp;
use super::choice::{codex_models, cursor_models, ModelChoice, ModelOption};
use super::codex::codex_args;
use super::cursor::cursor_args;
use super::launch::{self, AcpServers, EnvValue, LaunchSpec, REMOVED_ENV};
use super::mode::PermissionMode;

/// How long the whole exchange may take.
const LIST_TIMEOUT: Duration = Duration::from_secs(15);
/// How long Cursor may take to list its models. Its session start alone
/// takes about 5 seconds.
const CURSOR_LIST_TIMEOUT: Duration = Duration::from_secs(30);
const INITIALIZE_ID: u64 = 1;
const CALL_ID: u64 = 2;

/// The models Codex at `program` offers, with `env` set (a plan's
/// `CODEX_HOME`, from `setup::plan_env`), since the list depends on the
/// account. Errors when Codex does not answer in time or answers
/// `model/list` with an error.
pub async fn read_codex_models(program: PathBuf, env: Vec<(String, String)>) -> Result<Vec<ModelOption>, String> {
    let result = app_server_call(program, env, "model/list", LIST_TIMEOUT, "list its models").await?;
    Ok(codex_models(&result))
}

/// Start `codex app-server` from `program` in a new private folder, removed
/// afterwards,
/// without the variables sessions remove and with `env` set, send `initialize` and then
/// `method` with no parameters, and return the reply's `result`. The
/// process and everything it started end afterwards. Errors when Codex
/// does not answer within `limit` or answers with an error. `what` says
/// what the call does, as in "list its models", for the error messages.
pub(crate) async fn app_server_call(
    program: PathBuf,
    env: Vec<(String, String)>,
    method: &str,
    limit: Duration,
    what: &str,
) -> Result<Value, String> {
    // Held until the process has ended, then removed.
    let folder = launch::private_check_folder()?;
    let spec = LaunchSpec {
        program,
        args: codex_args(),
        cwd: folder.path().to_path_buf(),
        removed_env: REMOVED_ENV,
        resume: None,
        choice: ModelChoice::default(),
        // Unused: the call starts no thread.
        mode: PermissionMode::Ask,
        extra_env: env.into_iter().map(|(name, value)| (name, EnvValue(value))).collect(),
        // The caller checked the plan's folder and passes it in `env`.
        plan: None,
        // Unused: no thread starts, so the agent never reads them.
        instructions: String::new(),
        acp_mcp_servers: AcpServers::default(),
        auto_allow_servers: Vec::new(),
    };
    let mut child = launch::spawn_cli(&spec)?;
    let pid = child.id();
    let result = tokio::time::timeout(limit, exchange(&mut child, &spec.program, method, what)).await;
    if let Some(pid) = pid {
        launch::terminate_group(pid);
    }
    // `kill_on_drop` ends the CLI itself if the group signal missed it.
    drop(child);
    match result {
        Ok(result) => result,
        Err(_) => Err(format!("Codex did not {} in time", what)),
    }
}

async fn exchange(child: &mut tokio::process::Child, program: &Path, method: &str, what: &str) -> Result<Value, String> {
    let mut stdin = child.stdin.take().ok_or("Codex's input was not piped")?;
    let stdout = child.stdout.take().ok_or("Codex's output was not piped")?;
    let mut lines = BufReader::new(stdout).lines();
    let write = |message: Value| {
        let mut line = message.to_string();
        line.push('\n');
        line
    };
    let initialize = json!({ "jsonrpc": "2.0", "id": INITIALIZE_ID, "method": "initialize",
        "params": { "clientInfo": { "name": "automatic", "title": "Automatic", "version": env!("CARGO_PKG_VERSION") } } });
    stdin
        .write_all(write(initialize).as_bytes())
        .await
        .map_err(|e| format!("Could not write to {}: {}", program.display(), e))?;
    loop {
        let line = lines
            .next_line()
            .await
            .map_err(|e| format!("Could not read from {}: {}", program.display(), e))?
            .ok_or_else(|| format!("Codex closed its output before it could {}", what))?;
        // Codex also sends notifications and requests; only the two
        // replies matter here. A line that is not JSON is skipped.
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        match reply_id(&message) {
            Some(INITIALIZE_ID) => {
                reply_result(&message, "Codex", what)?;
                let next = write(json!({ "jsonrpc": "2.0", "method": "initialized" }))
                    + &write(json!({ "jsonrpc": "2.0", "id": CALL_ID, "method": method, "params": {} }));
                stdin
                    .write_all(next.as_bytes())
                    .await
                    .map_err(|e| format!("Could not write to {}: {}", program.display(), e))?;
            }
            Some(CALL_ID) => return reply_result(&message, "Codex", what).cloned(),
            _ => {}
        }
    }
}

/// The id of a reply. Requests from Codex carry a method and are not replies.
fn reply_id(message: &Value) -> Option<u64> {
    if message.get("method").is_some() {
        return None;
    }
    message.get("id").and_then(Value::as_u64)
}

fn reply_result<'a>(message: &'a Value, agent: &str, what: &str) -> Result<&'a Value, String> {
    if let Some(error) = message.get("error") {
        let text = error.get("message").and_then(Value::as_str).unwrap_or("unknown error");
        return Err(format!("{} could not {}: {}", agent, what, text));
    }
    Ok(message.get("result").unwrap_or(&Value::Null))
}

/// The models Cursor at `program` offers. See the module docs. Errors when
/// Cursor does not answer in time or refuses the session.
pub async fn read_cursor_models(program: PathBuf) -> Result<Vec<ModelOption>, String> {
    // Held until the process has ended, then removed.
    let folder = launch::private_check_folder()?;
    let cwd = folder.path().to_path_buf();
    let spec = LaunchSpec {
        program,
        args: cursor_args(),
        cwd: cwd.clone(),
        removed_env: REMOVED_ENV,
        resume: None,
        choice: ModelChoice::default(),
        // Unused: no prompt is sent.
        mode: PermissionMode::AcceptEdits,
        extra_env: Vec::new(),
        plan: None,
        instructions: String::new(),
        acp_mcp_servers: AcpServers::default(),
        auto_allow_servers: Vec::new(),
    };
    let mut child = launch::spawn_cli(&spec)?;
    let pid = child.id();
    let result = tokio::time::timeout(CURSOR_LIST_TIMEOUT, acp_session_models(&mut child, &spec.program, &cwd)).await;
    // `cursor-agent acp` does not exit when its input closes, so it is ended.
    if let Some(pid) = pid {
        launch::terminate_group(pid);
    }
    drop(child);
    match result {
        Ok(result) => result.map(|models| cursor_models(&models)),
        Err(_) => Err("Cursor did not list its models in time".into()),
    }
}

/// `initialize` and `session/new` in `cwd`, returning the reply's `models`.
async fn acp_session_models(child: &mut tokio::process::Child, program: &Path, cwd: &Path) -> Result<Value, String> {
    let what = "list its models";
    let mut stdin = child.stdin.take().ok_or("Cursor's input was not piped")?;
    let stdout = child.stdout.take().ok_or("Cursor's output was not piped")?;
    let mut lines = BufReader::new(stdout).lines();
    let line = |message: Value| format!("{}\n", message);
    stdin
        .write_all(line(acp::request(INITIALIZE_ID, "initialize", acp::initialize_params())).as_bytes())
        .await
        .map_err(|e| format!("Could not write to {}: {}", program.display(), e))?;
    loop {
        let text = lines
            .next_line()
            .await
            .map_err(|e| format!("Could not read from {}: {}", program.display(), e))?
            .ok_or_else(|| format!("Cursor closed its output before it could {}", what))?;
        let Ok(message) = serde_json::from_str::<Value>(&text) else { continue };
        match reply_id(&message) {
            Some(INITIALIZE_ID) => {
                reply_result(&message, "Cursor", what)?;
                let new = acp::request(CALL_ID, "session/new", json!({ "cwd": cwd.to_string_lossy(), "mcpServers": [] }));
                stdin
                    .write_all(line(new).as_bytes())
                    .await
                    .map_err(|e| format!("Could not write to {}: {}", program.display(), e))?;
            }
            Some(CALL_ID) => {
                let result = reply_result(&message, "Cursor", what)?;
                return Ok(result.get("models").cloned().unwrap_or(Value::Null));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for `cursor-agent` that writes its working folder to
    /// `marker`, then answers as the stub in `setup::test_cli` does.
    #[cfg(unix)]
    fn cursor_stub(dir: &Path, marker: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let script = format!(
            r#"#!/bin/sh
pwd > '{}'
while read -r line; do
  case "$line" in
    *'"method":"initialize"'*) echo '{{"jsonrpc":"2.0","id":1,"result":{{"protocolVersion":1}}}}' ;;
    *'"method":"session/new"'*) echo '{{"jsonrpc":"2.0","id":2,"result":{{"sessionId":"s","models":{{"currentModelId":"default[]","availableModels":[{{"modelId":"default[]","name":"Auto"}}]}}}}}}' ;;
  esac
done
"#,
            marker.display()
        );
        let path = dir.join("cursor-agent");
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_cursor_model_list_runs_in_a_private_folder_removed_afterwards() {
        let _home = crate::core::temp_test_home();
        let bin = tempfile::tempdir().unwrap();
        let marker = bin.path().join("cwd");
        let models = read_cursor_models(cursor_stub(bin.path(), &marker)).await.unwrap();
        assert_eq!(models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["default[]"]);
        let cwd = PathBuf::from(std::fs::read_to_string(&marker).unwrap().trim());
        let shared = std::env::temp_dir().canonicalize().unwrap();
        assert_ne!(cwd.canonicalize().unwrap_or_else(|_| cwd.clone()), shared, "never the shared temporary folder");
        let root = crate::agent_sessions::launch::check_folders_root().unwrap();
        assert!(cwd.starts_with(&root) || cwd.starts_with(root.canonicalize().unwrap()), "{} is not under {}", cwd.display(), root.display());
        assert!(!cwd.exists(), "the folder is removed once the list is read");
    }

    #[test]
    fn only_replies_have_a_reply_id() {
        assert_eq!(reply_id(&json!({ "id": 2, "result": {} })), Some(2));
        assert_eq!(reply_id(&json!({ "id": 2, "method": "item/fileChange/requestApproval" })), None);
        assert_eq!(reply_id(&json!({ "method": "thread/started" })), None);
    }

    #[test]
    fn an_error_reply_is_an_error() {
        assert!(reply_result(&json!({ "id": 2, "error": { "message": "nope" } }), "Codex", "list its models").is_err());
        assert!(reply_result(&json!({ "id": 2, "result": { "data": [] } }), "Codex", "list its models").is_ok());
    }
}
