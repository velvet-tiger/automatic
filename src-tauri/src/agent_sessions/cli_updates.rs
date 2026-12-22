//! Whether a newer agent CLI is out, and updating it.
//!
//! [`check`] reads each CLI's installed version (`--version`) and the
//! latest version on the npm registry, and keeps both in a
//! [`CliUpdateCache`]. [`update`] runs the CLI's own `update` command and
//! reads the version again. [`run_background`] does both on a timer while
//! agent sessions are on: a check at startup and every
//! [`CHECK_INTERVAL`], and, when the user leaves auto-update on, an update
//! of each CLI with a newer version once none of its sessions is in a turn.
//!
//! Cursor publishes no version Automatic can read, so it is never checked.
//! The version comparison and the choice of what to update are pure.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::launch;
use super::setup::{self, ProgramChoice};
use super::AgentKind;

/// The npm registry's record of the latest Claude Code release.
pub const CLAUDE_LATEST_URL: &str = "https://registry.npmjs.org/@anthropic-ai/claude-code/latest";
/// The npm registry's record of the latest Codex release.
pub const CODEX_LATEST_URL: &str = "https://registry.npmjs.org/@openai/codex/latest";

/// The event that tells the windows the update state changed. Carries a
/// [`CliUpdates`].
pub const CLI_UPDATES_CHANGED: &str = "agent-cli-updates-changed";

/// How long one registry request may take.
const FETCH_LIMIT: Duration = Duration::from_secs(20);
/// How long a CLI's `update` command may run before it is stopped.
pub const UPDATE_LIMIT: Duration = Duration::from_secs(5 * 60);
/// How often the background loop checks for new versions.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// How often the background loop wakes. An update held back by a busy
/// session runs at the first wake after its sessions are between turns.
pub const LOOP_TICK: Duration = Duration::from_secs(5 * 60);
/// How long after app start the first check runs, so it does not compete
/// with resuming sessions.
const STARTUP_DELAY: Duration = Duration::from_secs(20);
/// The most characters of a failed update's output kept for the message.
const OUTPUT_TAIL_CHARS: usize = 600;

/// The registry record for `kind`'s latest release, or `None` when there
/// is none to check.
pub fn latest_url(kind: AgentKind) -> Option<&'static str> {
    match kind {
        AgentKind::Claude => Some(CLAUDE_LATEST_URL),
        AgentKind::Codex => Some(CODEX_LATEST_URL),
        AgentKind::Cursor => None,
    }
}

/// The part of an npm registry `latest` record Automatic reads.
#[derive(Debug, Deserialize)]
struct NpmLatest {
    version: String,
}

/// The version in an npm registry `latest` record. Refuses a body that is
/// not such a record, or a version that is not semver.
pub fn parse_latest(body: &str) -> Result<String, String> {
    let record: NpmLatest = serde_json::from_str(body).map_err(|e| format!("The registry answer is not a release record: {}", e))?;
    let version = semver::Version::parse(record.version.trim())
        .map_err(|e| format!("The registry named version '{}', which is not a version Automatic can compare: {}", record.version, e))?;
    Ok(version.to_string())
}

/// Fetch the latest version of `kind` from the npm registry. `None` for an
/// agent with nothing to check.
pub async fn fetch_latest(client: &reqwest::Client, kind: AgentKind) -> Result<Option<String>, String> {
    let Some(url) = latest_url(kind) else { return Ok(None) };
    let response = client
        .get(url)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("Could not reach the npm registry for {}: {}", kind.label(), e))?;
    if !response.status().is_success() {
        return Err(format!("The npm registry answered HTTP {} for {}", response.status(), kind.label()));
    }
    let body = response
        .text()
        .await
        .map_err(|e| format!("Could not read the npm registry's answer for {}: {}", kind.label(), e))?;
    parse_latest(&body).map(Some)
}

