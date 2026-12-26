//! Ask Codex which models the signed-in account can use.
//!
//! [`read_codex_models`] starts `codex app-server` in a new private folder
//! ([`launch::private_check_folder`]), sends `initialize` and `model/list`, and ends the process. It
//! never starts a thread, so no project's settings are loaded.
//! [`app_server_calls`] does the same for any calls, such as
//! `account/read`.
//!
//! [`read_cursor_models`] asks Cursor the same way: `cursor-agent acp` in
//! a new private folder, `initialize` with Cursor's parameterized model
//! picker turned on ([`acp::cursor_initialize_params`]), then
//! `cursor/list_available_models`, and the process ends. That call needs no
//! session and returns every model with its display name and its efforts.
//! `cursor-agent models` prints other ids (such as `gpt-5.3-codex-high`)
//! than the names ACP takes, so it cannot be used (checked with
//! 2026.10.22).
//!
//! [`read_claude_models`] starts Claude Code in its stream-json protocol in
//! a new private folder and sends only `initialize`, whose reply lists the
//! models. No message is sent, so no model runs and no quota is used.
//! [`read_claude_usage`] sends `get_usage` after it, for the plan limits,
//! on the same terms.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout};

use super::acp;
use super::choice::{claude_initialize_models, codex_models, cursor_models, ModelChoice, ModelOption};
use super::codex::codex_args;
use super::cursor::cursor_args;
use super::launch::{self, AcpServers, EnvValue, LaunchSpec, REMOVED_ENV};
use super::mode::PermissionMode;

/// How long the whole exchange may take.
const LIST_TIMEOUT: Duration = Duration::from_secs(15);
/// How long Cursor may take to list its models. Its start alone takes a
/// few seconds.
const CURSOR_LIST_TIMEOUT: Duration = Duration::from_secs(30);
/// How long Claude Code may take to answer `initialize`.
const CLAUDE_LIST_TIMEOUT: Duration = Duration::from_secs(20);
/// How long Claude Code may take to answer `get_usage`. It asks its server,
/// and took 8 seconds with 2.1.358.
const CLAUDE_USAGE_TIMEOUT: Duration = Duration::from_secs(40);
const INITIALIZE_ID: u64 = 1;
/// The id of the first call after `initialize`. The next ones count up.
const CALL_ID: u64 = 2;
/// The `request_id` of Claude Code's `initialize`.
const CLAUDE_INITIALIZE_ID: &str = "models-initialize";
/// The `request_id` of Claude Code's `get_usage`.
const CLAUDE_USAGE_ID: &str = "plan-usage";

/// The models Codex at `program` offers, with `env` set (a plan's
/// `CODEX_HOME`, from `setup::plan_env`), since the list depends on the
/// account. Errors when Codex does not answer in time or answers
/// `model/list` with an error.
pub async fn read_codex_models(program: PathBuf, env: Vec<(String, String)>) -> Result<Vec<ModelOption>, String> {
    let result = app_server_call(program, env, "model/list", LIST_TIMEOUT, "list its models").await?;
    Ok(codex_models(&result))
}

/// [`app_server_calls`] for the one call `method`.
pub(crate) async fn app_server_call(
    program: PathBuf,
    env: Vec<(String, String)>,
    method: &str,
    limit: Duration,
    what: &str,
) -> Result<Value, String> {
    let [result] = app_server_calls(program, env, [method], limit, what).await?;
    result
}

/// Start `codex app-server` from `program` in a new private folder, removed
/// afterwards, without the variables sessions remove and with `env` set,
/// send `initialize` and then each of `methods` with no parameters, and
/// return each reply's `result` in the same order, or the error Codex
/// answered it with. The process and everything it started end afterwards.
/// Errors when Codex does not answer them all within `limit`. `what` says
/// what the calls do, as in "list its models", for the error messages.
pub(crate) async fn app_server_calls<const N: usize>(
    program: PathBuf,
    env: Vec<(String, String)>,
    methods: [&str; N],
    limit: Duration,
    what: &str,
) -> Result<[Result<Value, String>; N], String> {
    let late = format!("Codex did not {} in time", what);
    in_private_folder(private_spec(program, codex_args(), env), limit, late, |stdin, stdout, program, _| async move {
        exchange(stdin, stdout, &program, methods, what).await
    })
    .await
}

