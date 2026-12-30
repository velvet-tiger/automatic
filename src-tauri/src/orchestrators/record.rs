//! The orchestrator record: what it is for, where it may act, and its rules.
//!
//! One file per orchestrator, at `<automatic dir>/orchestrators/<id>/orchestrator.json`.
//! The record outlives every run. [`OrchestratorStore`] does the file I/O;
//! the rest is pure.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::agent_sessions::choice::ModelChoice;
use crate::agent_sessions::mode::PermissionMode;
use crate::agent_sessions::AgentKind;

/// The longest orchestrator name, in characters.
const NAME_CHARS: usize = 80;
/// The shortest and longest minute schedule, in minutes: a minute at most
/// often, and at least once a week. Daily, weekly and monthly schedules
/// use a time of day, a weekday or a day of the month instead.
const MIN_SCHEDULE: u32 = 1;
const MAX_SCHEDULE: u32 = 10080;
/// The first and last day of the month a monthly schedule can wake on.
const MONTHLY_DAY_MIN: u8 = 1;
const MONTHLY_DAY_MAX: u8 = 31;
/// The last weekday a weekly schedule can wake on: 0 is Monday, 6 Sunday.
const WEEKDAY_MAX: u8 = 6;
/// The last minute of the day a schedule's time can name: 23:59.
const TIME_OF_DAY_MAX: u16 = 1439;
/// The longest playbook, in characters. A playbook is sent with every new
/// run, so a runaway one would fill the model's context.
const PLAYBOOK_CHARS: usize = 20_000;

/// Where an orchestrator may act (plan decision D1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Scope {
    /// One project, by its `local_key` (or its name while it has none).
    Project { key: String },
    /// Every member project of one group, by group name.
    Group { name: String },
    /// Any mix of projects and groups. Projects are keys, as in `Project`,
    /// and groups are names, as in `Group`.
    Many { projects: Vec<String>, groups: Vec<String> },
}

/// The most projects, and the most groups, one orchestrator may work in.
const MAX_SCOPE_ENTRIES: usize = 50;

/// The playbook an orchestrator started from. It decides which events wake
/// a run. The playbook text stays editable either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Preset {
    /// Answers routine worker questions and escalates the rest.
    Triage,
    /// The user's own playbook. Every event wakes it.
    Custom,
    /// Pulls tasks through the task manager's MCP servers, writes a brief
    /// for each and starts a worker. Its schedule and its own workers wake it.
    Dispatcher,
    /// Starts a review worker for work that enters review.
    Reviewer,
    /// Merges approved, checked work in order.
    MergeQueue,
    /// Gives sessions turns to run heavy builds and tests, one at a time.
    TestManager,
}

/// Caps on how much an orchestrator may start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    /// Workers this orchestrator started that may work at once. A worker
    /// counts while it is working, waiting on a question or approval, or
    /// waiting on a background task. An idle worker, which waits only for a
    /// message, does not count. Checked when a worker starts and when an
    /// orchestrator's message would wake an idle one.
    pub max_live_workers: u32,
    /// Starts stop once the plan's weekly limit, as the agent last reported
    /// it, is this percent used. `None`: no such limit.
    #[serde(default)]
    pub max_weekly_plan_percent: Option<u8>,
    /// Messages this orchestrator may send other orchestrators in any 60
    /// minutes. Records saved before messaging existed get the default.
    #[serde(default = "default_messages_per_hour")]
    pub max_messages_per_hour: u32,
    /// Minutes a worker this orchestrator started may sit idle with no
    /// finished work before the engine wakes the orchestrator about it, once
    /// per stall. Records saved before stalls were noticed get the default.
    #[serde(default = "default_stall_minutes")]
    pub stall_minutes: u32,
}

/// The default cap on messages to other orchestrators per hour.
pub const DEFAULT_MESSAGES_PER_HOUR: u32 = 20;
/// The highest cap on messages to other orchestrators per hour, as the
/// form allows. Well under the send times a ledger keeps, so the cap can
/// always be counted.
pub const MAX_MESSAGES_PER_HOUR: u32 = 99;
/// The default number of idle minutes before a worker counts as stalled.
pub const DEFAULT_STALL_MINUTES: u32 = 30;
/// The longest stall limit, in minutes: one day, as the form allows.
pub const MAX_STALL_MINUTES: u32 = 1440;

/// Orchestrator id `raw` in its one stored form: a lowercase, hyphenated
/// UUID. Ids are compared as text, and a folder lookup on a
/// case-insensitive disk would find the same record under another spelling.
pub fn canonical_id(raw: &str) -> Result<String, String> {
    uuid::Uuid::parse_str(raw.trim())
        .map(|id| id.hyphenated().to_string())
        .map_err(|_| format!("'{}' is not an orchestrator", raw))
}

fn default_messages_per_hour() -> u32 {
    DEFAULT_MESSAGES_PER_HOUR
}

fn default_stall_minutes() -> u32 {
    DEFAULT_STALL_MINUTES
}

/// Whether the orchestrator may start workers, and where.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartPolicy {
    pub allow: bool,
    /// Project keys inside the scope where starts are allowed. Empty: every
    /// project in the scope.
    #[serde(default)]
    pub projects: Vec<String>,
}

/// One rule that allows or refuses a kind of action. A rule missing from a
/// saved record refuses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub allow: bool,
}

/// When the orchestrator may merge a worker's branch. The engine always
/// also requires an approved review and passing checks on the branch's
/// current head, no conflicts, and a clean main checkout on the target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergePolicy {
    pub allow: bool,
    /// The branches it may merge into.
    pub targets: Vec<String>,
}

impl Default for MergePolicy {
    fn default() -> Self {
        Self { allow: false, targets: vec!["main".into()] }
    }
}

/// The rules the engine checks inside the tools. The model never decides
/// these. See `policy.rs` for the checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Policy {
    pub limits: Limits,
    pub start_session: StartPolicy,
    /// Answer questions, in its own workers and, with
    /// `act_on_user_sessions`, in the user's sessions.
    pub answer_question: Rule,
    /// Send messages, to its own workers and, with `act_on_user_sessions`,
    /// to sessions it did not start.
    #[serde(default)]
    pub send_message: Rule,
    /// Concern itself with sessions it did not start and was not handed:
    /// hear their events, raise them with the user, answer their open
    /// question and, with `send_message`, message them. Even then it never
    /// holds, archives or merges them. Off, it can still list and read
    /// them.
    #[serde(default)]
    pub act_on_user_sessions: Rule,
    /// The permission mode its workers start in. Never Allow all.
    #[serde(default)]
    pub worker_permission_mode: PermissionMode,
    #[serde(default)]
    pub merge: MergePolicy,
    /// Other orchestrators, by id, that may review, check, merge, hold,
    /// resume or archive this orchestrator's workers. Their own policy
    /// still applies, and a merge also needs this policy's `merge.allow`.
    #[serde(default)]
    pub hand_off_to: Vec<String>,
    /// Other orchestrators, by id, this one may send a message to with
    /// `orch_message`. A message is data for the recipient, never an
    /// instruction: it grants no control (plan decision D6), and the
    /// recipient acts only under its own policy. Empty: none.
    #[serde(default)]
    pub message_orchestrators: Vec<String>,
    /// Run the project's check command without asking the user first.
    /// Off by default: a check runs commands from files the worker wrote.
    #[serde(default)]
    pub run_checks_without_approval: Rule,
    /// Let workers run in the project's main checkout. Off by default:
    /// workers start in a worktree of their own, so their edits reach the
    /// main checkout only through review and merge.
    #[serde(default)]
    pub workers_in_main_checkout: Rule,
}