/// The first `major.minor.patch` in `text`, such as `--version` output, as
/// a semver version.
fn installed_semver(text: &str) -> Option<semver::Version> {
    launch::parse_version(text).map(|(major, minor, patch)| semver::Version::new(major.into(), minor.into(), patch.into()))
}

/// Whether `latest` is newer than `installed`. `installed` may be raw
/// `--version` output; its first `x.y.z` is compared. False when either
/// cannot be read, so an unreadable version never starts an update.
pub fn update_available(installed: &str, latest: &str) -> bool {
    match (installed_semver(installed), semver::Version::parse(latest.trim())) {
        (Some(installed), Ok(latest)) => latest > installed,
        _ => false,
    }
}

/// Where an update of one CLI is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum UpdateStatus {
    /// No update has run since the app started.
    #[default]
    Idle,
    /// The CLI's `update` command is running.
    Updating,
    /// The last update finished, and the CLI now reports `version`.
    Updated { version: String },
    /// The last update failed. `message` says why, with the end of the
    /// command's output.
    Failed { message: String },
}

/// One CLI's versions and update, for the GUI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliUpdate {
    pub agent: AgentKind,
    /// The installed version, as `x.y.z`. `None` when not installed or not
    /// read yet.
    pub installed: Option<String>,
    /// The latest version on the registry. `None` when not checked, or for
    /// an agent with nothing to check.
    pub latest: Option<String>,
    /// Whether `latest` is newer than `installed`.
    pub update_available: bool,
    /// Why the last check could not read a version.
    pub check_error: Option<String>,
    pub status: UpdateStatus,
}

/// Every CLI's versions and updates, for the GUI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliUpdates {
    /// The saved `auto_update_agent_clis` setting.
    pub auto_update: bool,
    /// When the registry was last checked, in Unix milliseconds. `None`
    /// before the first check.
    pub checked_at: Option<u64>,
    /// One entry per agent, in [`AgentKind::ALL`] order.
    pub agents: Vec<CliUpdate>,
}

/// What a check found for one CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckResult {
    /// The installed version, or why it could not be read. `Ok(None)` when
    /// the CLI is not installed.
    pub installed: Result<Option<String>, String>,
    /// The latest version, or why it could not be read.
    pub latest: Result<Option<String>, String>,
}

/// One CLI's cached state.
#[derive(Debug, Clone, Default)]
struct Entry {
    installed: Option<String>,
    latest: Option<String>,
    check_error: Option<String>,
    status: UpdateStatus,
    /// An update failed since the last background check, so the loop does
    /// not run it again until the next one.
    held_after_failure: bool,
}

impl Entry {
    fn update_available(&self) -> bool {
        match (&self.installed, &self.latest) {
            (Some(installed), Some(latest)) => update_available(installed, latest),
            _ => false,
        }
    }
}

#[derive(Debug, Default)]
struct Inner {
    checked_at: Option<u64>,
    entries: HashMap<AgentKind, Entry>,
}

/// The last versions read and the update state of each CLI, kept in
/// memory. Held in Tauri state; a clone shares the same state.
#[derive(Debug, Default, Clone)]
pub struct CliUpdateCache {
    inner: Arc<Mutex<Inner>>,
}

impl CliUpdateCache {
    /// The state for the GUI, with the saved `auto_update` setting.
    pub fn snapshot(&self, auto_update: bool) -> CliUpdates {
        let inner = self.inner.lock().unwrap();
        let agents = AgentKind::ALL
            .iter()
            .map(|&agent| {
                let entry = inner.entries.get(&agent).cloned().unwrap_or_default();
                CliUpdate {
                    agent,
                    update_available: entry.update_available(),
                    installed: entry.installed,
                    latest: entry.latest,
                    check_error: entry.check_error,
                    status: entry.status,
                }
            })
            .collect();
        CliUpdates { auto_update, checked_at: inner.checked_at, agents }
    }

