//! The account each agent CLI is signed in to, for Settings > Coding agents.
//!
//! Claude Code reports it in `claude auth status --json`, which
//! [`super::setup::check_agent`] already runs. Codex reports it over its
//! app-server protocol (`account/read`), which [`read_codex_account`] asks
//! for only when the user opens Codex in Settings, never at session start.
//! Cursor reports it in `cursor-agent about --format json`, which
//! [`read_cursor_account`] runs on the same terms. Nothing here reads a
//! CLI's token files.
//!
//! The `parse_*` and `*_plan_label` functions are pure.

use std::path::PathBuf;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use super::launch::CLI_CHECK_LIMIT;
use super::model_list;
use super::usage::{codex_plan_usage, PlanUsage};

/// How long Codex may take to report its plan limits. It asks its server,
/// and took 4 seconds with 0.172.0.
const CODEX_USAGE_LIMIT: Duration = Duration::from_secs(30);

/// The account an agent CLI is signed in to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAccount {
    pub email: String,
    /// The organisation or workspace, when the CLI names one.
    pub organisation: Option<String>,
    /// The plan, as a label such as "Max (20x)" or "ChatGPT Plus".
    pub plan: Option<String>,
    /// When the sign-in expires, as the CLI gives it (ISO 8601).
    pub expires: Option<String>,
}

/// The account in `claude auth status --json` output. `None` when it is
/// signed out, names no email, or is not JSON.
pub fn parse_claude_account(stdout: &str) -> Option<AgentAccount> {
    let json: Value = serde_json::from_str(stdout.trim()).ok()?;
    if json.get("loggedIn").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let text = |key: &str| json.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    Some(AgentAccount {
        email: text("email")?.to_string(),
        organisation: text("orgName").map(str::to_string),
        plan: text("planTier").or_else(|| text("subscriptionType")).map(claude_plan_label),
        expires: text("loginExpiresAt").map(str::to_string),
    })
}

/// The `result` of Codex's `account/read`. `Ok(None)` when it is signed
/// out or signed in without an email, such as with an API key. An error
/// when the reply has no `account` field at all.
pub fn parse_codex_account(result: &Value) -> Result<Option<AgentAccount>, String> {
    let account = result
        .get("account")
        .ok_or_else(|| "Codex's account reply did not say which account it uses".to_string())?;
    if account.is_null() {
        return Ok(None);
    }
    let text = |key: &str| account.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let Some(email) = text("email") else {
        return Ok(None);
    };
    Ok(Some(AgentAccount {
        email: email.to_string(),
        organisation: text("workspaceName").map(str::to_string),
        plan: text("planType").map(codex_plan_label),
        expires: None,
    }))
}

/// The account in `cursor-agent about --format json` output: `userEmail`
/// and `subscriptionTier`, such as "Pro+", shown as Cursor gives it.
/// `None` when it names no email (signed out) or is not JSON.
pub fn parse_cursor_account(stdout: &str) -> Option<AgentAccount> {
    let json: Value = serde_json::from_str(stdout.trim()).ok()?;
    let text = |key: &str| json.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    Some(AgentAccount {
        email: text("userEmail")?.to_string(),
        organisation: None,
        plan: text("subscriptionTier").map(str::to_string),
        expires: None,
    })
}

/// A label for Claude's `planTier` or `subscriptionType`.
pub fn claude_plan_label(raw: &str) -> String {
    match raw {
        "max_20x" => "Max (20x)".into(),
        "max_5x" => "Max (5x)".into(),
        "max" => "Max".into(),
        "pro" => "Pro".into(),
        "team" => "Team".into(),
        "enterprise" => "Enterprise".into(),
        "free" => "Free".into(),
        other => title_case(other),
    }
}

/// A label for Codex's `planType`.
pub fn codex_plan_label(raw: &str) -> String {
    match raw {
        "plus" => "ChatGPT Plus".into(),
        "pro" => "ChatGPT Pro".into(),
        "edu" => "ChatGPT Edu".into(),
        "team" => "ChatGPT Team".into(),
        "business" => "ChatGPT Business".into(),
        "enterprise" => "ChatGPT Enterprise".into(),
        "free" => "ChatGPT Free".into(),
        other => title_case(other),
    }
}