/// A launch of `program` with `args` in no folder yet, without the
/// variables sessions remove and with `env` set. [`in_private_folder`]
/// sets the folder. Nothing in it starts a session: no mode, model,
/// instructions or MCP servers.
pub(super) fn private_spec(program: PathBuf, args: Vec<String>, env: Vec<(String, String)>) -> LaunchSpec {
    LaunchSpec {
        program,
        args,
        cwd: PathBuf::new(),
        removed_env: REMOVED_ENV,
        resume: None,
        choice: ModelChoice::default(),
        // Unused: no session starts.
        mode: PermissionMode::Ask,
        extra_env: env.into_iter().map(|(name, value)| (name, EnvValue(value))).collect(),
        // The caller checked the plan's folder and passes it in `env`.
        plan: None,
        // Unused: no session starts, so the agent never reads them.
        instructions: String::new(),
        acp_mcp_servers: AcpServers::default(),
        auto_allow_servers: Vec::new(),
        paused: false,
    }
}

/// Start `spec` in a new private folder, removed afterwards, and run `talk`
/// with the CLI's input, its output, the program and the folder. Its error
/// output is read and dropped, so a CLI that logs a lot is never held up. The
/// process and everything it started end afterwards, since some CLIs do
/// not exit when their input closes. Errors with `late` when `talk` takes
/// longer than `limit`.
async fn in_private_folder<T, F, Fut>(mut spec: LaunchSpec, limit: Duration, late: String, talk: F) -> Result<T, String>
where
    F: FnOnce(ChildStdin, ChildStdout, PathBuf, PathBuf) -> Fut,
    Fut: Future<Output = Result<T, String>>,
{
    let mut cli = PrivateCli::start(&mut spec)?;
    let stdin = cli.child.stdin.take().ok_or("The CLI's input was not piped")?;
    let stdout = cli.child.stdout.take().ok_or("The CLI's output was not piped")?;
    let mut stderr = cli.child.stderr.take().ok_or("The CLI's error output was not piped")?;
    let mut nowhere = tokio::io::sink();
    let drain = async {
        // Closed or unreadable error output changes nothing: `talk` decides.
        let _ = tokio::io::copy(&mut stderr, &mut nowhere).await;
        std::future::pending::<std::convert::Infallible>().await
    };
    let talk = tokio::time::timeout(limit, talk(stdin, stdout, spec.program.clone(), spec.cwd.clone()));
    tokio::select! {
        result = talk => result.unwrap_or(Err(late)),
        never = drain => match never {},
    }
}

/// A CLI running in a private folder of its own. Dropping it ends the
/// process and everything it started, then removes the folder.
struct PrivateCli {
    pid: Option<u32>,
    // Dropped before the folder. `kill_on_drop` ends the CLI itself if the
    // group signal missed it.
    child: Child,
    _folder: tempfile::TempDir,
}

impl PrivateCli {
    /// Start `spec` in a new private folder, which becomes its `cwd`.
    fn start(spec: &mut LaunchSpec) -> Result<Self, String> {
        let folder = launch::private_check_folder()?;
        spec.cwd = folder.path().to_path_buf();
        let child = launch::spawn_cli(spec)?;
        Ok(Self { pid: child.id(), child, _folder: folder })
    }
}

impl Drop for PrivateCli {
    fn drop(&mut self) {
        if let Some(pid) = self.pid {
            launch::terminate_group(pid);
        }
    }
}

/// The most output [`output_in_private_folder`] reads.
const MAX_OUTPUT: u64 = 64 * 1024;