    /// Keep what a check found, at `at` (Unix milliseconds). A latest
    /// version that could not be read keeps the one read before. With
    /// `new_cycle`, failed updates may run again in the background.
    pub fn record_check(&self, results: Vec<(AgentKind, CheckResult)>, at: u64, new_cycle: bool) {
        let mut inner = self.inner.lock().unwrap();
        inner.checked_at = Some(at);
        for (kind, result) in results {
            let entry = inner.entries.entry(kind).or_default();
            let mut errors = Vec::new();
            match result.installed {
                Ok(installed) => entry.installed = installed,
                Err(e) => errors.push(e),
            }
            match result.latest {
                Ok(latest) => entry.latest = latest,
                Err(e) => errors.push(e),
            }
            entry.check_error = if errors.is_empty() { None } else { Some(errors.join(" ")) };
            if new_cycle {
                entry.held_after_failure = false;
            }
        }
    }

    /// Mark `kind` as updating. Refuses when it already is, so two updates
    /// of one CLI never run at once.
    pub fn begin_update(&self, kind: AgentKind) -> Result<(), String> {
        let mut inner = self.inner.lock().unwrap();
        let entry = inner.entries.entry(kind).or_default();
        if entry.status == UpdateStatus::Updating {
            return Err(format!("{} is already updating.", kind.label()));
        }
        entry.status = UpdateStatus::Updating;
        Ok(())
    }

    /// Keep how `kind`'s update ended: the version the CLI reports after
    /// it, or why it failed. An update that ends with the CLI still older
    /// than the latest version counts as failed. A failure holds the
    /// background update back until the next background check.
    pub fn finish_update(&self, kind: AgentKind, result: Result<String, String>) {
        let mut inner = self.inner.lock().unwrap();
        let entry = inner.entries.entry(kind).or_default();
        entry.status = match result {
            Ok(version) => {
                entry.installed = Some(version.clone());
                if entry.update_available() {
                    let latest = entry.latest.clone().unwrap_or_default();
                    UpdateStatus::Failed {
                        message: format!("The update finished, but {} still reports {}. {} is available.", kind.label(), version, latest),
                    }
                } else {
                    UpdateStatus::Updated { version }
                }
            }
            Err(message) => UpdateStatus::Failed { message },
        };
        if matches!(entry.status, UpdateStatus::Failed { .. }) {
            entry.held_after_failure = true;
        }
    }

    /// The CLIs with a newer version that are not updating now, in
    /// [`AgentKind::ALL`] order. For "Update all".
    pub fn pending(&self) -> Vec<AgentKind> {
        pending_in(&self.inner.lock().unwrap())
    }

    /// The CLIs the background loop should update now: [`Self::pending`],
    /// less those in `held` (a session is in a turn, or the agent is off)
    /// and those whose update failed since the last background check.
    pub fn auto_candidates(&self, held: &HashSet<AgentKind>) -> Vec<AgentKind> {
        let inner = self.inner.lock().unwrap();
        pending_in(&inner)
            .into_iter()
            .filter(|kind| !held.contains(kind) && !inner.entries.get(kind).is_some_and(|e| e.held_after_failure))
            .collect()
    }
}

/// The CLIs in `inner` with a newer version that are not updating now.
fn pending_in(inner: &Inner) -> Vec<AgentKind> {
    AgentKind::ALL
        .iter()
        .copied()
        .filter(|kind| inner.entries.get(kind).is_some_and(|e| e.update_available() && e.status != UpdateStatus::Updating))
        .collect()
}

/// The CLI Automatic runs for `kind`: the location the user set, or the
/// one on `PATH`. Reads settings. Blocks.
fn program_for(kind: AgentKind) -> Result<Option<PathBuf>, String> {
    let settings = crate::core::read_settings()?;
    let cli = setup::cli_settings(&settings, kind);
    match setup::choose_program(kind, cli, crate::core::tools::find_binary_on_path_or_reprobe) {
        ProgramChoice::Found { program, .. } => Ok(Some(program)),
        ProgramChoice::NotFound => Ok(None),
        ProgramChoice::Invalid(message) => Err(message),
    }
}