/// `some_plan-name` as "Some Plan Name", for a plan this code does not know.
fn title_case(raw: &str) -> String {
    raw.split(|c: char| c == '_' || c == '-' || c.is_whitespace())
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Ask Codex at `program` which account it is signed in to. Runs
/// `codex app-server` in the temporary folder for at most
/// [`CLI_CHECK_LIMIT`], without the API keys sessions remove, with `env`
/// set (a plan's `CODEX_HOME`, from `setup::plan_env`), and ends it with
/// every process it started.
pub async fn read_codex_account(program: PathBuf, env: Vec<(String, String)>) -> Result<Option<AgentAccount>, String> {
    let result = model_list::app_server_call(program, env, "account/read", CLI_CHECK_LIMIT, "read its account").await?;
    parse_codex_account(&result)
}

/// Ask Codex at `program` for its plan limits and its account in one run,
/// on the terms of [`read_codex_account`]. An account that cannot be read
/// is left out, since the limits stand without it.
pub async fn read_codex_usage(program: PathBuf, env: Vec<(String, String)>) -> Result<PlanUsage, String> {
    let calls = ["account/read", "account/rateLimits/read"];
    let [account, limits] = model_list::app_server_calls(program, env, calls, CODEX_USAGE_LIMIT, "report its plan limits").await?;
    let account = account.and_then(|result| parse_codex_account(&result)).unwrap_or_else(|e| {
        eprintln!("[automatic] The Codex account could not be read with its plan limits: {}", e);
        None
    });
    codex_plan_usage(&limits?, account)
}

/// Ask Cursor at `program` which account it is signed in to, with
/// `cursor-agent about --format json`. Runs in a new private folder,
/// without the variables sessions remove, for at most [`CLI_CHECK_LIMIT`].
pub async fn read_cursor_account(program: PathBuf) -> Result<Option<AgentAccount>, String> {
    let output = tokio::task::spawn_blocking(move || {
        let folder = super::launch::private_check_folder()?;
        let mut command = crate::spawn_safe::safe_command_captured(&program);
        command.args(["about", "--format", "json"]).current_dir(folder.path());
        for name in super::launch::REMOVED_ENV {
            command.env_remove(name);
        }
        super::launch::output_within(command, CLI_CHECK_LIMIT, "the Cursor account check")
    })
    .await
    .map_err(|e| format!("Could not check the Cursor account: {}", e))??;
    if !output.status.success() {
        return Err("`cursor-agent about` failed".into());
    }
    Ok(parse_cursor_account(&String::from_utf8_lossy(&output.stdout)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_a_cursor_account_from_about() {
        let stdout = r#"{"cliVersion":"2026.10.22-27dcf5f","latestStatus":"update_available","latestVersion":"2026.12.15-99da7c2",
            "model":"Auto","subscriptionTier":"Pro+","osPlatform":"darwin","osArch":"arm64","userEmail":"you@example.com"}"#;
        assert_eq!(
            parse_cursor_account(stdout),
            Some(AgentAccount { email: "you@example.com".into(), organisation: None, plan: Some("Pro+".into()), expires: None })
        );
        assert_eq!(parse_cursor_account(r#"{"cliVersion":"x","userEmail":null}"#), None);
        assert_eq!(parse_cursor_account("not json"), None);
    }

    #[test]
    fn reads_a_claude_plan_account() {
        let stdout = r#"{"loggedIn":true,"authMethod":"claude.ai","email":"you@example.com","orgName":"Example Org",
            "orgId":"org-1","subscriptionType":"max","planTier":"max_20x","loginExpiresAt":"2027-01-05T00:00:00Z",
            "configDirectory":"/Users/you/.claude"}"#;
        assert_eq!(
            parse_claude_account(stdout),
            Some(AgentAccount {
                email: "you@example.com".into(),
                organisation: Some("Example Org".into()),
                plan: Some("Max (20x)".into()),
                expires: Some("2027-01-05T00:00:00Z".into()),
            })
        );
    }

    #[test]
    fn a_claude_account_without_a_tier_uses_the_subscription() {
        let stdout = r#"{"loggedIn":true,"authMethod":"claude.ai","email":"you@example.com","subscriptionType":"pro"}"#;
        let account = parse_claude_account(stdout).expect("an account");
        assert_eq!(account.plan.as_deref(), Some("Pro"));
        assert_eq!((account.organisation, account.expires), (None, None));
    }

    #[test]
    fn a_signed_out_or_damaged_claude_status_has_no_account() {
        assert_eq!(parse_claude_account(r#"{"loggedIn":false,"authMethod":"none"}"#), None);
        assert_eq!(parse_claude_account(r#"{"loggedIn":true,"authMethod":"console"}"#), None, "no email");
        assert_eq!(parse_claude_account(r#"{"loggedIn":true,"email":42}"#), None);
        assert_eq!(parse_claude_account("Not JSON"), None);
        assert_eq!(parse_claude_account(""), None);
    }

    #[test]
    fn reads_a_codex_chatgpt_account() {
        let result = json!({ "account": { "type": "chatgpt", "email": "you@example.com", "planType": "edu",
            "workspaceName": "Example Uni" }, "requiresOpenaiAuth": true });
        assert_eq!(
            parse_codex_account(&result),
            Ok(Some(AgentAccount {
                email: "you@example.com".into(),
                organisation: Some("Example Uni".into()),
                plan: Some("ChatGPT Edu".into()),
                expires: None,
            }))
        );
    }

    #[test]
    fn a_signed_out_codex_has_no_account() {
        assert_eq!(parse_codex_account(&json!({ "account": null, "requiresOpenaiAuth": true })), Ok(None));
        assert_eq!(parse_codex_account(&json!({ "account": { "type": "apiKey" } })), Ok(None));
    }

    #[test]
    fn a_damaged_codex_reply_is_an_error() {
        assert!(parse_codex_account(&json!({})).is_err());
        assert!(parse_codex_account(&Value::Null).is_err());
        assert!(parse_codex_account(&json!("account")).is_err());
    }

    #[test]
    fn labels_known_and_unknown_plans() {
        assert_eq!(claude_plan_label("max_5x"), "Max (5x)");
        assert_eq!(claude_plan_label("enterprise"), "Enterprise");
        assert_eq!(claude_plan_label("new_tier_x"), "New Tier X");
        assert_eq!(codex_plan_label("plus"), "ChatGPT Plus");
        assert_eq!(codex_plan_label("business"), "ChatGPT Business");
        assert_eq!(codex_plan_label("free"), "ChatGPT Free");
        assert_eq!(codex_plan_label("some-new_plan"), "Some New Plan");
    }
}
