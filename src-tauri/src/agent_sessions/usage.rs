//! Plan limits and context use, in one shape for every agent.
//!
//! Each CLI reports usage its own way. The functions here turn those
//! payloads into [`UsageLimit`] and [`ContextUsage`], with no I/O, so the
//! protocols only decide when to ask. Every field is read as optional: the
//! payloads are not formally documented and may change.
//!
//! - Claude Code answers the `get_usage` control request with
//!   `rate_limits.limits`, a graded list of every limit, beside the raw
//!   windows (`five_hour`, `seven_day` and so on). `get_context_usage`
//!   answers with `totalTokens`, `maxTokens` and `categories`, one entry
//!   per part of the context, such as the system prompt or skills.
//! - Codex answers `account/rateLimits/read`, and sends
//!   `account/rateLimits/updated`, with one snapshot per limit id. Each has
//!   a `primary` and `secondary` window. `thread/tokenUsage/updated` carries
//!   the last turn's tokens and the model's context window. Codex does not
//!   say what fills the context, so its parts are the last turn's cached
//!   input, new input and output.
//! - Cursor (`cursor-agent acp`) reports no plan limits and no context use,
//!   so its sessions send no usage events. The GUI says so instead of
//!   waiting for a reading.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::account::AgentAccount;

/// At or above this percent a limit shows in the warning colour.
const WARNING_PERCENT: f64 = 75.0;
/// At or above this percent a limit shows in the danger colour.
const DANGER_PERCENT: f64 = 90.0;
/// The id of Codex's main limit. Any other covers only part of the work.
const CODEX_MAIN_LIMIT: &str = "codex";

/// Window lengths in minutes, for the limits whose length is fixed.
const FIVE_HOUR_MINUTES: u64 = 5 * 60;
const DAY_MINUTES: u64 = 24 * 60;
const WEEK_MINUTES: u64 = 7 * DAY_MINUTES;

/// How close a limit is to running out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UsageSeverity {
    Normal,
    Warning,
    Danger,
}

impl UsageSeverity {
    fn from_percent(percent: f64) -> Self {
        if percent >= DANGER_PERCENT {
            Self::Danger
        } else if percent >= WARNING_PERCENT {
            Self::Warning
        } else {
            Self::Normal
        }
    }

    /// A severity the CLI reported. Anything other than normal or warning
    /// is read as danger, so a new "blocked" state is never shown as calm.
    fn from_cli(name: &str) -> Self {
        match name {
            "normal" | "" => Self::Normal,
            "warning" => Self::Warning,
            _ => Self::Danger,
        }
    }
}

/// One plan limit, such as the 5-hour or weekly window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageLimit {
    /// A short name, such as "Weekly" or "Weekly · Fable".
    pub label: String,
    /// How much of the limit is used, 0 to 100.
    pub percent: f64,
    /// When the window resets, in Unix seconds.
    pub resets_at: Option<i64>,
    /// How long the window lasts, in minutes, such as 10080 for a week. `None`
    /// when the length is not fixed or the CLI did not say.
    pub window_minutes: Option<u64>,
    pub severity: UsageSeverity,
    /// The model the limit applies to, such as "Fable". `None` for a limit
    /// that covers every model.
    pub model: Option<String>,
}

impl UsageLimit {
    /// The severity is the higher of the CLI's own and the percent's.
    fn new(label: String, percent: f64, resets_at: Option<i64>, window_minutes: Option<u64>, cli_severity: Option<&str>) -> Self {
        let percent = percent.clamp(0.0, 100.0);
        let severity = UsageSeverity::from_percent(percent).max(cli_severity.map_or(UsageSeverity::Normal, UsageSeverity::from_cli));
        Self {
            label,
            percent,
            resets_at,
            window_minutes,
            severity,
            model: None,
        }
    }
}