/// `kind`'s installed version as `x.y.z`, or `None` when it is not
/// installed. Runs `--version`. Blocks.
pub fn installed_version(kind: AgentKind) -> Result<Option<String>, String> {
    let Some(program) = program_for(kind)? else { return Ok(None) };
    let output = launch::read_version(&program)?;
    let version = launch::parse_version(&output)
        .ok_or_else(|| format!("Could not read the {} version from '{}'", kind.label(), output.trim()))?;
    Ok(Some(format!("{}.{}.{}", version.0, version.1, version.2)))
}

/// The last [`OUTPUT_TAIL_CHARS`] characters of `text`, trimmed.
fn output_tail(text: &str) -> &str {
    let text = text.trim();
    match text.char_indices().rev().nth(OUTPUT_TAIL_CHARS.saturating_sub(1)) {
        Some((start, _)) => &text[start..],
        None => text,
    }
}

/// Run `<program> update` for `kind`, with no shell, for at most
/// [`UPDATE_LIMIT`], then read the version again. Returns the version the
/// CLI reports after the update, or why it failed with the end of the
/// command's output. Blocks.
pub fn run_update(kind: AgentKind) -> Result<String, String> {
    let program = program_for(kind)?.ok_or_else(|| format!("{} is not installed.", kind.label()))?;
    // Run in a private empty folder with the API-key variables removed, as
    // the other unattended CLI runs do, so the update reads no project config.
    let folder = launch::private_check_folder()?;
    let mut command = crate::spawn_safe::safe_command_captured(&program);
    command.arg("update").current_dir(folder.path()).stderr(std::process::Stdio::piped());
    for name in launch::REMOVED_ENV {
        command.env_remove(name);
    }
    let what = format!("'{} update'", program.display());
    let output = launch::output_within(command, UPDATE_LIMIT, &what)?;
    drop(folder);
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let shown = if stderr.trim().is_empty() { stdout } else { stderr };
        let exit = output.status.code().map_or_else(|| "a signal".to_string(), |code| format!("code {}", code));
        let tail = output_tail(&shown);
        return Err(if tail.is_empty() {
            format!("{} failed with {}.", what, exit)
        } else {
            format!("{} failed with {}: {}", what, exit, tail)
        });
    }
    installed_version(kind)?.ok_or_else(|| format!("{} updated, but it can no longer be found.", kind.label()))
}

/// Read every CLI's installed and latest versions and keep them in
/// `cache`. With `new_cycle`, failed updates may run again in the
/// background. Fails only when no request can be made at all.
pub async fn check(cache: &CliUpdateCache, new_cycle: bool) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("automatic-app/", env!("CARGO_PKG_VERSION"), " (agent-cli-updates)"))
        .timeout(FETCH_LIMIT)
        .build()
        .map_err(|e| format!("Could not set up the update check: {}", e))?;
    let mut results = Vec::new();
    for kind in AgentKind::ALL {
        if latest_url(kind).is_none() {
            continue;
        }
        let installed = tokio::task::spawn_blocking(move || installed_version(kind))
            .await
            .unwrap_or_else(|e| Err(format!("The {} version check stopped: {}", kind.label(), e)));
        let latest = fetch_latest(&client, kind).await;
        results.push((kind, CheckResult { installed, latest }));
    }
    cache.record_check(results, now_ms(), new_cycle);
    Ok(())
}

/// Update `kind` and keep the result in `cache`. `notify` runs when the
/// update starts and when it ends. Refuses when `kind` is already
/// updating; a failed update is kept as its status, not returned.
pub async fn update(cache: &CliUpdateCache, kind: AgentKind, notify: &(dyn Fn() + Send + Sync)) -> Result<(), String> {
    cache.begin_update(kind)?;
    notify();
    let result = tokio::task::spawn_blocking(move || run_update(kind))
        .await
        .unwrap_or_else(|e| Err(format!("The {} update stopped: {}", kind.label(), e)));
    cache.finish_update(kind, result);
    notify();
    Ok(())
}