/// Start `spec` as [`in_private_folder`] does, write `input` to it, close
/// its input, and return what it printed once it has exited. Errors with
/// `late` when that takes longer than `limit`, and when the CLI exits with
/// a failure or prints more than [`MAX_OUTPUT`]. No error quotes what the
/// CLI printed, since that can hold `input`.
pub(super) async fn output_in_private_folder(mut spec: LaunchSpec, limit: Duration, late: String, input: String) -> Result<String, String> {
    let mut cli = PrivateCli::start(&mut spec)?;
    let mut stdin = cli.child.stdin.take().ok_or("The CLI's input was not piped")?;
    let stdout = cli.child.stdout.take().ok_or("The CLI's output was not piped")?;
    let mut stderr = cli.child.stderr.take().ok_or("The CLI's error output was not piped")?;
    let program = spec.program.display();
    let work = async {
        // Each block owns its pipe, so the pipe closes when the block ends.
        let write = async move { stdin.write_all(input.as_bytes()).await };
        let read = async move {
            let mut bytes = Vec::new();
            stdout.take(MAX_OUTPUT + 1).read_to_end(&mut bytes).await.map(|_| bytes)
        };
        // Read and dropped, so a CLI that logs a lot is never held up.
        let mut nowhere = tokio::io::sink();
        let drain = tokio::io::copy(&mut stderr, &mut nowhere);
        let (written, read, _) = tokio::join!(write, read, drain);
        let status = cli.child.wait().await.map_err(|e| format!("Could not wait for {}: {}", program, e))?;
        // First, since a CLI that fails early also breaks the write.
        if !status.success() {
            return Err(format!("{} failed ({})", program, status));
        }
        written.map_err(|e| format!("Could not write to {}: {}", program, e))?;
        let bytes = read.map_err(|e| format!("Could not read from {}: {}", program, e))?;
        if bytes.len() as u64 > MAX_OUTPUT {
            return Err(format!("{} printed too much", program));
        }
        String::from_utf8(bytes).map_err(|_| format!("{} did not print text", program))
    };
    tokio::time::timeout(limit, work).await.unwrap_or(Err(late))
}

/// Send `initialize`, then `methods`, and collect their replies, which may
/// come in any order.
async fn exchange<const N: usize>(
    mut stdin: ChildStdin,
    stdout: ChildStdout,
    program: &Path,
    methods: [&str; N],
    what: &str,
) -> Result<[Result<Value, String>; N], String> {
    let mut replies: [Option<Result<Value, String>>; N] = std::array::from_fn(|_| None);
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
        // Codex also sends notifications and requests; only the replies
        // matter here. A line that is not JSON is skipped.
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        match reply_id(&message) {
            Some(INITIALIZE_ID) => {
                reply_result(&message, "Codex", what)?;
                let mut next = write(json!({ "jsonrpc": "2.0", "method": "initialized" }));
                for (id, method) in (CALL_ID..).zip(methods) {
                    next += &write(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": {} }));
                }
                stdin
                    .write_all(next.as_bytes())
                    .await
                    .map_err(|e| format!("Could not write to {}: {}", program.display(), e))?;
            }
            Some(id) => {
                let call = id.checked_sub(CALL_ID).and_then(|i| usize::try_from(i).ok());
                if let Some(reply) = call.and_then(|i| replies.get_mut(i)) {
                    *reply = Some(reply_result(&message, "Codex", what).cloned());
                }
            }
            None => {}
        }
        if replies.iter().all(Option::is_some) {
            return Ok(replies.map(|reply| reply.expect("every reply was just checked")));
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
/// Cursor does not answer in time or answers with an error.
pub async fn read_cursor_models(program: PathBuf) -> Result<Vec<ModelOption>, String> {
    let late = "Cursor did not list its models in time".to_string();
    let spec = private_spec(program, cursor_args(), Vec::new());
    let result = in_private_folder(spec, CURSOR_LIST_TIMEOUT, late, |stdin, stdout, program, _| async move {
        acp_list_models(stdin, stdout, &program).await
    })
    .await?;
    Ok(cursor_models(&result))
}

/// `initialize` with the parameterized model picker, then
/// `cursor/list_available_models`, returning the reply's `result`.
async fn acp_list_models(mut stdin: ChildStdin, stdout: ChildStdout, program: &Path) -> Result<Value, String> {
    let what = "list its models";
    let mut lines = BufReader::new(stdout).lines();
    let line = |message: Value| format!("{}\n", message);
    stdin
        .write_all(line(acp::request(INITIALIZE_ID, "initialize", acp::cursor_initialize_params())).as_bytes())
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
                let list = acp::request(CALL_ID, acp::CURSOR_LIST_MODELS, json!({}));
                stdin
                    .write_all(line(list).as_bytes())
                    .await
                    .map_err(|e| format!("Could not write to {}: {}", program.display(), e))?;
            }
            Some(CALL_ID) => return reply_result(&message, "Cursor", what).cloned(),
            _ => {}
        }
    }
}