impl Policy {
    /// The policy a new orchestrator gets from `preset`, with its workers
    /// starting in `worker_mode`. Triage answers questions, in the user's
    /// sessions too, and does nothing else. A Test manager also messages
    /// the user's sessions, and starts none. The other presets message
    /// their own workers and leave the user's sessions alone.
    pub fn for_preset(preset: Preset, worker_mode: PermissionMode) -> Self {
        let triage = preset == Preset::Triage;
        let merge_queue = preset == Preset::MergeQueue;
        let test_manager = preset == Preset::TestManager;
        Self {
            limits: Limits {
                max_live_workers: 4,
                max_weekly_plan_percent: None,
                max_messages_per_hour: DEFAULT_MESSAGES_PER_HOUR,
                stall_minutes: DEFAULT_STALL_MINUTES,
            },
            start_session: StartPolicy { allow: !triage && !merge_queue && !test_manager, projects: Vec::new() },
            answer_question: Rule { allow: true },
            send_message: Rule { allow: !triage },
            act_on_user_sessions: Rule { allow: triage || test_manager },
            worker_permission_mode: worker_mode,
            merge: MergePolicy { allow: merge_queue, ..MergePolicy::default() },
            hand_off_to: Vec::new(),
            message_orchestrators: Vec::new(),
            run_checks_without_approval: Rule::default(),
            workers_in_main_checkout: Rule::default(),
        }
    }

    /// The mode the orchestrator's own run starts in: the mode its workers
    /// start in, so one setting covers both. Plan becomes Ask, because a run
    /// in Plan could not act. Allow all passes through unchanged, so
    /// [`super::run_launch_spec`] refuses a record edited by hand to hold it.
    pub fn run_mode(&self) -> PermissionMode {
        match self.worker_permission_mode {
            PermissionMode::Plan => PermissionMode::Ask,
            mode => mode,
        }
    }

    /// Refuse a limit of zero, which would make every start fail and look
    /// like a broken orchestrator, and Allow all for workers, which would
    /// let an orchestrator act with no approvals at all.
    pub fn check(&self) -> Result<(), String> {
        if self.limits.max_live_workers == 0 || self.limits.max_messages_per_hour == 0 || self.limits.stall_minutes == 0 {
            return Err("Each limit must be at least 1".into());
        }
        if self.worker_permission_mode == PermissionMode::AllowAll {
            return Err("Sessions an orchestrator starts cannot use Allow all".into());
        }
        if self.merge.allow && self.merge.targets.is_empty() {
            return Err("Name at least one branch the orchestrator may merge into".into());
        }
        for target in &self.merge.targets {
            super::repo::check_branch(target)?;
        }
        if self.limits.max_weekly_plan_percent.is_some_and(|p| p == 0 || p > 100) {
            return Err("The weekly plan limit must be 1 to 100 percent".into());
        }
        if self.limits.max_messages_per_hour > MAX_MESSAGES_PER_HOUR {
            return Err(format!("An orchestrator can send at most {} messages an hour", MAX_MESSAGES_PER_HOUR));
        }
        if self.limits.stall_minutes > MAX_STALL_MINUTES {
            return Err(format!("A session counts as stalled after at most {} minutes", MAX_STALL_MINUTES));
        }
        for id in self.hand_off_to.iter().chain(&self.message_orchestrators) {
            if canonical_id(id)? != *id {
                return Err(format!("'{}' is not an orchestrator id in its stored form", id));
            }
        }
        Ok(())
    }

    /// This policy with every orchestrator id in its stored form and no
    /// repeats, checked.
    pub fn checked(mut self) -> Result<Self, String> {
        self.hand_off_to = canonical_ids(&self.hand_off_to)?;
        self.message_orchestrators = canonical_ids(&self.message_orchestrators)?;
        self.check()?;
        Ok(self)
    }
}

/// `ids` in their stored form, without repeats, in order.
fn canonical_ids(ids: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        let id = canonical_id(id)?;
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

/// The playbook text a Triage orchestrator starts with.
pub const TRIAGE_PLAYBOOK: &str = "\
You are a triage orchestrator. Worker sessions in your scope sometimes stop to ask a question.\n\
\n\
When a question arrives:\n\
1. Read the worker with orch_read_session to see what it is doing and what it asked.\n\
2. If the answer follows from the task, the code or an earlier decision, answer it with orch_answer.\n\
3. If the question needs the user's judgement (scope, product choices, anything risky or destructive), \
call orch_escalate with a short summary. Do not guess.\n\
\n\
Keep facts you will need later with orch_note. Give every action a short reason.";

/// The playbook text a Dispatcher orchestrator starts with.
pub const DISPATCHER_PLAYBOOK: &str = "\
You are a dispatcher. You turn tasks from the team's task manager into worker sessions.\n\
\n\
Each time you wake:\n\
1. Read the ledger with orch_ledger. It lists the work you already started, by external_ref.\n\
2. Read the tasks that are ready to start through the task manager's MCP tools (for example, \
issues in a Todo state assigned to this team). Use only the task manager's own tools for this.\n\
3. For each ready task that has no worker yet, write a complete brief: the goal, the relevant files or \
links, what done means, and how to check it. Start a worker with orch_start_session, passing the task's \
id as external_ref so it is never started twice, and a short title for the session list. Each worker gets a git worktree of its own, so its work \
reaches the main checkout only through review and merge. Tell it to commit its work on its branch.\n\
4. When a worker finishes, read it with orch_read_session. Update the task in the task manager if your \
instructions say so.\n\
5. If a task is unclear, call orch_escalate. Do not guess. If every slot is in use, wait: Automatic wakes \
you when one of your workers ends a turn, and you start the next task then.\n\
6. Update task status appropriately in the team's task manager as you go.\n\
\n\
Keep what you learn about the task manager with orch_note. Give every action a short reason.";

/// The playbook text a Reviewer orchestrator starts with.
pub const REVIEWER_PLAYBOOK: &str = "\
You are a reviewer. Work enters review when a worker's branch is committed and ready.\n\
\n\
When work enters review:\n\
1. Read it with orch_read_session and orch_session_diff.\n\
2. Start a review worker with orch_start_session, passing reviews = the work's session id. Automatic \
writes the review brief itself, with the change to review, and asks for a verdict line. Your prompt goes \
in as context: say what the work was meant to do and what to look for. You cannot message or answer for \
a review worker.\n\
3. Ask for the project's checks with orch_run_checks. The user approves each run unless they allowed \
checks without asking. A project with no check command skips checks.\n\
\n\
Automatic reads the review worker's verdict. Approved work with passing checks, or with no check command, moves to the merge queue. \
If changes are requested, Automatic sends the findings to the author. If a review stalls, or the work \
changed during it, replace it with orch_restart_review. Escalate anything you cannot judge.";

/// The playbook text a Merge queue orchestrator starts with.
pub const MERGE_QUEUE_PLAYBOOK: &str = "\
You are a merge queue. Work enters the queue once it is approved and its checks pass. A project with no check command skips checks.\n\
\n\
When work enters the queue, merge it with orch_merge, oldest first. Automatic checks the policy, the \
review, the checks and conflicts before it merges, and never pushes. After a merge, Automatic rebases \
and re-checks the next item. If a merge is refused for a conflict, Automatic sends the work back to its \
author; do not try to resolve conflicts yourself. Escalate anything that stays stuck.";

/// The playbook text a Test manager orchestrator starts with.
pub const TEST_MANAGER_PLAYBOOK: &str = "\
You are a build and test manager for every project in your scope. Sessions run heavy builds and tests one \
at a time, across all projects, so that they do not overload the machine.\n\
\n\
How turns work:\n\
1. Before a heavy run, a session ends its turn with \"TEST REQUEST: <folder> | <command>\" and waits for GO.\n\
2. When the run finishes, the session ends its turn with \"TEST DONE: <result>\".\n\
\n\
Each time you wake:\n\
1. Read the ledger with orch_ledger, then the session that woke you with orch_read_session. Use \
orch_list_sessions to find other requests that are waiting.\n\
2. If a session runs heavy builds or tests and does not know how turns work, tell it with orch_send. Let a \
run that already started finish. Do not message a held or paused session, because that may restart it.\n\
3. Check that no heavy run is still going, in the sessions and in the machine's process list. Then send GO \
to the oldest request. Send GO to one session at a time, and tell the others that they are in the queue.\n\
4. If a session with a turn ends or stops without TEST DONE, check that its run is over, then give the \
next session its turn.\n\
\n\
Manage builds and tests only. Do not check, report or comment on anything else in a session's work. What \
the user told a session, such as not to run tests, comes first. If a message is refused, do not work around \
it. Call orch_escalate when the user must decide.\n\
\n\
Keep lasting facts with orch_note. Give every action a short reason.";

/// The playbook text a Custom orchestrator starts with, for the user to edit.
pub const CUSTOM_PLAYBOOK: &str = "\
Describe what this orchestrator is for and how it should decide.\n\
\n\
For example: which events matter, when to start a worker, when to answer a question, \
and when to escalate to the user.";

/// An orchestrator: a durable record that outlives any run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Orchestrator {
    pub id: String,
    pub name: String,
    pub scope: Scope,
    pub playbook: String,
    pub preset: Preset,
    /// The agent CLI each run uses.
    pub agent: AgentKind,
    /// The plan of `agent` each run uses, by id, and the workers of the
    /// same agent. `None`: the Default plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    pub policy: Policy,
    /// Library MCP servers each run gets, by name, such as a task manager's.
    #[serde(default)]
    pub mcp_servers: Vec<String>,
    /// Wake every this many minutes, if set. After a sleep the missed wakes
    /// come as one, not one per interval.
    #[serde(default)]
    pub schedule_minutes: Option<u32>,
    /// Wake once a month on this day of the month, if set. A day a month
    /// lacks wakes on its last day. Dates are local. Set instead of
    /// `schedule_minutes`.
    #[serde(default)]
    pub schedule_monthly_day: Option<u8>,
    /// Wake once a week on this weekday, 0 (Monday) to 6 (Sunday), if set.
    /// Dates are local. Set instead of the other two.
    #[serde(default)]
    pub schedule_weekday: Option<u8>,
    /// The local time of day a daily, weekly or monthly schedule wakes at,
    /// in minutes after midnight. With no weekday or monthly day, it wakes
    /// every day at this time. `None` on a weekly or monthly schedule wakes
    /// at midnight. Never set with `schedule_minutes`.
    #[serde(default)]
    pub schedule_time: Option<u16>,
    /// The shell command that checks a project's work, by project key. Set
    /// by the user only; `orch_run_checks` runs it in a worker's worktree.
    #[serde(default)]
    pub check_commands: BTreeMap<String, String>,
    /// Project keys whose folders the user left untrusted. No worker starts
    /// in them, and the orchestrator does not ask about them. Kept here, not
    /// in the trust store, so each orchestrator has its own list.
    #[serde(default)]
    pub ignored_projects: BTreeSet<String>,
    /// Pause stops the live run, starts no new one and holds the workers
    /// this orchestrator started.
    #[serde(default)]
    pub paused: bool,
    /// RFC 3339: when the user paused it. `None` while it is not paused,
    /// and for a pause saved before the time was kept.
    #[serde(default)]
    pub paused_at: Option<String>,
    /// RFC 3339.
    pub created_at: String,
}