fn now_ms() -> u64 {
    u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or(0)
}

/// The agents the user turned off, whose CLIs are not updated in the
/// background.
fn turned_off(settings: &crate::core::Settings) -> HashSet<AgentKind> {
    AgentKind::ALL.iter().copied().filter(|&kind| !setup::cli_settings(settings, kind).enabled).collect()
}

/// Check and update the agent CLIs in the background, forever. Wakes
/// every [`LOOP_TICK`] and does nothing while agent sessions are off. A
/// check runs at the first wake with sessions on, then every
/// [`CHECK_INTERVAL`]. With auto-update on, each CLI with a newer version
/// is updated once `busy_kinds` no longer names it. `notify` runs after
/// each change of state.
pub async fn run_background(
    cache: CliUpdateCache,
    busy_kinds: impl Fn() -> HashSet<AgentKind>,
    notify: Arc<dyn Fn() + Send + Sync>,
) {
    tokio::time::sleep(STARTUP_DELAY).await;
    let mut last_check: Option<Instant> = None;
    loop {
        match crate::core::read_settings() {
            Ok(settings) if settings.agent_sessions_enabled => {
                if last_check.is_none_or(|at| at.elapsed() >= CHECK_INTERVAL) {
                    last_check = Some(Instant::now());
                    match check(&cache, true).await {
                        Ok(()) => notify(),
                        Err(e) => eprintln!("[automatic] agent CLI update check failed: {}", e),
                    }
                }
                if settings.auto_update_agent_clis {
                    let off = turned_off(&settings);
                    let mut held = busy_kinds();
                    held.extend(off.iter().copied());
                    for kind in cache.auto_candidates(&held) {
                        // A session may have started a turn during an
                        // earlier update in this pass.
                        if busy_kinds().contains(&kind) {
                            continue;
                        }
                        if let Err(e) = update(&cache, kind, &*notify).await {
                            eprintln!("[automatic] agent CLI update skipped: {}", e);
                        }
                    }
                }
            }
            Ok(_) => {}
            Err(e) => eprintln!("[automatic] could not read settings for agent CLI updates: {}", e),
        }
        tokio::time::sleep(LOOP_TICK).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(installed: &str, latest: &str) -> CheckResult {
        CheckResult { installed: Ok(Some(installed.into())), latest: Ok(Some(latest.into())) }
    }

    fn status(cache: &CliUpdateCache, kind: AgentKind) -> CliUpdate {
        cache.snapshot(true).agents.into_iter().find(|a| a.agent == kind).expect("entry")
    }

    #[test]
    fn compares_installed_and_latest_versions() {
        assert!(update_available("2.1.340", "2.1.341"));
        assert!(update_available("2.1.340 (Claude Code)", "2.2.0"));
        assert!(update_available("codex-cli 0.172.0", "1.0.0"));
        assert!(!update_available("2.1.341", "2.1.341"));
        assert!(!update_available("2.1.342", "2.1.341"));
        // A prerelease of the installed version is older than it.
        assert!(!update_available("2.1.341", "2.1.341-beta.1"));
        assert!(update_available("2.1.341", "2.1.342-beta.1"));
    }

    #[test]
    fn an_unreadable_version_never_offers_an_update() {
        assert!(!update_available("unknown", "2.1.341"));
        assert!(!update_available("2.1.340", "latest"));
        assert!(!update_available("", ""));
    }

    #[test]
    fn reads_the_version_from_a_registry_record() {
        let body = r#"{"name":"@openai/codex","version":"0.173.0","dist":{"tarball":"x"}}"#;
        assert_eq!(parse_latest(body).unwrap(), "0.173.0");
        assert!(parse_latest(r#"{"name":"x"}"#).is_err());
        assert!(parse_latest(r#"{"version":"not-a-version"}"#).is_err());
        assert!(parse_latest("<html>").is_err());
    }

    #[test]
    fn only_claude_and_codex_are_checked() {
        assert_eq!(latest_url(AgentKind::Claude), Some(CLAUDE_LATEST_URL));
        assert_eq!(latest_url(AgentKind::Codex), Some(CODEX_LATEST_URL));
        assert_eq!(latest_url(AgentKind::Cursor), None);
    }

    #[test]
    fn a_check_marks_what_has_an_update() {
        let cache = CliUpdateCache::default();
        cache.record_check(vec![(AgentKind::Claude, found("2.1.340", "2.1.341")), (AgentKind::Codex, found("0.173.0", "0.173.0"))], 1000, true);
        let state = cache.snapshot(false);
        assert_eq!(state.checked_at, Some(1000));
        assert!(!state.auto_update);
        assert_eq!(state.agents.len(), 3);
        assert!(status(&cache, AgentKind::Claude).update_available);
        assert!(!status(&cache, AgentKind::Codex).update_available);
        assert!(!status(&cache, AgentKind::Cursor).update_available);
        assert_eq!(cache.pending(), vec![AgentKind::Claude]);
    }

    #[test]
    fn a_failed_registry_read_keeps_the_last_latest_version() {
        let cache = CliUpdateCache::default();
        cache.record_check(vec![(AgentKind::Claude, found("2.1.340", "2.1.341"))], 1, true);
        let failed = CheckResult { installed: Ok(Some("2.1.340".into())), latest: Err("offline".into()) };
        cache.record_check(vec![(AgentKind::Claude, failed)], 2, false);
        let claude = status(&cache, AgentKind::Claude);
        assert_eq!(claude.latest.as_deref(), Some("2.1.341"));
        assert_eq!(claude.check_error.as_deref(), Some("offline"));
        assert!(claude.update_available);
    }

    #[test]
    fn busy_and_turned_off_agents_wait() {
        let cache = CliUpdateCache::default();
        cache.record_check(vec![(AgentKind::Claude, found("1.0.0", "1.0.1")), (AgentKind::Codex, found("1.0.0", "1.0.1"))], 1, true);
        assert_eq!(cache.auto_candidates(&HashSet::new()), vec![AgentKind::Claude, AgentKind::Codex]);
        assert_eq!(cache.auto_candidates(&HashSet::from([AgentKind::Claude])), vec![AgentKind::Codex]);
    }

    #[test]
    fn one_cli_updates_once_at_a_time() {
        let cache = CliUpdateCache::default();
        cache.record_check(vec![(AgentKind::Claude, found("1.0.0", "1.0.1"))], 1, true);
        cache.begin_update(AgentKind::Claude).unwrap();
        assert!(cache.begin_update(AgentKind::Claude).is_err());
        assert_eq!(status(&cache, AgentKind::Claude).status, UpdateStatus::Updating);
        assert!(cache.pending().is_empty());
        assert!(cache.auto_candidates(&HashSet::new()).is_empty());
        // A check while updating leaves the status alone.
        cache.record_check(vec![(AgentKind::Claude, found("1.0.0", "1.0.1"))], 2, true);
        assert_eq!(status(&cache, AgentKind::Claude).status, UpdateStatus::Updating);
    }

    #[test]
    fn a_finished_update_records_the_new_version() {
        let cache = CliUpdateCache::default();
        cache.record_check(vec![(AgentKind::Claude, found("1.0.0", "1.0.1"))], 1, true);
        cache.begin_update(AgentKind::Claude).unwrap();
        cache.finish_update(AgentKind::Claude, Ok("1.0.1".into()));
        let claude = status(&cache, AgentKind::Claude);
        assert_eq!(claude.status, UpdateStatus::Updated { version: "1.0.1".into() });
        assert_eq!(claude.installed.as_deref(), Some("1.0.1"));
        assert!(!claude.update_available);
    }

    #[test]
    fn a_failed_update_is_not_retried_until_the_next_cycle() {
        let cache = CliUpdateCache::default();
        cache.record_check(vec![(AgentKind::Claude, found("1.0.0", "1.0.1"))], 1, true);
        cache.begin_update(AgentKind::Claude).unwrap();
        cache.finish_update(AgentKind::Claude, Err("no network".into()));
        assert_eq!(status(&cache, AgentKind::Claude).status, UpdateStatus::Failed { message: "no network".into() });
        assert!(cache.auto_candidates(&HashSet::new()).is_empty());
        // The user can still update by hand.
        assert_eq!(cache.pending(), vec![AgentKind::Claude]);
        // A check the user asks for is not a new cycle.
        cache.record_check(vec![(AgentKind::Claude, found("1.0.0", "1.0.1"))], 2, false);
        assert!(cache.auto_candidates(&HashSet::new()).is_empty());
        cache.record_check(vec![(AgentKind::Claude, found("1.0.0", "1.0.1"))], 3, true);
        assert_eq!(cache.auto_candidates(&HashSet::new()), vec![AgentKind::Claude]);
    }

    #[test]
    fn an_update_that_leaves_the_old_version_counts_as_failed() {
        let cache = CliUpdateCache::default();
        cache.record_check(vec![(AgentKind::Codex, found("1.0.0", "1.0.1"))], 1, true);
        cache.begin_update(AgentKind::Codex).unwrap();
        cache.finish_update(AgentKind::Codex, Ok("1.0.0".into()));
        assert!(matches!(status(&cache, AgentKind::Codex).status, UpdateStatus::Failed { .. }));
        assert!(cache.auto_candidates(&HashSet::new()).is_empty());
    }

    #[test]
    fn status_serialises_with_a_tag() {
        let json = |s: UpdateStatus| serde_json::to_value(s).unwrap();
        assert_eq!(json(UpdateStatus::Idle), serde_json::json!({ "status": "idle" }));
        assert_eq!(json(UpdateStatus::Updated { version: "1.0.1".into() }), serde_json::json!({ "status": "updated", "version": "1.0.1" }));
        let state = serde_json::to_value(CliUpdateCache::default().snapshot(true)).unwrap();
        assert_eq!(state["autoUpdate"], true);
        assert_eq!(state["agents"][0]["updateAvailable"], false);
        assert_eq!(state["agents"][0]["agent"], "claude");
    }

    #[test]
    fn keeps_the_end_of_long_output() {
        let long = format!("{}END", "x".repeat(2000));
        let tail = output_tail(&long);
        assert_eq!(tail.chars().count(), OUTPUT_TAIL_CHARS);
        assert!(tail.ends_with("END"));
        assert_eq!(output_tail("  short  "), "short");
    }

    #[cfg(unix)]
    #[test]
    fn runs_the_update_command_and_reads_the_new_version() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("updated");
        let body = format!(
            "#!/bin/sh\nif [ \"$1\" = update ]; then touch '{m}'; exit 0; fi\nif [ -e '{m}' ]; then echo '1.0.1 (Claude Code)'; else echo '1.0.0 (Claude Code)'; fi\n",
            m = marker.display()
        );
        let program = script(dir.path(), "claude", &body);
        set_location(AgentKind::Claude, &program);
        assert_eq!(installed_version(AgentKind::Claude).unwrap().as_deref(), Some("1.0.0"));
        assert_eq!(run_update(AgentKind::Claude).unwrap(), "1.0.1");
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_update_reports_its_error_output() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        let body = "#!/bin/sh\nif [ \"$1\" = update ]; then echo 'npm ERR! EACCES' >&2; exit 3; fi\necho '0.1.0'\n";
        let program = script(dir.path(), "codex", body);
        set_location(AgentKind::Codex, &program);
        let error = run_update(AgentKind::Codex).unwrap_err();
        assert!(error.contains("code 3"), "{}", error);
        assert!(error.contains("npm ERR! EACCES"), "{}", error);
    }

    #[cfg(unix)]
    fn script(dir: &std::path::Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn set_location(kind: AgentKind, program: &std::path::Path) {
        setup::save_cli_location(kind, Some(program.to_string_lossy().into_owned())).unwrap();
    }
}
