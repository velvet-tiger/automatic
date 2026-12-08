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
//!   answers with `totalTokens` and `maxTokens`.
//! - Codex answers `account/rateLimits/read`, and sends
//!   `account/rateLimits/updated`, with one snapshot per limit id. Each has
//!   a `primary` and `secondary` window. `thread/tokenUsage/updated` carries
//!   the last turn's tokens and the model's context window.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// At or above this percent a limit shows in the warning colour.
const WARNING_PERCENT: f64 = 75.0;
/// At or above this percent a limit shows in the danger colour.
const DANGER_PERCENT: f64 = 90.0;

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
    pub severity: UsageSeverity,
}

impl UsageLimit {
    /// The severity is the higher of the CLI's own and the percent's.
    fn new(label: String, percent: f64, resets_at: Option<i64>, cli_severity: Option<&str>) -> Self {
        let percent = percent.clamp(0.0, 100.0);
        let severity = UsageSeverity::from_percent(percent).max(cli_severity.map_or(UsageSeverity::Normal, UsageSeverity::from_cli));
        Self {
            label,
            percent,
            resets_at,
            severity,
        }
    }
}

/// How full the session's context window is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsage {
    pub used_tokens: u64,
    pub max_tokens: u64,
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
    let base = match window {
        "weekly" | "weekly_all" => "Weekly".to_string(),
        "session" | "five_hour" => "5-hour".to_string(),
        "daily" => "Daily".to_string(),
        "monthly" => "Monthly".to_string(),
        other => humanise(other),
    };
    let label = match limit.pointer("/scope/model/display_name").and_then(Value::as_str) {
        Some(model) if !model.is_empty() => format!("{} · {}", base, model),
        _ => base,
    };
    let resets_at = str_at(limit, "resets_at").and_then(parse_time);
    Some(UsageLimit::new(label, percent, resets_at, str_at(limit, "severity")))
}

/// The raw windows in Claude's `rate_limits`, for a reply with no
/// `limits` list. Only the windows Automatic can name are read.
fn claude_windows(rate_limits: &Value) -> Vec<UsageLimit> {
    const WINDOWS: [(&str, &str); 4] = [
        ("five_hour", "5-hour"),
        ("seven_day", "Weekly"),
        ("seven_day_opus", "Weekly · Opus"),
        ("seven_day_sonnet", "Weekly · Sonnet"),
    ];
    WINDOWS
        .iter()
        .filter_map(|(key, label)| {
            let window = rate_limits.get(*key)?;
            let percent = window
                .get("utilization_precise")
                .and_then(Value::as_f64)
                .or_else(|| window.get("utilization").and_then(Value::as_f64))?;
            let resets_at = str_at(window, "resets_at").and_then(parse_time);
            Some(UsageLimit::new(label.to_string(), percent, resets_at, None))
        })
        .collect()
}

/// The context use from Claude's `get_context_usage` reply.
pub fn claude_context(response: &Value) -> Option<ContextUsage> {
    context(response.get("totalTokens")?.as_u64()?, response.get("maxTokens")?.as_u64()?)
}

/// The limits in one Codex rate limit snapshot. Codex's main limit id is
/// `codex`. Any other is named in the label, since it covers only part of
/// what the user does, such as one model.
pub fn codex_limits(snapshot: &Value) -> Vec<UsageLimit> {
    let prefix = match str_at(snapshot, "limitId") {
        Some("codex") | None => None,
        Some(id) => Some(str_at(snapshot, "limitName").unwrap_or(id).to_string()),
    };
    ["primary", "secondary"]
        .iter()
        .filter_map(|key| snapshot.get(*key).filter(|w| !w.is_null()))
        .filter_map(|window| {
            let percent = window.get("usedPercent").and_then(Value::as_f64)?;
            let base = window
                .get("windowDurationMins")
                .and_then(Value::as_u64)
                .map(window_label)
                .unwrap_or_else(|| "Limit".to_string());
            let label = match &prefix {
                Some(prefix) => format!("{} · {}", prefix, base),
                None => base,
            };
            let resets_at = window.get("resetsAt").and_then(Value::as_i64);
            Some(UsageLimit::new(label, percent, resets_at, None))
        })
        .collect()
}

/// The plan named in a Codex snapshot, unless Codex does not know it.
pub fn codex_plan(snapshot: &Value) -> Option<String> {
    str_at(snapshot, "planType")
        .filter(|plan| *plan != "unknown")
        .map(plan_label)
}

/// The context use from `thread/tokenUsage/updated`. The last turn's total
/// is what the next turn starts from.
pub fn codex_context(params: &Value) -> Option<ContextUsage> {
    let usage = params.get("tokenUsage")?;
    context(
        usage.pointer("/last/totalTokens")?.as_u64()?,
        usage.get("modelContextWindow")?.as_u64()?,
    )
}

fn context(used_tokens: u64, max_tokens: u64) -> Option<ContextUsage> {
    (max_tokens > 0).then_some(ContextUsage { used_tokens, max_tokens })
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
                    severity: UsageSeverity::Warning
                },
                UsageLimit {
                    label: "Weekly · Fable".into(),
                    percent: 7.8,
                    resets_at: Some(1796695200),
                    severity: UsageSeverity::Normal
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
        assert_eq!(limits[1].label, "Monthly extra");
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
    }

    #[test]
    fn severity_is_the_higher_of_the_cli_and_the_percent() {
        assert_eq!(UsageLimit::new("A".into(), 95.0, None, Some("normal")).severity, UsageSeverity::Danger);
        assert_eq!(UsageLimit::new("A".into(), 10.0, None, Some("warning")).severity, UsageSeverity::Warning);
        assert_eq!(UsageLimit::new("A".into(), 10.0, None, Some("blocked")).severity, UsageSeverity::Danger);
        assert_eq!(UsageLimit::new("A".into(), 75.0, None, None).severity, UsageSeverity::Warning);
        assert_eq!(UsageLimit::new("A".into(), 140.0, None, None).percent, 100.0);
    }

    #[test]
    fn claude_context_reads_totals() {
        let response = json!({ "totalTokens": 62678, "maxTokens": 1000000, "percentage": 6 });
        assert_eq!(
            claude_context(&response),
            Some(ContextUsage {
                used_tokens: 62678,
                max_tokens: 1000000
            })
        );
        assert_eq!(claude_context(&json!({ "totalTokens": 1, "maxTokens": 0 })), None);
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
                    severity: UsageSeverity::Normal
                },
                UsageLimit {
                    label: "Weekly".into(),
                    percent: 91.0,
                    resets_at: Some(1797070118),
                    severity: UsageSeverity::Danger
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
        assert_eq!(codex_plan(&snapshot), None);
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
            "last": { "totalTokens": 18876 },
            "modelContextWindow": 258400
        } });
        assert_eq!(
            codex_context(&params),
            Some(ContextUsage {
                used_tokens: 18876,
                max_tokens: 258400
            })
        );
        assert_eq!(codex_context(&json!({ "tokenUsage": { "last": { "totalTokens": 1 }, "modelContextWindow": null } })), None);
    }
}