/// How full the session's context window is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsage {
    pub used_tokens: u64,
    pub max_tokens: u64,
    /// What the used tokens are made of, in the order the CLI gave them.
    /// Empty when the CLI gave no breakdown. Free space is not a part: it
    /// is `max_tokens` minus `used_tokens`.
    /// Saved records from before this field existed have none, and load as empty.
    #[serde(default)]
    pub parts: Vec<ContextPart>,
    /// The token count at which the CLI compacts the conversation, when it
    /// compacts on its own.
    pub auto_compact_at: Option<u64>,
}

/// One part of the context, such as "System tools" or "Messages".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextPart {
    /// The name the CLI gave the part, shown as it arrives.
    pub label: String,
    pub tokens: u64,
    pub kind: ContextPartKind,
}

/// How a part counts against the context window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ContextPartKind {
    /// In the context now.
    Used,
    /// Available to load, such as deferred tools. Not in the context yet.
    Deferred,
    /// Kept free by the CLI, such as the space it reserves for compacting.
    Reserved,
}

/// How much of one plan is used, as Tools > Usage shows it. Read by
/// [`super::setup::read_plan_usage`] with no session.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanUsage {
    /// The plan's name, when the CLI gives it with the limits.
    pub plan: Option<String>,
    /// The account, when it was read with the limits. `None` for Claude
    /// Code, whose account comes with its setup check.
    pub account: Option<AgentAccount>,
    /// Empty when the CLI says the plan has no limits, or never reports any.
    pub limits: Vec<UsageLimit>,
}

/// The plan usage in Claude's `get_usage` reply. A plan that Claude says
/// has no limits gets an empty list. Any other reply with no readable limit
/// is an error, so it never passes for an unused plan.
pub fn claude_plan_usage(response: &Value) -> Result<PlanUsage, String> {
    if let Some((plan, limits)) = claude_limits(response) {
        return Ok(PlanUsage { plan, account: None, limits });
    }
    if response.get("rate_limits_available").and_then(Value::as_bool) == Some(false) {
        let plan = str_at(response, "subscription_type").map(plan_label);
        return Ok(PlanUsage { plan, account: None, limits: Vec::new() });
    }
    Err("Claude Code did not report its plan limits".into())
}

/// The plan name and limits from Claude's `get_usage` reply. `None` when
/// the reply holds no limits Automatic can read.
pub fn claude_limits(response: &Value) -> Option<(Option<String>, Vec<UsageLimit>)> {
    let rate_limits = response.get("rate_limits").unwrap_or(&Value::Null);
    let listed: Vec<UsageLimit> = rate_limits
        .get("limits")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(claude_limit).collect())
        .unwrap_or_default();
    // Without the graded list, read the raw windows.
    let limits = if listed.is_empty() { claude_windows(rate_limits) } else { listed };
    if limits.is_empty() {
        return None;
    }
    let plan = str_at(response, "subscription_type").map(plan_label);
    Some((plan, limits))
}

fn claude_limit(limit: &Value) -> Option<UsageLimit> {
    let percent = limit
        .get("percent_precise")
        .and_then(Value::as_f64)
        .or_else(|| limit.get("percent").and_then(Value::as_f64))?;
    let window = str_at(limit, "group").or_else(|| str_at(limit, "kind"))?;
    // A month is not a fixed length, so its window is not timed.
    let (base, window_minutes) = match window {
        "weekly" | "weekly_all" => ("Weekly".to_string(), Some(WEEK_MINUTES)),
        "session" | "five_hour" => ("5-hour".to_string(), Some(FIVE_HOUR_MINUTES)),
        "daily" => ("Daily".to_string(), Some(DAY_MINUTES)),
        "monthly" => ("Monthly".to_string(), None),
        other => (humanise(other), None),
    };
    // Kept apart from the label, so the UI can show the limit only for its model.
    let model = limit
        .pointer("/scope/model/display_name")
        .and_then(Value::as_str)
        .filter(|model| !model.is_empty())
        .map(str::to_string);
    let label = match &model {
        Some(model) => format!("{} · {}", base, model),
        None => base,
    };
    let resets_at = str_at(limit, "resets_at").and_then(parse_time);
    let mut usage = UsageLimit::new(label, percent, resets_at, window_minutes, str_at(limit, "severity"));
    usage.model = model;
    Some(usage)
}