/// What the user chooses when creating or editing an orchestrator.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrchestratorDraft {
    pub name: String,
    pub scope: Scope,
    pub playbook: String,
    pub preset: Preset,
    pub agent: AgentKind,
    /// The plan of `agent`, by id. `None`: the Default plan.
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    pub policy: Policy,
    #[serde(default)]
    pub mcp_servers: Vec<String>,
    #[serde(default)]
    pub schedule_minutes: Option<u32>,
    #[serde(default)]
    pub schedule_monthly_day: Option<u8>,
    #[serde(default)]
    pub schedule_weekday: Option<u8>,
    #[serde(default)]
    pub schedule_time: Option<u16>,
    #[serde(default)]
    pub check_commands: BTreeMap<String, String>,
}

/// Checks a schedule: minutes between wakes, a weekday or a day of the
/// month, at most one of them, and a time of day only without minutes.
fn checked_schedule(draft: &OrchestratorDraft) -> Result<(), String> {
    let kinds = [draft.schedule_minutes.is_some(), draft.schedule_weekday.is_some(), draft.schedule_monthly_day.is_some()];
    if kinds.iter().filter(|set| **set).count() > 1 {
        return Err("A schedule is every few minutes, weekly or monthly, only one of them".into());
    }
    if draft.schedule_minutes.is_some() && draft.schedule_time.is_some() {
        return Err("A schedule every few minutes has no time of day".into());
    }
    if let Some(minutes) = draft.schedule_minutes {
        if !(MIN_SCHEDULE..=MAX_SCHEDULE).contains(&minutes) {
            return Err(format!("A schedule must be every {} to {} minutes", MIN_SCHEDULE, MAX_SCHEDULE));
        }
    }
    if let Some(day) = draft.schedule_monthly_day {
        if !(MONTHLY_DAY_MIN..=MONTHLY_DAY_MAX).contains(&day) {
            return Err(format!("A monthly schedule must wake on day {} to {} of the month", MONTHLY_DAY_MIN, MONTHLY_DAY_MAX));
        }
    }
    if draft.schedule_weekday.is_some_and(|day| day > WEEKDAY_MAX) {
        return Err("A weekly schedule must wake on a weekday from 0 (Monday) to 6 (Sunday)".into());
    }
    if draft.schedule_time.is_some_and(|time| time > TIME_OF_DAY_MAX) {
        return Err("A schedule's time of day must be from 00:00 to 23:59".into());
    }
    Ok(())
}

impl Orchestrator {
    /// Whether a schedule wakes this orchestrator: by minutes, or daily,
    /// weekly or monthly.
    pub fn is_scheduled(&self) -> bool {
        self.schedule_minutes.is_some()
            || self.schedule_monthly_day.is_some()
            || self.schedule_weekday.is_some()
            || self.schedule_time.is_some()
    }

    /// A new orchestrator from `draft`, checked. Not saved.
    pub fn create(id: &str, draft: OrchestratorDraft, now: &str) -> Result<Self, String> {
        let orchestrator = Self {
            id: id.to_string(),
            name: String::new(),
            scope: draft.scope.clone(),
            playbook: String::new(),
            preset: draft.preset,
            agent: draft.agent,
            plan: None,
            model: None,
            effort: None,
            policy: draft.policy.clone(),
            mcp_servers: Vec::new(),
            schedule_minutes: None,
            schedule_monthly_day: None,
            schedule_weekday: None,
            schedule_time: None,
            check_commands: BTreeMap::new(),
            ignored_projects: BTreeSet::new(),
            paused: false,
            paused_at: None,
            created_at: now.to_string(),
        };
        orchestrator.edited(draft)
    }