/// The models Claude Code at `program` offers, with `env` set (a plan's
/// `CLAUDE_CONFIG_DIR`, from `setup::plan_env`), since the list depends on
/// the account. See the module docs. Errors when Claude Code does not
/// answer in time or answers `initialize` with an error.
pub async fn read_claude_models(program: PathBuf, env: Vec<(String, String)>) -> Result<Vec<ModelOption>, String> {
    let late = "Claude Code did not list its models in time".to_string();
    let spec = private_spec(program, claude_list_args(), env);
    let requests = [(CLAUDE_INITIALIZE_ID, "initialize")];
    let response = in_private_folder(spec, CLAUDE_LIST_TIMEOUT, late, |stdin, stdout, program, _| async move {
        claude_control(stdin, stdout, &program, &requests, "list its models").await
    })
    .await?;
    Ok(claude_initialize_models(&response))
}

/// Claude Code's `get_usage` reply from `program`, with `env` set (a plan's
/// `CLAUDE_CONFIG_DIR`, from `setup::plan_env`). See the module docs.
/// Errors when Claude Code does not answer in time or answers with an error.
pub(super) async fn read_claude_usage(program: PathBuf, env: Vec<(String, String)>) -> Result<Value, String> {
    let late = "Claude Code did not report its plan limits in time".to_string();
    let requests = [(CLAUDE_INITIALIZE_ID, "initialize"), (CLAUDE_USAGE_ID, "get_usage")];
    in_private_folder(private_spec(program, claude_list_args(), env), CLAUDE_USAGE_TIMEOUT, late, |stdin, stdout, program, _| async move {
        claude_control(stdin, stdout, &program, &requests, "report its plan limits").await
    })
    .await
}