/// The raw windows in Claude's `rate_limits`, for a reply with no
/// `limits` list. Only the windows Automatic can name are read.
fn claude_windows(rate_limits: &Value) -> Vec<UsageLimit> {
    const WINDOWS: [(&str, &str, u64); 4] = [
        ("five_hour", "5-hour", FIVE_HOUR_MINUTES),
        ("seven_day", "Weekly", WEEK_MINUTES),
        ("seven_day_opus", "Weekly · Opus", WEEK_MINUTES),
        ("seven_day_sonnet", "Weekly · Sonnet", WEEK_MINUTES),
    ];
    WINDOWS
        .iter()
        .filter_map(|(key, label, minutes)| {
            let window = rate_limits.get(*key)?;
            let percent = window
                .get("utilization_precise")
                .and_then(Value::as_f64)
                .or_else(|| window.get("utilization").and_then(Value::as_f64))?;
            let resets_at = str_at(window, "resets_at").and_then(parse_time);
            Some(UsageLimit::new(label.to_string(), percent, resets_at, Some(*minutes), None))
        })
        .collect()
}

/// The context use from Claude's `get_context_usage` reply.
pub fn claude_context(response: &Value) -> Option<ContextUsage> {
    let mut usage = context(response.get("totalTokens")?.as_u64()?, response.get("maxTokens")?.as_u64()?)?;
    usage.parts = response
        .get("categories")
        .and_then(Value::as_array)
        .map(|categories| categories.iter().filter_map(claude_part).collect())
        .unwrap_or_default();
    let auto_compact = response.get("isAutoCompactEnabled").and_then(Value::as_bool) == Some(true);
    usage.auto_compact_at = auto_compact
        .then(|| response.get("autoCompactThreshold").and_then(Value::as_u64))
        .flatten()
        .filter(|threshold| *threshold > 0);
    Some(usage)
}

/// One of Claude's context categories. Free space is skipped, since the
/// UI works it out. An entry of a kind Automatic does not know is skipped
/// too, so a new kind never shows as a wrong number.
fn claude_part(category: &Value) -> Option<ContextPart> {
    let kind = match str_at(category, "kind")? {
        "used" => ContextPartKind::Used,
        "deferred" => ContextPartKind::Deferred,
        "buffer" => ContextPartKind::Reserved,
        _ => return None,
    };
    let label = str_at(category, "name").filter(|name| !name.is_empty())?.to_string();
    let tokens = category.get("tokens")?.as_u64()?;
    Some(ContextPart { label, tokens, kind })
}

/// The limits in one Codex rate limit snapshot. Codex's main limit id is
/// `codex`. Any other is named in the label, since it covers only part of
/// what the user does, such as one model.
fn codex_limits(snapshot: &Value) -> Vec<UsageLimit> {
    let prefix = match str_at(snapshot, "limitId") {
        Some(CODEX_MAIN_LIMIT) | None => None,
        Some(id) => Some(str_at(snapshot, "limitName").unwrap_or(id).to_string()),
    };
    ["primary", "secondary"]
        .iter()
        .filter_map(|key| snapshot.get(*key).filter(|w| !w.is_null()))
        .filter_map(|window| {
            let percent = window.get("usedPercent").and_then(Value::as_f64)?;
            let minutes = window.get("windowDurationMins").and_then(Value::as_u64);
            let base = minutes.map(window_label).unwrap_or_else(|| "Limit".to_string());
            let label = match &prefix {
                Some(prefix) => format!("{} · {}", prefix, base),
                None => base,
            };
            let resets_at = window.get("resetsAt").and_then(Value::as_i64);
            Some(UsageLimit::new(label, percent, resets_at, minutes, None))
        })
        .collect()
}