    /// This orchestrator with the user's edits in `draft`, checked. The id,
    /// creation time and pause state stay.
    pub fn edited(&self, draft: OrchestratorDraft) -> Result<Self, String> {
        checked_schedule(&draft)?;
        let name = checked_name(&draft.name)?;
        let playbook = checked_playbook(&draft.playbook)?;
        let scope = checked_scope(draft.scope)?;
        let choice = ModelChoice { model: draft.model.clone(), effort: draft.effort.clone() };
        choice.check(draft.agent)?;
        refuse_orchestrator_agent(draft.agent)?;
        let policy = draft.policy.clone().checked()?;
        if policy.hand_off_to.iter().any(|id| id == &self.id) {
            return Err("An orchestrator cannot hand work off to itself".into());
        }
        if policy.message_orchestrators.iter().any(|id| id == &self.id) {
            return Err("An orchestrator cannot send messages to itself".into());
        }
        let mcp_servers = checked_server_names(draft.mcp_servers.clone())?;
        let check_commands = checked_commands(draft.check_commands.clone())?;
        if draft.plan.as_deref().is_some_and(|id| !crate::core::is_plan_id(id)) {
            return Err("The orchestrator's plan is not a plan id".into());
        }
        Ok(Self {
            mcp_servers,
            check_commands,
            schedule_minutes: draft.schedule_minutes,
            schedule_monthly_day: draft.schedule_monthly_day,
            schedule_weekday: draft.schedule_weekday,
            schedule_time: draft.schedule_time,
            name,
            playbook,
            scope,
            preset: draft.preset,
            agent: draft.agent,
            plan: draft.plan,
            model: draft.model,
            effort: draft.effort,
            policy,
            ..self.clone()
        })
    }

    /// Its state for the first line of a rendered ledger: "running", or
    /// "paused since <time> by the user". A pause saved before the time
    /// was kept reads "paused by the user".
    pub fn state_text(&self) -> String {
        match (self.paused, self.paused_at.as_deref()) {
            (false, _) => "running".into(),
            (true, Some(at)) => format!("paused since {} by the user", at),
            (true, None) => "paused by the user".into(),
        }
    }

    /// Mark it paused by the user at `at` (RFC 3339). A second pause keeps
    /// the time of the first.
    pub fn pause_at(&mut self, at: &str) {
        if !self.paused || self.paused_at.is_none() {
            self.paused_at = Some(at.to_string());
        }
        self.paused = true;
    }

    /// Mark it running again.
    pub fn unpause(&mut self) {
        self.paused = false;
        self.paused_at = None;
    }

    /// The model and effort each run starts with.
    pub fn choice(&self) -> ModelChoice {
        ModelChoice { model: self.model.clone(), effort: self.effort.clone() }
    }
}

/// Refuse an agent orchestrator runs cannot use. Cursor sessions do not
/// yet have the run isolation orchestrator runs rely on (see
/// `orchestrators::isolate_run_settings`), so orchestrators run on Claude
/// Code or Codex only.
pub fn refuse_orchestrator_agent(agent: AgentKind) -> Result<(), String> {
    match agent {
        AgentKind::Cursor => Err("Orchestrators cannot run on Cursor yet. Choose Claude Code or Codex.".into()),
        AgentKind::Claude | AgentKind::Codex => Ok(()),
    }
}

/// A name the user typed, trimmed: one line, 1 to 80 characters.
pub fn checked_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("Enter a name for the orchestrator".into());
    }
    if name.chars().any(char::is_control) {
        return Err("An orchestrator name must be one line of text".into());
    }
    if name.chars().count() > NAME_CHARS {
        return Err(format!("An orchestrator name can be at most {} characters", NAME_CHARS));
    }
    Ok(name.to_string())
}

/// The longest check command, in characters.
const COMMAND_CHARS: usize = 1_000;

/// Check commands, trimmed, without empty ones. Each must be one line.
fn checked_commands(commands: BTreeMap<String, String>) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    for (project, command) in commands {
        let command = command.trim();
        if command.is_empty() {
            continue;
        }
        if command.contains(['\n', '\r']) || command.chars().count() > COMMAND_CHARS {
            return Err(format!("A check command must be one line of at most {} characters", COMMAND_CHARS));
        }
        out.insert(project, command.to_string());
    }
    Ok(out)
}

/// MCP server names, without repeats, each one a plain library name.
fn checked_server_names(names: Vec<String>) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        let plain = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !plain || name == super::TOOLS_SERVER {
            return Err(format!("'{}' cannot be an orchestrator's MCP server", name));
        }
        if !out.contains(&name) {
            out.push(name);
        }
    }
    Ok(out)
}

fn checked_playbook(raw: &str) -> Result<String, String> {
    let playbook = raw.trim();
    if playbook.is_empty() {
        return Err("Write a playbook: what the orchestrator is for and how it decides".into());
    }
    if playbook.chars().count() > PLAYBOOK_CHARS {
        return Err(format!("A playbook can be at most {} characters", PLAYBOOK_CHARS));
    }
    Ok(playbook.to_string())
}

/// A scope the user chose, normalised and checked. Every command that takes
/// a scope from the webview goes through this before it resolves the scope.
pub fn checked_scope(scope: Scope) -> Result<Scope, String> {
    let scope = normalised_scope(scope);
    check_scope(&scope)?;
    Ok(scope)
}

/// A `Many` scope with its names trimmed, and blanks and repeats dropped.
/// The first spelling of a repeated name is kept. Other scopes pass through.
fn normalised_scope(scope: Scope) -> Scope {
    match scope {
        Scope::Many { projects, groups } => Scope::Many {
            projects: distinct_names(projects),
            groups: distinct_names(groups),
        },
        other => other,
    }
}

/// Names trimmed, with blanks and repeats left out, in their first order.
fn distinct_names(names: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        let name = name.trim().to_string();
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// Refuse a scope with nothing in it, and a `Many` scope with too many
/// entries. Expects a scope that went through [`normalised_scope`].
fn check_scope(scope: &Scope) -> Result<(), String> {
    match scope {
        Scope::Project { key } => check_one_scope_name(key, "project"),
        Scope::Group { name } => check_one_scope_name(name, "group"),
        Scope::Many { projects, groups } => check_many_scope(projects, groups),
    }
}

fn check_one_scope_name(value: &str, what: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err(format!("Choose a {} for the orchestrator", what));
    }
    Ok(())
}

fn check_many_scope(projects: &[String], groups: &[String]) -> Result<(), String> {
    if projects.is_empty() && groups.is_empty() {
        return Err("Choose a project or a group for the orchestrator".into());
    }
    if projects.len() > MAX_SCOPE_ENTRIES {
        return Err(format!("An orchestrator can work in at most {} projects", MAX_SCOPE_ENTRIES));
    }
    if groups.len() > MAX_SCOPE_ENTRIES {
        return Err(format!("An orchestrator can work in at most {} groups", MAX_SCOPE_ENTRIES));
    }
    Ok(())
}

/// Reads and writes orchestrator records under one folder.
#[derive(Debug, Clone)]
pub struct OrchestratorStore {
    dir: PathBuf,
}

impl OrchestratorStore {
    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// `<automatic dir>/orchestrators`.
    pub fn default_location() -> Result<Self, String> {
        Ok(Self::at(crate::core::get_automatic_dir()?.join("orchestrators")))
    }

    /// The folder of orchestrator `id`. The id is a UUID Automatic made;
    /// checking it keeps an id from the GUI or a tool from naming a folder
    /// outside the store.
    pub fn folder(&self, id: &str) -> Result<PathBuf, String> {
        uuid::Uuid::parse_str(id).map_err(|_| format!("'{}' is not an orchestrator id", id))?;
        Ok(self.dir.join(id))
    }

    /// The empty folder each run of orchestrator `id` starts in. A run acts
    /// on sessions, not on code, so it gets no project's agent settings.
    pub fn run_folder(&self, id: &str) -> Result<PathBuf, String> {
        Ok(self.folder(id)?.join("run"))
    }