/// The arguments that start Claude Code for [`read_claude_models`] and
/// [`read_claude_usage`]: the
/// stream-json protocol, the user's settings only, none of their MCP
/// servers, and no hooks, so nothing of the user's or a plugin's runs in
/// the check folder. No permission flags: no tool ever runs. The list is
/// the same as a session's (checked with 2.1.332).
fn claude_list_args() -> Vec<String> {
    [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--setting-sources",
        "user",
        "--strict-mcp-config",
        "--settings",
        r#"{"disableAllHooks":true}"#,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// Send Claude Code each control request in `requests`, as its
/// `request_id` and subtype, and return the `response` of the last one's
/// reply. An error reply to any of them is an error. `what` says what the
/// requests do, as in "list its models".
async fn claude_control(
    mut stdin: ChildStdin,
    stdout: ChildStdout,
    program: &Path,
    requests: &[(&str, &str)],
    what: &str,
) -> Result<Value, String> {
    let lines: String = requests
        .iter()
        .map(|(id, subtype)| format!("{}\n", json!({ "type": "control_request", "request_id": id, "request": { "subtype": subtype } })))
        .collect();
    let last = requests.last().map(|(id, _)| *id).ok_or("No request to send to Claude Code")?;
    stdin
        .write_all(lines.as_bytes())
        .await
        .map_err(|e| format!("Could not write to {}: {}", program.display(), e))?;
    let mut lines = BufReader::new(stdout).lines();
    loop {
        let text = lines
            .next_line()
            .await
            .map_err(|e| format!("Could not read from {}: {}", program.display(), e))?
            .ok_or_else(|| format!("Claude Code closed its output before it could {}", what))?;
        // Claude also sends `system` messages; only the replies matter.
        let Ok(message) = serde_json::from_str::<Value>(&text) else { continue };
        for (id, _) in requests {
            match claude_reply(&message, id, what) {
                Some(Ok(_)) if *id != last => {}
                Some(reply) => return reply,
                None => {}
            }
        }
    }
}

/// The `response` of `message` when it answers the control request `id`, or
/// the error it gives. `None` for any other message.
fn claude_reply(message: &Value, id: &str, what: &str) -> Option<Result<Value, String>> {
    if message.get("type").and_then(Value::as_str) != Some("control_response") {
        return None;
    }
    let response = message.get("response")?;
    if response.get("request_id").and_then(Value::as_str) != Some(id) {
        return None;
    }
    if response.get("subtype").and_then(Value::as_str) != Some("success") {
        let reason = response.get("error").and_then(Value::as_str).unwrap_or("unknown error");
        return Some(Err(format!("Claude Code could not {}: {}", what, reason)));
    }
    Some(Ok(response.get("response").cloned().unwrap_or(Value::Null)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Write `script` to `dir/name` and make it runnable.
    #[cfg(unix)]
    fn stub(dir: &Path, name: &str, script: String) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// A stand-in for `cursor-agent` that writes its working folder to
    /// `marker` and each line it reads to `input`. It lists one model only
    /// when `initialize` asked for the parameterized model picker.
    #[cfg(unix)]
    fn cursor_stub(dir: &Path, marker: &Path, input: &Path) -> PathBuf {
        let script = format!(
            r#"#!/bin/sh
pwd > '{}'
while read -r line; do
  echo "$line" >> '{}'
  case "$line" in
    *'"parameterizedModelPicker":true'*) echo '{{"jsonrpc":"2.0","id":1,"result":{{"protocolVersion":1}}}}' ;;
    *'"method":"initialize"'*) echo '{{"jsonrpc":"2.0","id":1,"error":{{"code":-32602,"message":"no picker flag"}}}}' ;;
    *'"method":"cursor/list_available_models"'*) echo '{{"jsonrpc":"2.0","id":2,"result":{{"models":[{{"value":"default","name":"Auto","configOptions":[]}},{{"value":"gpt-6.2-sol","name":"GPT-6.2 Sol","configOptions":[{{"id":"reasoning","category":"thought_level","currentValue":"high","options":[{{"value":"low"}},{{"value":"high"}}]}}]}}]}}}}' ;;
  esac
done
"#,
            marker.display(),
            input.display()
        );
        stub(dir, "cursor-agent", script)
    }

    /// Check that `cwd` was a private check folder and is gone now.
    fn assert_removed_private_folder(cwd: &Path) {
        let shared = std::env::temp_dir().canonicalize().unwrap();
        assert_ne!(cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf()), shared, "never the shared temporary folder");
        let root = crate::agent_sessions::launch::check_folders_root().unwrap();
        assert!(cwd.starts_with(&root) || cwd.starts_with(root.canonicalize().unwrap()), "{} is not under {}", cwd.display(), root.display());
        assert!(!cwd.exists(), "the folder is removed once the list is read");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_cursor_model_list_runs_in_a_private_folder_removed_afterwards() {
        let _home = crate::core::temp_test_home();
        let bin = tempfile::tempdir().unwrap();
        let marker = bin.path().join("cwd");
        let input = bin.path().join("input");
        let models = read_cursor_models(cursor_stub(bin.path(), &marker, &input)).await.unwrap();
        assert_eq!(models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["default", "gpt-6.2-sol"]);
        assert_eq!(models[1].efforts, vec!["low", "high"]);
        assert_eq!(models[1].default_effort.as_deref(), Some("high"));
        let sent = std::fs::read_to_string(&input).unwrap();
        assert!(!sent.contains("session/new"), "no session is started: {}", sent);
        let cwd = PathBuf::from(std::fs::read_to_string(&marker).unwrap().trim());
        assert_removed_private_folder(&cwd);
    }

    /// A stand-in for `claude` that writes its working folder to `marker`,
    /// its plan folder to `plan`, and answers `initialize` after a `system`
    /// message, as Claude Code does.
    #[cfg(unix)]
    fn claude_stub(dir: &Path, marker: &Path, plan: &Path) -> PathBuf {
        let script = format!(
            r#"#!/bin/sh
pwd > '{}'
echo "${{CLAUDE_CONFIG_DIR:-none}}" > '{}'
while read -r line; do
  case "$line" in
    *'"subtype":"initialize"'*)
      echo '{{"type":"system","subtype":"hook_started"}}'
      echo 'not json'
      echo '{{"type":"control_response","response":{{"subtype":"success","request_id":"other","response":{{}}}}}}'
      echo '{{"type":"control_response","response":{{"subtype":"success","request_id":"models-initialize","response":{{"models":[{{"value":"default","resolvedModel":"claude-opus-5-5","displayName":"Default (recommended)"}},{{"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Opus 5.5","supportsEffort":true,"supportedEffortLevels":["low","max"]}}]}}}}}}' ;;
  esac
done
"#,
            marker.display(),
            plan.display()
        );
        stub(dir, "claude", script)
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_claude_model_list_runs_in_a_private_folder_with_the_plan() {
        let _home = crate::core::temp_test_home();
        let bin = tempfile::tempdir().unwrap();
        let marker = bin.path().join("cwd");
        let plan = bin.path().join("plan");
        let env = vec![("CLAUDE_CONFIG_DIR".to_string(), "/plans/work".to_string())];
        let models = read_claude_models(claude_stub(bin.path(), &marker, &plan), env).await.unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "opus");
        assert!(models[0].is_default);
        assert_eq!(models[0].efforts, vec!["low", "max"]);
        assert_eq!(std::fs::read_to_string(&plan).unwrap().trim(), "/plans/work");
        let cwd = PathBuf::from(std::fs::read_to_string(&marker).unwrap().trim());
        assert_removed_private_folder(&cwd);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_claude_that_closes_its_output_is_an_error() {
        let _home = crate::core::temp_test_home();
        let bin = tempfile::tempdir().unwrap();
        let program = stub(bin.path(), "claude", "#!/bin/sh\nexit 0\n".to_string());
        let err = read_claude_models(program, Vec::new()).await.unwrap_err();
        assert!(err.contains("closed its output"), "{}", err);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_cli_that_logs_more_than_a_pipe_holds_still_answers() {
        let _home = crate::core::temp_test_home();
        let bin = tempfile::tempdir().unwrap();
        let script = r#"#!/bin/sh
head -c 1000000 /dev/zero >&2
while read -r line; do
  case "$line" in
    *'"subtype":"get_usage"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"plan-usage","response":{"answered":true}}}' ;;
  esac
done
"#;
        let program = stub(bin.path(), "claude", script.to_string());
        assert_eq!(read_claude_usage(program, Vec::new()).await.unwrap(), json!({ "answered": true }));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_error_reply_to_any_request_is_an_error() {
        let _home = crate::core::temp_test_home();
        let bin = tempfile::tempdir().unwrap();
        let script = r#"#!/bin/sh
while read -r line; do
  case "$line" in
    *'"subtype":"initialize"'*) echo '{"type":"control_response","response":{"subtype":"error","request_id":"models-initialize","error":"not today"}}' ;;
  esac
done
"#;
        let program = stub(bin.path(), "claude", script.to_string());
        let err = read_claude_usage(program, Vec::new()).await.unwrap_err();
        assert_eq!(err, "Claude Code could not report its plan limits: not today");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_cli_that_closes_its_input_and_fails_reports_its_exit_at_once() {
        let _home = crate::core::temp_test_home();
        let bin = tempfile::tempdir().unwrap();
        let program = stub(bin.path(), "claude", "#!/bin/sh\nexec 0<&-\nexit 3\n".to_string());
        // More than a pipe holds, so the write fails when the input closes.
        let input = "x".repeat(4 * 1024 * 1024);
        let started = std::time::Instant::now();
        let spec = private_spec(program, Vec::new(), Vec::new());
        let err = output_in_private_folder(spec, Duration::from_secs(60), "late".into(), input).await.unwrap_err();
        assert!(err.contains("failed (exit status: 3)"), "{}", err);
        assert!(started.elapsed() < Duration::from_secs(30), "it does not wait for the limit");
    }

    #[test]
    fn the_claude_model_read_loads_no_hooks_mcp_servers_or_project_settings() {
        let args = claude_list_args();
        let after = |flag: &str| args.iter().position(|a| a == flag).map(|i| args[i + 1].as_str());
        assert_eq!(after("--setting-sources"), Some("user"));
        assert_eq!(after("--settings"), Some(r#"{"disableAllHooks":true}"#));
        assert!(args.iter().any(|a| a == "--strict-mcp-config"));
        assert!(!args.iter().any(|a| a.contains("permission") || a.contains("dangerously")), "{:?}", args);
    }

    #[test]
    fn claudes_initialize_reply_is_found_among_its_messages() {
        let ok = json!({ "type": "control_response", "response": { "subtype": "success", "request_id": CLAUDE_INITIALIZE_ID, "response": { "models": [] } } });
        let read = |message: &Value| claude_reply(message, CLAUDE_INITIALIZE_ID, "list its models");
        assert_eq!(read(&ok), Some(Ok(json!({ "models": [] }))));
        assert_eq!(claude_reply(&ok, CLAUDE_USAGE_ID, "report its plan limits"), None, "another request's reply");
        let refused = json!({ "type": "control_response", "response": { "subtype": "error", "request_id": CLAUDE_INITIALIZE_ID, "error": "nope" } });
        assert!(matches!(read(&refused), Some(Err(e)) if e.contains("nope")));
        assert_eq!(read(&json!({ "type": "system" })), None);
        assert_eq!(read(&json!({ "type": "control_response", "response": { "request_id": "x" } })), None);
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