/// The snapshots in Codex's `account/rateLimits/read` result, by limit id:
/// every one when Codex lists them, else the main one.
pub fn codex_snapshots(result: &Value) -> BTreeMap<String, Value> {
    let snapshots: Vec<&Value> = match result.get("rateLimitsByLimitId").and_then(Value::as_object) {
        Some(by_id) => by_id.values().collect(),
        None => result.get("rateLimits").into_iter().collect(),
    };
    snapshots.into_iter().map(|s| (codex_limit_id(s).to_string(), s.clone())).collect()
}

/// The limit id of a Codex snapshot. One that names none is the main limit.
pub fn codex_limit_id(snapshot: &Value) -> &str {
    str_at(snapshot, "limitId").unwrap_or(CODEX_MAIN_LIMIT)
}

/// The plan name and every limit in `snapshots`, which are keyed by limit
/// id. The main limit comes first: it is the one most users run into.
pub fn codex_usage(snapshots: &BTreeMap<String, Value>) -> (Option<String>, Vec<UsageLimit>) {
    let ordered = snapshots
        .get(CODEX_MAIN_LIMIT)
        .into_iter()
        .chain(snapshots.iter().filter(|(id, _)| *id != CODEX_MAIN_LIMIT).map(|(_, s)| s));
    let mut plan = None;
    let mut limits = Vec::new();
    for snapshot in ordered {
        plan = plan.or_else(|| codex_plan(snapshot));
        limits.extend(codex_limits(snapshot));
    }
    (plan, limits)
}

/// The plan usage in Codex's `account/rateLimits/read` result, with the
/// account read beside it. An error when the result holds no snapshot, so
/// it never passes for an unused plan.
pub fn codex_plan_usage(result: &Value, account: Option<AgentAccount>) -> Result<PlanUsage, String> {
    let snapshots = codex_snapshots(result);
    if snapshots.values().all(Value::is_null) {
        return Err("Codex did not report its plan limits".into());
    }
    let (plan, limits) = codex_usage(&snapshots);
    Ok(PlanUsage { plan, account, limits })
}

/// The plan named in a Codex snapshot, unless Codex does not know it.
fn codex_plan(snapshot: &Value) -> Option<String> {
    str_at(snapshot, "planType")
        .filter(|plan| *plan != "unknown")
        .map(plan_label)
}

/// The context use from `thread/tokenUsage/updated`. The last turn's total
/// is what the next turn starts from.
pub fn codex_context(params: &Value) -> Option<ContextUsage> {
    let usage = params.get("tokenUsage")?;
    let last = usage.get("last")?;
    let mut context = context(last.get("totalTokens")?.as_u64()?, usage.get("modelContextWindow")?.as_u64()?)?;
    context.parts = codex_parts(last);
    Some(context)
}

/// The last turn's tokens as cached input, new input and output. Codex
/// counts cached input inside input, and reasoning inside output, so these
/// three add up to the total. Empty when a count is missing or the counts
/// do not add up, rather than show parts that disagree with the total.
fn codex_parts(last: &Value) -> Vec<ContextPart> {
    let count = |key: &str| last.get(key).and_then(Value::as_u64);
    let (Some(input), Some(cached), Some(output), Some(total)) =
        (count("inputTokens"), count("cachedInputTokens"), count("outputTokens"), count("totalTokens"))
    else {
        return Vec::new();
    };
    if cached > input || input.checked_add(output) != Some(total) {
        return Vec::new();
    }
    [("Cached input", cached), ("New input", input - cached), ("Output", output)]
        .into_iter()
        .map(|(label, tokens)| ContextPart {
            label: label.to_string(),
            tokens,
            kind: ContextPartKind::Used,
        })
        .collect()
}

fn context(used_tokens: u64, max_tokens: u64) -> Option<ContextUsage> {
    (max_tokens > 0).then_some(ContextUsage {
        used_tokens,
        max_tokens,
        parts: Vec::new(),
        auto_compact_at: None,
    })
}