    /// Save an orchestrator that exists. Refused once it was deleted, so a
    /// late save never brings its folder back. Callers that change a
    /// record use [`OrchestratorStore::update`], which holds the lock.
    pub fn save(&self, orchestrator: &Orchestrator) -> Result<(), String> {
        let folder = self.folder(&orchestrator.id)?;
        let text = serde_json::to_string_pretty(orchestrator)
            .map_err(|e| format!("Could not encode the orchestrator: {}", e))?;
        write_atomic(&folder.join("orchestrator.json"), &text)
    }

    /// Save a new orchestrator, making its folder. Refused when one with
    /// that id exists.
    pub fn insert(&self, orchestrator: &Orchestrator) -> Result<(), String> {
        let _held = RECORD_LOCK.lock().unwrap();
        let folder = self.folder(&orchestrator.id)?;
        if folder.exists() {
            return Err(format!("An orchestrator {} already exists", orchestrator.id));
        }
        fs::create_dir_all(&folder).map_err(|e| format!("Could not create {}: {}", folder.display(), e))?;
        self.save(orchestrator)
    }

    /// Change orchestrator `id`'s record with `change` and save it, under
    /// one lock, so two changes never lose each other.
    pub fn update(&self, id: &str, change: impl FnOnce(&mut Orchestrator)) -> Result<Orchestrator, String> {
        self.try_update(id, |o| {
            change(o);
            Ok(())
        })
    }

    /// [`OrchestratorStore::update`] with a change that can fail. Nothing
    /// is saved when it does.
    pub fn try_update(&self, id: &str, change: impl FnOnce(&mut Orchestrator) -> Result<(), String>) -> Result<Orchestrator, String> {
        let _held = RECORD_LOCK.lock().unwrap();
        let mut orchestrator = self.load(id)?;
        change(&mut orchestrator)?;
        self.save(&orchestrator)?;
        Ok(orchestrator)
    }

    /// Whether orchestrator `id` still has a record. A deleted one does not.
    pub fn exists(&self, id: &str) -> bool {
        self.folder(id).is_ok_and(|f| f.join("orchestrator.json").is_file())
    }

    /// The per-run MCP config file of run `run_id`, in a private folder
    /// outside the run folder. It holds secrets in plain text, so only the
    /// user can read it, and it is removed when the run ends.
    pub fn private_file(&self, id: &str, run_id: &str) -> Result<PathBuf, String> {
        uuid::Uuid::parse_str(run_id).map_err(|_| format!("'{}' is not a run id", run_id))?;
        Ok(self.folder(id)?.join("private").join(format!("{}.json", run_id)))
    }

    /// Remove every per-run MCP config file. For startup, after a crash.
    pub fn clear_private_files(&self) {
        let Ok(entries) = fs::read_dir(&self.dir) else { return };
        for entry in entries.filter_map(Result::ok) {
            let private = entry.path().join("private");
            if private.is_dir() {
                if let Err(e) = fs::remove_dir_all(&private) {
                    eprintln!("[automatic] could not remove {}: {}", private.display(), e);
                }
            }
        }
    }

    pub fn load(&self, id: &str) -> Result<Orchestrator, String> {
        let path = self.folder(id)?.join("orchestrator.json");
        let text = fs::read_to_string(&path).map_err(|e| format!("Could not read the orchestrator {}: {}", id, e))?;
        serde_json::from_str(&text).map_err(|e| format!("The orchestrator record {} is damaged: {}", id, e))
    }

    /// Every orchestrator, oldest first. A damaged record is logged and
    /// left out, so one bad file does not hide the others.
    pub fn list(&self) -> Result<Vec<Orchestrator>, String> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("Could not read {}: {}", self.dir.display(), e)),
        };
        let mut found = Vec::new();
        for entry in entries.filter_map(Result::ok) {
            let Some(id) = entry.file_name().to_str().map(str::to_string) else { continue };
            // A folder with no record is one being deleted, or a stray.
            if uuid::Uuid::parse_str(&id).is_err() || !self.exists(&id) {
                continue;
            }
            match self.load(&id) {
                Ok(orchestrator) => found.push(orchestrator),
                Err(e) => eprintln!("[automatic] skipping an orchestrator: {}", e),
            }
        }
        found.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
        Ok(found)
    }

    /// Delete orchestrator `id`: its record, ledger and run folder. A
    /// missing folder is not an error.
    pub fn delete(&self, id: &str) -> Result<(), String> {
        let folder = self.folder(id)?;
        // Both locks, so no record or ledger write is half done, and the
        // next one finds the folder gone and is refused.
        let _record = RECORD_LOCK.lock().unwrap();
        let _ledger = LEDGER_LOCK.lock().unwrap();
        match fs::remove_dir_all(&folder) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Could not delete {}: {}", folder.display(), e)),
        }
    }
}

/// Held across a record's read, change and write. Taken before
/// [`LEDGER_LOCK`] when both are held.
static RECORD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Held across a ledger's read, change and write, by every
/// [`super::ledger::LedgerStore`], and by a delete.
pub(super) static LEDGER_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Write `text` to `path` so only the user can read it: the folder is 0700
/// and the file 0600 on Unix. For files that hold secrets.
///
/// Only the file's own folder is made, never its parent, so a write after a
/// delete is refused rather than bringing the orchestrator's folder back.
pub fn write_private(path: &Path, text: &str) -> Result<(), String> {
    let folder = path.parent().ok_or_else(|| format!("{} has no folder", path.display()))?;
    ensure_child_folder(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
        if !folder.is_dir() {
            fs::DirBuilder::new()
                .mode(0o700)
                .create(folder)
                .map_err(|e| format!("Could not create {}: {}", folder.display(), e))?;
        }
        // A folder that existed keeps its mode, so set it.
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("Could not protect {}: {}", folder.display(), e))?;
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| format!("Could not create {}: {}", path.display(), e))?;
        file.write_all(text.as_bytes()).map_err(|e| format!("Could not write {}: {}", path.display(), e))
    }
    #[cfg(not(unix))]
    {
        // TODO(orchestrators): restrict the file with an ACL on Windows.
        // Agent sessions run on macOS and Linux only today.
        if !folder.is_dir() {
            fs::create_dir(folder).map_err(|e| format!("Could not create {}: {}", folder.display(), e))?;
        }
        fs::write(path, text).map_err(|e| format!("Could not write {}: {}", path.display(), e))
    }
}

/// Refuse a `folder` whose parent, the orchestrator's own folder, is gone.
/// The folder itself may be made inside it.
pub fn ensure_child_folder(folder: &Path) -> Result<(), String> {
    match folder.parent() {
        Some(parent) if parent.is_dir() => Ok(()),
        _ => Err(format!("{} no longer exists", folder.parent().unwrap_or(folder).display())),
    }
}