/// "5-hour", "Weekly" and so on, from a window length in minutes.
fn window_label(minutes: u64) -> String {
    const DAY: u64 = 24 * 60;
    match minutes {
        m if m == 7 * DAY => "Weekly".to_string(),
        m if m == DAY => "Daily".to_string(),
        m if m % DAY == 0 => format!("{}-day", m / DAY),
        m if m % 60 == 0 => format!("{}-hour", m / 60),
        m => format!("{}-minute", m),
    }
}

/// A plan id such as `max` or `edu_plus` as a label: "Max", "Edu plus".
fn plan_label(plan: &str) -> String {
    humanise(plan)
}

/// `weekly_scoped` as "Weekly scoped".
fn humanise(id: &str) -> String {
    let text = id.replace('_', " ");
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn parse_time(text: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(text).ok().map(|t| t.timestamp())
}

fn str_at<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A `get_usage` reply recorded from Claude Code 2.1.332, cut to the
    /// fields read here.
    fn claude_usage() -> Value {
        json!({
            "subscription_type": "max",
            "rate_limits_available": true,
            "rate_limits": { "five_hour": null, "limits": [
                { "kind": "weekly_all", "group": "weekly", "percent": 84, "severity": "warning",
                  "resets_at": "2026-12-08T02:00:00.384217+00:00", "scope": null, "is_active": true, "percent_precise": 83.5 },
                { "kind": "weekly_scoped", "group": "weekly", "percent": 8, "severity": "normal",
                  "resets_at": "2026-12-08T02:00:00.384412+00:00",
                  "scope": { "model": { "id": null, "display_name": "Fable" }, "surface": null },
                  "is_active": false, "percent_precise": 7.8 }
            ] }
        })
    }

    #[test]
    fn claude_limits_read_the_limits_list() {
        let (plan, limits) = claude_limits(&claude_usage()).unwrap();
        assert_eq!(plan.as_deref(), Some("Max"));
        assert_eq!(
            limits,
            vec![
                UsageLimit {
                    label: "Weekly".into(),
                    percent: 83.5,
                    resets_at: Some(1796695200),
                    window_minutes: Some(WEEK_MINUTES),
                    severity: UsageSeverity::Warning,
                    model: None,
                },
                UsageLimit {
                    label: "Weekly · Fable".into(),
                    percent: 7.8,
                    resets_at: Some(1796695200),
                    window_minutes: Some(WEEK_MINUTES),
                    severity: UsageSeverity::Normal,
                    model: Some("Fable".into()),
                },
            ]
        );
    }

    #[test]
    fn claude_limits_name_a_five_hour_window_and_unknown_groups() {
        let response = json!({ "rate_limits": { "limits": [
            { "kind": "session", "percent": 12 },
            { "kind": "monthly_extra", "group": "monthly_extra", "percent": 1 }
        ] } });
        let (plan, limits) = claude_limits(&response).unwrap();
        assert_eq!(plan, None);
        assert_eq!(limits[0].label, "5-hour");
        assert_eq!(limits[0].resets_at, None);
        assert_eq!(limits[0].window_minutes, Some(FIVE_HOUR_MINUTES));
        assert_eq!(limits[1].label, "Monthly extra");
        assert_eq!(limits[1].window_minutes, None, "a group of unknown length is not timed");
    }

    #[test]
    fn claude_limits_are_none_without_readable_limits() {
        assert_eq!(claude_limits(&json!({ "rate_limits_available": false })), None);
        assert_eq!(claude_limits(&json!({ "rate_limits": { "limits": [] } })), None);
        assert_eq!(claude_limits(&json!({ "rate_limits": { "limits": [{ "kind": "weekly_all" }] } })), None);
        // A top-level list is not where Claude puts it.
        assert_eq!(claude_limits(&json!({ "limits": [{ "kind": "weekly_all", "percent": 5 }] })), None);
    }

    #[test]
    fn claude_plan_usage_tells_a_plan_without_limits_from_an_unreadable_reply() {
        let read = claude_plan_usage(&claude_usage()).unwrap();
        assert_eq!((read.plan.as_deref(), read.limits.len(), read.account), (Some("Max"), 2, None));

        let none = claude_plan_usage(&json!({ "subscription_type": "enterprise", "rate_limits_available": false })).unwrap();
        assert_eq!((none.plan.as_deref(), none.limits.len()), (Some("Enterprise"), 0));

        for unreadable in [json!({}), json!({ "rate_limits_available": true, "rate_limits": null })] {
            assert!(claude_plan_usage(&unreadable).unwrap_err().contains("did not report"), "{}", unreadable);
        }
    }

    #[test]
    fn codex_plan_usage_puts_the_main_limit_first() {
        let window = |percent: u64| json!({ "usedPercent": percent, "windowDurationMins": 10080, "resetsAt": 1798432289 });
        let result = json!({ "rateLimitsByLimitId": {
            "a-model": { "limitId": "a-model", "limitName": "A model", "primary": window(7), "secondary": null },
            "codex": { "limitId": "codex", "planType": "plus", "primary": window(41), "secondary": null }
        } });
        let usage = codex_plan_usage(&result, None).unwrap();
        assert_eq!(usage.plan.as_deref(), Some("Plus"));
        assert_eq!(
            usage.limits.iter().map(|l| (l.label.as_str(), l.percent)).collect::<Vec<_>>(),
            vec![("Weekly", 41.0), ("A model · Weekly", 7.0)]
        );
        // Older versions send only the main snapshot.
        let main_only = codex_plan_usage(&json!({ "rateLimits": { "primary": window(3) } }), None).unwrap();
        assert_eq!(main_only.limits.len(), 1);
    }

    #[test]
    fn codex_plan_usage_without_a_snapshot_is_an_error() {
        for unreadable in [json!({}), json!({ "rateLimits": null }), json!({ "rateLimitsByLimitId": {} })] {
            assert!(codex_plan_usage(&unreadable, None).unwrap_err().contains("did not report"), "{}", unreadable);
        }
        // A plan with no window at all is a plan without limits.
        let none = codex_plan_usage(&json!({ "rateLimits": { "limitId": "codex", "primary": null, "secondary": null } }), None).unwrap();
        assert!(none.limits.is_empty());
    }

    #[test]
    fn claude_limits_fall_back_to_the_raw_windows() {
        let response = json!({ "rate_limits": {
            "five_hour": null,
            "seven_day": { "utilization": 85, "utilization_precise": 84.5, "resets_at": "2026-12-08T02:00:00+00:00" },
            "seven_day_opus": { "utilization": 20 },
            "limits": null
        } });
        let (_, limits) = claude_limits(&response).unwrap();
        assert_eq!(
            limits.iter().map(|l| (l.label.as_str(), l.percent)).collect::<Vec<_>>(),
            vec![("Weekly", 84.5), ("Weekly · Opus", 20.0)]
        );
        assert_eq!(limits[0].resets_at, Some(1796695200));
        assert_eq!(limits[0].severity, UsageSeverity::Warning);
        assert!(limits.iter().all(|limit| limit.window_minutes == Some(WEEK_MINUTES)));
    }

    #[test]
    fn severity_is_the_higher_of_the_cli_and_the_percent() {
        assert_eq!(UsageLimit::new("A".into(), 95.0, None, None, Some("normal")).severity, UsageSeverity::Danger);
        assert_eq!(UsageLimit::new("A".into(), 10.0, None, None, Some("warning")).severity, UsageSeverity::Warning);
        assert_eq!(UsageLimit::new("A".into(), 10.0, None, None, Some("blocked")).severity, UsageSeverity::Danger);
        assert_eq!(UsageLimit::new("A".into(), 75.0, None, None, None).severity, UsageSeverity::Warning);
        assert_eq!(UsageLimit::new("A".into(), 140.0, None, None, None).percent, 100.0);
    }

    fn part(label: &str, tokens: u64, kind: ContextPartKind) -> ContextPart {
        ContextPart {
            label: label.into(),
            tokens,
            kind,
        }
    }

    /// A `get_context_usage` reply recorded from Claude Code 2.1.332, cut
    /// to the fields read here and a few beside them.
    fn claude_context_reply() -> Value {
        json!({
            "categories": [
                { "id": "system_prompt", "name": "System prompt", "tokens": 2994, "color": "promptBorder", "kind": "used" },
                { "id": "system_tools", "name": "System tools", "tokens": 22544, "color": "inactive", "kind": "used" },
                { "id": "mcp_tools_deferred", "name": "MCP tools (deferred)", "tokens": 585, "color": "inactive",
                  "isDeferred": true, "kind": "deferred" },
                { "id": "skills", "name": "Skills", "tokens": 9969, "color": "warning", "kind": "used" },
                { "id": "messages", "name": "Messages", "tokens": 1678, "color": "purple_FOR_SUBAGENTS_ONLY", "kind": "used" },
                { "id": "autocompact_buffer", "name": "Autocompact buffer", "tokens": 33000, "color": "inactive", "kind": "buffer" },
                { "id": "free_space", "name": "Free space", "tokens": 928490, "color": "promptBorder", "kind": "free" }
            ],
            "totalTokens": 38510, "maxTokens": 1000000, "rawMaxTokens": 1000000, "percentage": 4,
            "autoCompactThreshold": 967000, "isAutoCompactEnabled": true, "gridRows": []
        })
    }

    #[test]
    fn claude_context_reads_totals_parts_and_threshold() {
        assert_eq!(
            claude_context(&claude_context_reply()),
            Some(ContextUsage {
                used_tokens: 38510,
                max_tokens: 1000000,
                parts: vec![
                    part("System prompt", 2994, ContextPartKind::Used),
                    part("System tools", 22544, ContextPartKind::Used),
                    part("MCP tools (deferred)", 585, ContextPartKind::Deferred),
                    part("Skills", 9969, ContextPartKind::Used),
                    part("Messages", 1678, ContextPartKind::Used),
                    part("Autocompact buffer", 33000, ContextPartKind::Reserved),
                ],
                auto_compact_at: Some(967000),
            })
        );
        assert_eq!(claude_context(&json!({ "totalTokens": 1, "maxTokens": 0 })), None);
    }

    #[test]
    fn claude_context_without_categories_keeps_the_totals() {
        let usage = claude_context(&json!({ "totalTokens": 62678, "maxTokens": 1000000, "percentage": 6 })).unwrap();
        assert_eq!((usage.used_tokens, usage.max_tokens), (62678, 1000000));
        assert!(usage.parts.is_empty());
        assert_eq!(usage.auto_compact_at, None);
    }

    #[test]
    fn claude_context_skips_unknown_and_broken_categories() {
        let reply = json!({
            "totalTokens": 10, "maxTokens": 100,
            "autoCompactThreshold": 90, "isAutoCompactEnabled": false,
            "categories": [
                { "name": "Pinned", "tokens": 5, "kind": "pinned" },
                { "name": "No kind", "tokens": 5 },
                { "name": "", "tokens": 5, "kind": "used" },
                { "name": "No tokens", "kind": "used" },
                { "name": "Messages", "tokens": 10, "kind": "used" }
            ]
        });
        let usage = claude_context(&reply).unwrap();
        assert_eq!(usage.parts, vec![part("Messages", 10, ContextPartKind::Used)]);
        assert_eq!(usage.auto_compact_at, None, "auto-compact is off");
    }

    /// A rate limit snapshot recorded from Codex CLI 0.172.0.
    fn codex_snapshot() -> Value {
        json!({
            "limitId": "codex", "limitName": null,
            "primary": { "usedPercent": 1, "windowDurationMins": 300, "resetsAt": 1796707602 },
            "secondary": { "usedPercent": 91, "windowDurationMins": 10080, "resetsAt": 1797070118 },
            "credits": { "hasCredits": true, "unlimited": false, "balance": null },
            "planType": "edu", "rateLimitReachedType": null
        })
    }

    #[test]
    fn codex_limits_read_both_windows() {
        let limits = codex_limits(&codex_snapshot());
        assert_eq!(
            limits,
            vec![
                UsageLimit {
                    label: "5-hour".into(),
                    percent: 1.0,
                    resets_at: Some(1796707602),
                    window_minutes: Some(FIVE_HOUR_MINUTES),
                    severity: UsageSeverity::Normal,
                    model: None,
                },
                UsageLimit {
                    label: "Weekly".into(),
                    percent: 91.0,
                    resets_at: Some(1797070118),
                    window_minutes: Some(WEEK_MINUTES),
                    severity: UsageSeverity::Danger,
                    model: None,
                },
            ]
        );
        assert_eq!(codex_plan(&codex_snapshot()).as_deref(), Some("Edu"));
    }

    #[test]
    fn codex_limits_name_other_limit_ids_and_skip_missing_windows() {
        let snapshot = json!({
            "limitId": "gpt-x", "limitName": "GPT-X",
            "primary": { "usedPercent": 5, "windowDurationMins": 1440 }, "secondary": null,
            "planType": "unknown"
        });
        let limits = codex_limits(&snapshot);
        assert_eq!(limits.len(), 1);
        assert_eq!(limits[0].label, "GPT-X · Daily");
        assert_eq!(limits[0].window_minutes, Some(DAY_MINUTES));
        assert_eq!(codex_plan(&snapshot), None);
    }

    #[test]
    fn codex_limits_without_a_duration_have_no_window_length() {
        let snapshot = json!({ "limitId": "codex", "primary": { "usedPercent": 3 }, "secondary": null });
        assert_eq!(
            codex_limits(&snapshot),
            vec![UsageLimit {
                label: "Limit".into(),
                percent: 3.0,
                resets_at: None,
                window_minutes: None,
                severity: UsageSeverity::Normal,
                model: None,
            }]
        );
    }

    #[test]
    fn window_labels() {
        assert_eq!(window_label(300), "5-hour");
        assert_eq!(window_label(10080), "Weekly");
        assert_eq!(window_label(2880), "2-day");
        assert_eq!(window_label(45), "45-minute");
    }

    #[test]
    fn codex_context_reads_the_last_turn() {
        let params = json!({ "tokenUsage": {
            "total": { "totalTokens": 37690 },
            "last": { "inputTokens": 18000, "cachedInputTokens": 15000, "cacheWriteInputTokens": 0,
                      "outputTokens": 876, "reasoningOutputTokens": 300, "totalTokens": 18876 },
            "modelContextWindow": 258400
        } });
        assert_eq!(
            codex_context(&params),
            Some(ContextUsage {
                used_tokens: 18876,
                max_tokens: 258400,
                parts: vec![
                    part("Cached input", 15000, ContextPartKind::Used),
                    part("New input", 3000, ContextPartKind::Used),
                    part("Output", 876, ContextPartKind::Used),
                ],
                auto_compact_at: None,
            })
        );
        assert_eq!(codex_context(&json!({ "tokenUsage": { "last": { "totalTokens": 1 }, "modelContextWindow": null } })), None);
    }

    #[test]
    fn codex_context_drops_parts_that_disagree_with_the_total() {
        let params = |last: Value| json!({ "tokenUsage": { "last": last, "modelContextWindow": 100 } });
        let missing = codex_context(&params(json!({ "totalTokens": 10 }))).unwrap();
        assert_eq!((missing.used_tokens, missing.parts.len()), (10, 0));
        let wrong_sum = params(json!({ "inputTokens": 5, "cachedInputTokens": 1, "outputTokens": 1, "totalTokens": 10 }));
        assert!(codex_context(&wrong_sum).unwrap().parts.is_empty());
        let too_cached = params(json!({ "inputTokens": 5, "cachedInputTokens": 6, "outputTokens": 5, "totalTokens": 10 }));
        assert!(codex_context(&too_cached).unwrap().parts.is_empty());
    }
}