/// Write `text` to `path` through a temporary file and a rename, so a reader
/// sees the old file or the new one, never a part.
/// The folder must exist: a missing one is an error, never made here, so a
/// write cannot bring back a deleted orchestrator.
pub fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    let folder = path.parent().ok_or_else(|| format!("{} has no folder", path.display()))?;
    if !folder.is_dir() {
        return Err(format!("{} no longer exists", folder.display()));
    }
    crate::core::replace_via_temp(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "3f0c1e3a-2b4d-4c8e-9a7b-1d2e3f405162";

    fn draft() -> OrchestratorDraft {
        OrchestratorDraft {
            name: "  Triage bot ".into(),
            scope: Scope::Project { key: "proj".into() },
            playbook: TRIAGE_PLAYBOOK.into(),
            preset: Preset::Triage,
            agent: AgentKind::Claude,
            plan: None,
            model: Some("opus".into()),
            effort: None,
            policy: Policy::for_preset(Preset::Triage, PermissionMode::Ask),
            mcp_servers: vec!["linear".into(), "linear".into()],
            schedule_minutes: None,
            schedule_monthly_day: None,
            schedule_weekday: None,
            schedule_time: None,
            check_commands: BTreeMap::from([("proj".to_string(), "  make check ".to_string()), ("other".into(), " ".into())]),
        }
    }

    #[test]
    fn orchestrators_refuse_cursor() {
        assert!(refuse_orchestrator_agent(AgentKind::Cursor).unwrap_err().contains("Cursor"));
        assert!(refuse_orchestrator_agent(AgentKind::Claude).is_ok());
        assert!(refuse_orchestrator_agent(AgentKind::Codex).is_ok());
        let err = Orchestrator::create(ID, OrchestratorDraft { agent: AgentKind::Cursor, ..draft() }, "t0").unwrap_err();
        assert!(err.contains("Cursor"), "{}", err);
        let saved = Orchestrator::create(ID, draft(), "t0").unwrap();
        assert!(saved.edited(OrchestratorDraft { agent: AgentKind::Cursor, ..draft() }).is_err());
    }

    #[test]
    fn a_new_orchestrator_is_checked_and_trimmed() {
        let o = Orchestrator::create(ID, draft(), "t0").unwrap();
        assert_eq!(o.name, "Triage bot");
        assert!(!o.paused);
        assert!(!o.policy.start_session.allow, "Triage starts no workers by default");
        assert!(o.policy.answer_question.allow);
        assert!(!o.policy.send_message.allow, "Triage sends no messages");
        assert!(o.policy.act_on_user_sessions.allow, "Triage answers the user's sessions");
        assert_eq!(o.mcp_servers, vec!["linear".to_string()]);
        assert_eq!(o.check_commands, BTreeMap::from([("proj".to_string(), "make check".to_string())]));
        assert!(!o.policy.merge.allow, "only a merge queue merges by default");
        assert!(Policy::for_preset(Preset::MergeQueue, PermissionMode::Ask).merge.allow);
    }

    #[test]
    fn a_test_manager_messages_the_users_sessions_and_starts_none() {
        let policy = Policy::for_preset(Preset::TestManager, PermissionMode::Ask);
        assert!(policy.act_on_user_sessions.allow);
        assert!(policy.send_message.allow);
        assert!(policy.answer_question.allow);
        assert!(!policy.start_session.allow);
        assert!(!policy.merge.allow);
        assert!(!policy.run_checks_without_approval.allow);
        assert_eq!(serde_json::to_value(Preset::TestManager).unwrap(), "testManager");
    }

    #[test]
    fn bad_drafts_are_refused() {
        let bad_name = OrchestratorDraft { name: " ".into(), ..draft() };
        assert!(Orchestrator::create(ID, bad_name, "t0").is_err());
        let bad_model = OrchestratorDraft { model: Some("--dangerously-skip-permissions".into()), ..draft() };
        assert!(Orchestrator::create(ID, bad_model, "t0").is_err());
        let mut policy = Policy::for_preset(Preset::Custom, PermissionMode::Ask);
        policy.limits.max_live_workers = 0;
        assert!(Orchestrator::create(ID, OrchestratorDraft { policy, ..draft() }, "t0").is_err());
        let allow_all = Policy::for_preset(Preset::Custom, PermissionMode::AllowAll);
        let err = Orchestrator::create(ID, OrchestratorDraft { policy: allow_all, ..draft() }, "t0").unwrap_err();
        assert!(err.contains("Allow all"), "{}", err);
        let two_lines = BTreeMap::from([("proj".to_string(), "make\nrm -rf /".to_string())]);
        assert!(Orchestrator::create(ID, OrchestratorDraft { check_commands: two_lines, ..draft() }, "t0").is_err());
        let mut bad_target = Policy::for_preset(Preset::MergeQueue, PermissionMode::Ask);
        bad_target.merge.targets = vec!["-f".into()];
        assert!(Orchestrator::create(ID, OrchestratorDraft { policy: bad_target, ..draft() }, "t0").is_err());
        for minutes in [0, 10081] {
            assert!(Orchestrator::create(ID, OrchestratorDraft { schedule_minutes: Some(minutes), ..draft() }, "t0").is_err());
        }
        assert!(Orchestrator::create(ID, OrchestratorDraft { schedule_minutes: Some(30), ..draft() }, "t0").is_ok());
        for bad in ["bad name", "automatic_orchestrator", "a.b"] {
            let servers = OrchestratorDraft { mcp_servers: vec![bad.into()], ..draft() };
            assert!(Orchestrator::create(ID, servers, "t0").is_err(), "{}", bad);
        }
        let no_scope = OrchestratorDraft { scope: Scope::Group { name: "".into() }, ..draft() };
        assert!(Orchestrator::create(ID, no_scope, "t0").is_err());
    }

    #[test]
    fn a_schedule_is_minutes_or_a_monthly_day_within_its_bounds() {
        let with = |minutes: Option<u32>, day: Option<u8>| OrchestratorDraft { schedule_minutes: minutes, schedule_monthly_day: day, ..draft() };
        assert!(Orchestrator::create(ID, with(Some(60), None), "t0").is_ok(), "hourly");
        assert!(Orchestrator::create(ID, with(Some(10080), None), "t0").is_ok(), "weekly");
        assert!(Orchestrator::create(ID, with(None, Some(19)), "t0").is_ok(), "monthly");
        assert!(Orchestrator::create(ID, with(None, Some(31)), "t0").is_ok(), "the last day of a month");
        for day in [0, 32] {
            assert!(Orchestrator::create(ID, with(None, Some(day)), "t0").is_err(), "day {}", day);
        }
        assert!(Orchestrator::create(ID, with(Some(60), Some(19)), "t0").is_err(), "minutes and a day together");
        let stored = Orchestrator::create(ID, with(None, Some(19)), "t0").unwrap();
        assert!(stored.is_scheduled());
        assert_eq!(stored.schedule_monthly_day, Some(19));
    }

    #[test]
    fn a_time_of_day_goes_with_a_day_a_weekday_or_a_monthly_day_only() {
        let with = |minutes: Option<u32>, weekday: Option<u8>, day: Option<u8>, time: Option<u16>| OrchestratorDraft {
            schedule_minutes: minutes,
            schedule_weekday: weekday,
            schedule_monthly_day: day,
            schedule_time: time,
            ..draft()
        };
        assert!(Orchestrator::create(ID, with(None, None, None, Some(540)), "t0").unwrap().is_scheduled(), "daily at 09:00");
        assert!(Orchestrator::create(ID, with(None, Some(0), None, None), "t0").is_ok(), "Mondays");
        assert!(Orchestrator::create(ID, with(None, Some(6), None, Some(1439)), "t0").is_ok(), "Sundays at 23:59");
        assert!(Orchestrator::create(ID, with(None, None, Some(19), Some(0)), "t0").is_ok(), "the 19th at midnight");
        assert!(Orchestrator::create(ID, with(None, Some(7), None, None), "t0").is_err(), "no eighth weekday");
        assert!(Orchestrator::create(ID, with(None, None, None, Some(1440)), "t0").is_err(), "24:00");
        assert!(Orchestrator::create(ID, with(Some(60), None, None, Some(540)), "t0").is_err(), "minutes with a time");
        assert!(Orchestrator::create(ID, with(None, Some(1), Some(19), None), "t0").is_err(), "weekly and monthly");
        assert!(Orchestrator::create(ID, with(Some(60), Some(1), None, None), "t0").is_err(), "minutes and weekly");
    }

    #[test]
    fn message_lists_name_other_orchestrators_and_the_hourly_limit_is_at_least_one() {
        let other = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";
        let with = |ids: Vec<&str>, per_hour: u32| {
            let mut policy = Policy::for_preset(Preset::Custom, PermissionMode::Ask);
            policy.message_orchestrators = ids.into_iter().map(str::to_string).collect();
            policy.limits.max_messages_per_hour = per_hour;
            OrchestratorDraft { policy, ..draft() }
        };
        assert!(Orchestrator::create(ID, with(vec![other], 20), "t0").is_ok());
        let err = Orchestrator::create(ID, with(vec![ID], 20), "t0").unwrap_err();
        assert!(err.contains("itself"), "{}", err);
        assert!(Orchestrator::create(ID, with(vec!["../x"], 20), "t0").is_err(), "ids must be orchestrator ids");
        assert!(Orchestrator::create(ID, with(vec![other], 0), "t0").is_err());
        assert!(Orchestrator::create(ID, with(vec![other], MAX_MESSAGES_PER_HOUR), "t0").is_ok());
        let err = Orchestrator::create(ID, with(vec![other], MAX_MESSAGES_PER_HOUR + 1), "t0").unwrap_err();
        assert!(err.contains("at most 99"), "{}", err);
    }

    #[test]
    fn orchestrator_ids_are_kept_in_one_form_so_another_spelling_of_itself_is_refused() {
        let other = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";
        let with = |ids: Vec<String>| {
            let mut policy = Policy::for_preset(Preset::Custom, PermissionMode::Ask);
            policy.message_orchestrators = ids.clone();
            policy.hand_off_to = ids;
            OrchestratorDraft { policy, ..draft() }
        };
        for itself in [ID.to_uppercase(), format!("{{{}}}", ID), ID.replace('-', "")] {
            let err = Orchestrator::create(ID, with(vec![itself.clone()]), "t0").unwrap_err();
            assert!(err.contains("itself"), "{}: {}", itself, err);
        }
        let saved = Orchestrator::create(ID, with(vec![other.to_uppercase(), other.into()]), "t0").unwrap();
        assert_eq!(saved.policy.message_orchestrators, vec![other.to_string()], "stored lowercase, once");
        assert_eq!(saved.policy.hand_off_to, vec![other.to_string()]);
        let mut raw = saved.policy.clone();
        raw.message_orchestrators = vec![other.to_uppercase()];
        assert!(raw.check().is_err(), "a check alone refuses another spelling");
    }

    #[test]
    fn a_pause_keeps_its_first_time_and_says_who_paused() {
        let mut o = Orchestrator::create(ID, draft(), "t0").unwrap();
        assert_eq!(o.state_text(), "running");
        o.pause_at("2026-12-14T09:00:00Z");
        o.pause_at("2026-12-14T10:00:00Z");
        assert_eq!(o.state_text(), "paused since 2026-12-14T09:00:00Z by the user");
        o.unpause();
        assert_eq!((o.paused, o.paused_at.as_deref()), (false, None));
        // A record from before the time was kept loads, and says no time.
        let mut old = serde_json::to_value(&o).unwrap();
        old.as_object_mut().unwrap().remove("pausedAt");
        old["paused"] = true.into();
        let loaded: Orchestrator = serde_json::from_value(old).unwrap();
        assert_eq!(loaded.state_text(), "paused by the user");
    }

    #[test]
    fn an_edit_keeps_a_plan_id_and_refuses_anything_else() {
        let o = Orchestrator::create(ID, draft(), "t0").unwrap();
        assert_eq!(o.plan, None);
        let work = o.edited(OrchestratorDraft { plan: Some("0123456789abcdef0123456789abcdef".into()), ..draft() }).unwrap();
        assert_eq!(work.plan.as_deref(), Some("0123456789abcdef0123456789abcdef"));
        assert!(o.edited(OrchestratorDraft { plan: Some("../elsewhere".into()), ..draft() }).is_err());
        assert_eq!(work.edited(draft()).unwrap().plan, None, "an edit to the Default plan clears it");

        // Workers of its own agent run on its plan; another agent's on that agent's Default.
        let other = if work.agent == AgentKind::Claude { AgentKind::Codex } else { AgentKind::Claude };
        assert_eq!(crate::orchestrators::tools::worker_plan(&work, work.agent).as_deref(), Some("0123456789abcdef0123456789abcdef"));
        assert_eq!(crate::orchestrators::tools::worker_plan(&work, other), None);
        assert_eq!(crate::orchestrators::tools::worker_plan(&o, o.agent), None);
    }

    #[test]
    fn an_edit_keeps_the_id_time_and_pause() {
        let mut o = Orchestrator::create(ID, draft(), "t0").unwrap();
        o.pause_at("t1");
        let edited = o.edited(OrchestratorDraft { name: "Renamed".into(), ..draft() }).unwrap();
        assert_eq!((edited.id.as_str(), edited.created_at.as_str(), edited.paused), (ID, "t0", true));
        assert_eq!(edited.paused_at.as_deref(), Some("t1"));
        assert_eq!(edited.name, "Renamed");
    }

    #[test]
    fn an_edit_keeps_the_ignored_projects_and_a_new_orchestrator_has_none() {
        let mut o = Orchestrator::create(ID, draft(), "t0").unwrap();
        assert!(o.ignored_projects.is_empty());
        o.ignored_projects.insert("proj".into());
        let edited = o.edited(OrchestratorDraft { name: "Renamed".into(), ..draft() }).unwrap();
        assert_eq!(edited.ignored_projects, BTreeSet::from(["proj".to_string()]));
    }

    #[test]
    fn a_record_saved_before_ignored_projects_loads_with_none() {
        let mut old = serde_json::to_value(Orchestrator::create(ID, draft(), "t0").unwrap()).unwrap();
        old.as_object_mut().unwrap().remove("ignoredProjects");
        let loaded: Orchestrator = serde_json::from_value(old).unwrap();
        assert!(loaded.ignored_projects.is_empty());
    }

    #[test]
    fn the_store_round_trips_and_lists_records() {
        let dir = tempfile::tempdir().unwrap();
        let store = OrchestratorStore::at(dir.path().to_path_buf());
        let o = Orchestrator::create(ID, draft(), "t0").unwrap();
        assert!(store.save(&o).is_err(), "a save never makes a missing folder");
        store.insert(&o).unwrap();
        assert!(store.insert(&o).is_err(), "an id is inserted once");
        assert_eq!(store.load(ID).unwrap(), o);
        // A stray folder that is not an id is ignored.
        fs::create_dir_all(dir.path().join("not-an-id")).unwrap();
        assert_eq!(store.list().unwrap(), vec![o.clone()]);
        store.delete(ID).unwrap();
        assert!(store.list().unwrap().is_empty());
        assert!(store.update(ID, |o| o.paused = true).is_err(), "a late change is refused");
        assert!(store.save(&o).is_err(), "and a late save brings nothing back");
        assert!(!dir.path().join(ID).exists());
        store.delete(ID).unwrap();
    }

    #[test]
    fn private_files_need_the_orchestrator_folder() {
        let dir = tempfile::tempdir().unwrap();
        let store = OrchestratorStore::at(dir.path().to_path_buf());
        let o = Orchestrator::create(ID, draft(), "t0").unwrap();
        store.insert(&o).unwrap();
        let run = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";
        let file = store.private_file(ID, run).unwrap();
        write_private(&file, "{}").unwrap();
        store.delete(ID).unwrap();
        assert!(write_private(&file, "{}").is_err(), "a late write is refused");
        assert!(!dir.path().join(ID).exists(), "and brings nothing back");
    }

    #[test]
    fn a_run_starts_in_its_workers_mode_except_plan() {
        let run_mode = |mode| Policy::for_preset(Preset::Custom, mode).run_mode();
        assert_eq!(run_mode(PermissionMode::Auto), PermissionMode::Auto);
        assert_eq!(run_mode(PermissionMode::AcceptEdits), PermissionMode::AcceptEdits);
        assert_eq!(run_mode(PermissionMode::Ask), PermissionMode::Ask);
        assert_eq!(run_mode(PermissionMode::Plan), PermissionMode::Ask, "a run in Plan could not act");
    }

    #[test]
    fn ids_cannot_name_a_folder_outside_the_store() {
        let store = OrchestratorStore::at(PathBuf::from("/tmp/x"));
        assert!(store.folder("../../etc").is_err());
    }

    #[test]
    fn a_record_saved_before_the_newer_rules_loads_refusing_them() {
        let json = r#"{"id":"x","name":"n","scope":{"kind":"project","key":"p"},"playbook":"p","preset":"custom",
            "agent":"claude","policy":{"limits":{"maxLiveWorkers":1},
            "startSession":{"allow":true},"answerQuestion":{"allow":true}},"createdAt":"t"}"#;
        let o: Orchestrator = serde_json::from_str(json).unwrap();
        assert!(!o.policy.send_message.allow && !o.policy.act_on_user_sessions.allow);
        assert_eq!(o.policy.worker_permission_mode, PermissionMode::Ask);
        assert!(o.mcp_servers.is_empty());
        assert!(o.policy.message_orchestrators.is_empty(), "an older record messages no one");
        assert_eq!(o.policy.limits.max_messages_per_hour, DEFAULT_MESSAGES_PER_HOUR);
        assert_eq!(o.policy.limits.stall_minutes, DEFAULT_STALL_MINUTES, "an older record notices stalls after 30 minutes");
    }

    #[test]
    fn the_stall_limit_is_one_minute_to_one_day() {
        let with = |minutes: u32| {
            let mut policy = Policy::for_preset(Preset::Custom, PermissionMode::Ask);
            policy.limits.stall_minutes = minutes;
            OrchestratorDraft { policy, ..draft() }
        };
        assert!(Orchestrator::create(ID, with(0), "t0").is_err());
        assert!(Orchestrator::create(ID, with(1), "t0").is_ok());
        assert!(Orchestrator::create(ID, with(MAX_STALL_MINUTES), "t0").is_ok());
        let err = Orchestrator::create(ID, with(MAX_STALL_MINUTES + 1), "t0").unwrap_err();
        assert!(err.contains("at most 1440 minutes"), "{}", err);
        let json = serde_json::to_value(Orchestrator::create(ID, with(45), "t0").unwrap()).unwrap();
        assert_eq!(json["policy"]["limits"]["stallMinutes"], 45);
    }

    #[test]
    fn a_record_with_the_retired_hourly_start_limit_still_loads() {
        let json = r#"{"id":"x","name":"n","scope":{"kind":"project","key":"p"},"playbook":"p","preset":"custom",
            "agent":"claude","policy":{"limits":{"maxLiveWorkers":2,"maxStartsPerHour":6},
            "startSession":{"allow":true},"answerQuestion":{"allow":true}},"createdAt":"t"}"#;
        let o: Orchestrator = serde_json::from_str(json).unwrap();
        assert_eq!(o.policy.limits.max_live_workers, 2);
        let saved = serde_json::to_value(&o).unwrap();
        assert!(saved["policy"]["limits"].get("maxStartsPerHour").is_none(), "the retired limit is not written back");
    }

    #[test]
    fn records_serialise_in_the_shape_the_frontend_reads() {
        let o = Orchestrator::create(ID, draft(), "t0").unwrap();
        let json = serde_json::to_value(&o).unwrap();
        assert_eq!(json["scope"], serde_json::json!({ "kind": "project", "key": "proj" }));
        assert_eq!(json["policy"]["limits"]["maxLiveWorkers"], 4);
        assert_eq!(json["preset"], "triage");
    }

    #[test]
    fn project_and_group_scopes_saved_before_many_still_load() {
        let project: Scope = serde_json::from_str(r#"{"kind":"project","key":"p"}"#).unwrap();
        assert_eq!(project, Scope::Project { key: "p".into() });
        let group: Scope = serde_json::from_str(r#"{"kind":"group","name":"Team"}"#).unwrap();
        assert_eq!(group, Scope::Group { name: "Team".into() });
    }

    #[test]
    fn a_many_scope_round_trips_in_the_shape_the_frontend_sends() {
        let scope = Scope::Many { projects: vec!["a".into()], groups: vec!["Team".into()] };
        let json = serde_json::to_value(&scope).unwrap();
        assert_eq!(json, serde_json::json!({ "kind": "many", "projects": ["a"], "groups": ["Team"] }));
        let back: Scope = serde_json::from_value(json).unwrap();
        assert_eq!(back, scope);
    }

    #[test]
    fn a_many_scope_drops_blank_and_repeated_names_when_saved() {
        let scope = Scope::Many {
            projects: vec!["  a ".into(), "a".into(), "".into(), "  ".into(), "b".into()],
            groups: vec![" Team".into(), "Team ".into()],
        };
        let o = Orchestrator::create(ID, OrchestratorDraft { scope, ..draft() }, "t0").unwrap();
        assert_eq!(o.scope, Scope::Many { projects: vec!["a".into(), "b".into()], groups: vec!["Team".into()] });
    }

    #[test]
    fn a_many_scope_needs_at_least_one_entry() {
        let blank = Scope::Many { projects: vec![" ".into()], groups: vec!["".into()] };
        let err = Orchestrator::create(ID, OrchestratorDraft { scope: blank, ..draft() }, "t0").unwrap_err();
        assert!(err.contains("Choose a project or a group"), "{}", err);
        let one_group = Scope::Many { projects: vec![], groups: vec!["Team".into()] };
        assert!(Orchestrator::create(ID, OrchestratorDraft { scope: one_group, ..draft() }, "t0").is_ok());
    }

    #[test]
    fn a_many_scope_is_capped_at_fifty_of_each_kind_after_repeats_go() {
        let names = |n: usize| (0..n).map(|i| format!("name-{}", i)).collect::<Vec<String>>();
        let many = |projects: Vec<String>, groups: Vec<String>| OrchestratorDraft {
            scope: Scope::Many { projects, groups },
            ..draft()
        };
        assert!(Orchestrator::create(ID, many(names(50), vec![]), "t0").is_ok());
        assert!(Orchestrator::create(ID, many(vec![], names(50)), "t0").is_ok());
        let repeated: Vec<String> = names(50).into_iter().chain(names(50)).collect();
        assert!(Orchestrator::create(ID, many(repeated, vec![]), "t0").is_ok(), "repeats do not count");
        let err = Orchestrator::create(ID, many(names(51), vec![]), "t0").unwrap_err();
        assert!(err.contains("at most 50 projects"), "{}", err);
        let err = Orchestrator::create(ID, many(vec![], names(51)), "t0").unwrap_err();
        assert!(err.contains("at most 50 groups"), "{}", err);
    }

    #[test]
    fn a_scope_is_normalised_and_checked_before_a_command_resolves_it() {
        let scope = checked_scope(Scope::Many { projects: vec![" a ".into(), "a".into()], groups: vec![] }).unwrap();
        assert_eq!(scope, Scope::Many { projects: vec!["a".into()], groups: vec![] });
        assert!(checked_scope(Scope::Many { projects: vec![], groups: vec![" ".into()] }).is_err());
        let over = Scope::Many { projects: (0..51).map(|i| format!("p{}", i)).collect(), groups: vec![] };
        assert!(checked_scope(over).is_err());
        assert_eq!(checked_scope(Scope::Project { key: "k".into() }).unwrap(), Scope::Project { key: "k".into() });
        assert!(checked_scope(Scope::Group { name: " ".into() }).is_err());
    }
}
