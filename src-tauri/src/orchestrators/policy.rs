//! Policy checks. The engine runs them inside the tools, so the model never
//! decides what it is allowed to do. Each check is pure and returns the rule
//! that refused, so the tool can say which rule it was and log it.

use crate::agent_sessions::mode::PermissionMode;

use super::record::Policy;

/// Why a policy refused an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The rule's path in the policy, such as `limits.max_live_workers`.
    pub rule: &'static str,
    /// What the user or model reads.
    pub message: String,
}

/// The rule that caps how many of an orchestrator's sessions may work at
/// once. Its refusal is a wait for a free slot, never a question for the
/// user.
pub const LIVE_WORKERS_RULE: &str = "limits.max_live_workers";

impl Refusal {
    fn new(rule: &'static str, message: impl Into<String>) -> Self {
        Self { rule, message: message.into() }
    }

    /// Whether this refusal only waits for one of the orchestrator's own
    /// sessions to free a slot. The user is not asked about it: the router
    /// wakes the orchestrator when one of its sessions ends a turn, and it
    /// tries again then.
    pub fn waits_for_slot(&self) -> bool {
        self.rule == LIVE_WORKERS_RULE
    }

    /// The text a tool returns: the rule, the reason and what to do instead.
    pub fn tool_text(&self) -> String {
        if self.waits_for_slot() {
            return format!(
                "Refused by policy rule `{}`: {} This is a wait, not a question for the user, so do not escalate it. \
                 Automatic wakes you when one of your sessions ends a turn or ends. Try again then.",
                self.rule, self.message
            );
        }
        format!(
            "Refused by policy rule `{}`: {} If the user should decide, call orch_escalate.",
            self.rule, self.message
        )
    }

    /// [`Refusal::tool_text`] for a refusal about a session that is not
    /// the orchestrator's concern (see [`check_concern`]). The user's
    /// setting already decided it, so the run is told not to ask.
    pub fn unconcerned_text(&self) -> String {
        format!("Refused by policy rule `{}`: {} Leave that session alone, and do not escalate this.", self.rule, self.message)
    }
}

/// What a start would add to, counted by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartLoad {
    /// Units of work this orchestrator started that hold a slot. An author
    /// and its reviews are one unit, which holds a slot when any of them
    /// does, as
    /// [`WorkerInfo::holds_slot`](super::control::WorkerInfo::holds_slot)
    /// decides.
    pub live_workers: usize,
    /// The unit the new or woken session belongs to already holds a slot,
    /// so it takes none more.
    pub unit_live: bool,
    /// Each unit that holds a slot, as one line such as
    /// "fc80a149 [VEL-674] working", so a refusal names them.
    pub holders: Vec<String>,
}

/// The session an acting tool would act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    /// This orchestrator started the session.
    pub started_by_me: bool,
    /// The session's permission mode now.
    pub mode: PermissionMode,
}

/// Who a worker belongs to, from the point of view of an orchestrator
/// that wants to act on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// The calling orchestrator started it.
    Me,
    /// Another orchestrator started it and lists the caller in its
    /// `hand_off_to`.
    HandedOff,
    /// Another orchestrator started it and does not hand it off.
    Other,
    /// The user started it.
    User,
}

/// The owner of a worker started by `worker_orchestrator` (`None` for the
/// user), for `caller`. `hand_off_to` is the starting orchestrator's list.
pub fn owner(caller: &str, worker_orchestrator: Option<&str>, hand_off_to: &[String]) -> Owner {
    match worker_orchestrator {
        None => Owner::User,
        Some(id) if id == caller => Owner::Me,
        Some(_) if hand_off_to.iter().any(|h| h == caller) => Owner::HandedOff,
        Some(_) => Owner::Other,
    }
}

/// Whether an orchestrator may hear a session's events and raise it with
/// the user: a session it started or was handed, or any session when the
/// user lets it act on sessions it did not start.
pub fn check_concern(policy: &Policy, owner: Owner) -> Result<(), Refusal> {
    match owner {
        Owner::Me | Owner::HandedOff => Ok(()),
        Owner::Other | Owner::User if policy.act_on_user_sessions.allow => Ok(()),
        Owner::Other | Owner::User => Err(Refusal::new(
            "act_on_user_sessions.allow",
            "This orchestrator may not act on sessions it did not start.",
        )),
    }
}

/// Whether the caller may review, check, merge, hold, resume or archive a
/// worker it does not own outright: only one handed off to it.
pub fn check_owner(owner: Owner) -> Result<(), Refusal> {
    match owner {
        Owner::Me | Owner::HandedOff => Ok(()),
        Owner::Other => Err(Refusal::new(
            "hand_off_to",
            "Another orchestrator started that session and has not handed its work to this one.",
        )),
        Owner::User => Err(Refusal::new("act_on_user_sessions", "An orchestrator never changes a session the user started.")),
    }
}

/// What the engine knows when an orchestrator asks to merge a worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeFacts {
    pub owner: Owner,
    /// The `merge.allow` of the orchestrator that started the worker. The
    /// caller's own `merge.allow` is checked too.
    pub author_allows_merge: bool,
    pub mode: PermissionMode,
    pub target: String,
    /// The review approved the branch's current head.
    pub approved: bool,
    /// Checks passed on the branch's current head, or none are required
    /// because the project has no check command.
    pub checks_passed: bool,
    /// Files that would conflict. Empty for a clean merge.
    pub conflicts: Vec<String>,
}

/// Whether the orchestrator may merge this worker at all: its rules, the
/// owner, the author's rules, the session's mode and the target. Checked
/// before anything is recorded, even "already merged".
pub fn check_merge_authority(policy: &Policy, facts: &MergeFacts) -> Result<(), Refusal> {
    if !policy.merge.allow {
        return Err(Refusal::new("merge.allow", "This orchestrator may not merge."));
    }
    check_owner(facts.owner)?;
    if !facts.author_allows_merge {
        return Err(Refusal::new(
            "merge.allow",
            "The orchestrator that started this session does not allow its work to be merged.",
        ));
    }
    check_target_mode(Target { started_by_me: true, mode: facts.mode })?;
    if !policy.merge.targets.iter().any(|t| t == &facts.target) {
        return Err(Refusal::new("merge.targets", format!("This orchestrator may not merge into {}.", facts.target)));
    }
    Ok(())
}

/// Whether the work is ready to merge: an approved review and passing
/// checks (when required) on its current head, and no conflicts.
pub fn check_merge_conditions(facts: &MergeFacts) -> Result<(), Refusal> {
    if !facts.approved {
        return Err(Refusal::new("merge.when.review", "The branch's current head has no approved review."));
    }
    if !facts.checks_passed {
        return Err(Refusal::new("merge.when.checks", "Checks have not passed on the branch's current head."));
    }
    if !facts.conflicts.is_empty() {
        return Err(Refusal::new(
            "merge.when.conflicts",
            format!("The branch conflicts with {} in: {}.", facts.target, facts.conflicts.join(", ")),
        ));
    }
    Ok(())
}

/// Both merge checks.
pub fn check_merge(policy: &Policy, facts: &MergeFacts) -> Result<(), Refusal> {
    check_merge_authority(policy, facts)?;
    check_merge_conditions(facts)
}

/// Whether a worker may run in the project's main checkout rather than a
/// worktree of its own.
pub fn check_main_checkout(policy: &Policy) -> Result<(), Refusal> {
    if !policy.workers_in_main_checkout.allow {
        return Err(Refusal::new(
            "workers_in_main_checkout.allow",
            "Workers start in a worktree of their own. This orchestrator may not start one in the main checkout.",
        ));
    }
    Ok(())
}

/// What is known about a plan's weekly use.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlanUse {
    /// No session has reported usage.
    Unknown,
    /// Usage was reported, and the plan has no weekly limit.
    NoWeeklyLimit,
    /// The weekly limit is this percent used.
    Used(f64),
}

/// Whether the plan's weekly use, as the agent last reported it, leaves
/// room for another start. A plan with no weekly limit always does. With
/// nothing reported, a limit below 100% refuses: the use could already be
/// past it.
pub fn check_plan_share(policy: &Policy, used: PlanUse) -> Result<(), Refusal> {
    match (policy.limits.max_weekly_plan_percent, used) {
        (Some(max), PlanUse::Used(used)) if used >= f64::from(max) => Err(Refusal::new(
            "limits.max_weekly_plan_percent",
            format!("The plan's weekly limit is {:.0}% used, at or over the {}% allowed.", used, max),
        )),
        (Some(max), PlanUse::Unknown) if max < 100 => Err(Refusal::new(
            "limits.max_weekly_plan_percent",
            "No session has reported the plan's weekly use yet, so starts wait until one does. Open a session with this agent to report it.",
        )),
        _ => Ok(()),
    }
}

/// Whether the orchestrator may start a worker in `project` (a key already
/// checked to be in its scope), given its current `load`.
pub fn check_start(policy: &Policy, project: &str, load: StartLoad) -> Result<(), Refusal> {
    if !policy.start_session.allow {
        return Err(Refusal::new("start_session.allow", "This orchestrator may not start sessions."));
    }
    let projects = &policy.start_session.projects;
    if !projects.is_empty() && !projects.iter().any(|p| p == project) {
        return Err(Refusal::new(
            "start_session.projects",
            "This orchestrator may not start sessions in that project.",
        ));
    }
    check_live_workers(policy, load)
}

/// Whether the orchestrator may set one more of its workers working,
/// by starting it or by waking an idle one, given its current `load`.
/// A refusal names the units that hold the slots, so the run can tell
/// which to wait for or hold.
pub fn check_live_workers(policy: &Policy, load: StartLoad) -> Result<(), Refusal> {
    let max = policy.limits.max_live_workers as usize;
    if !load.unit_live && load.live_workers >= max {
        let holders = if load.holders.is_empty() { String::new() } else { format!(": {}", load.holders.join(", ")) };
        return Err(Refusal::new(
            LIVE_WORKERS_RULE,
            format!("Its sessions hold {}/{} slots{}. Idle sessions hold none.", load.live_workers, max, holders),
        ));
    }
    Ok(())
}

/// The rule that keeps orchestrators out of sessions in Allow all.
pub const TARGET_MODE_RULE: &str = "session.permission_mode";

/// A session whose agent acts with no approvals is never acted on: an
/// orchestrator's message or answer would run unchecked there.
fn check_target_mode(target: Target) -> Result<(), Refusal> {
    if target.mode == PermissionMode::AllowAll {
        return Err(Refusal::new(
            TARGET_MODE_RULE,
            "That session runs in Allow all, so an orchestrator may not act on it.",
        ));
    }
    Ok(())
}

/// Whether the orchestrator may answer a question in `target`.
pub fn check_answer(policy: &Policy, target: Target) -> Result<(), Refusal> {
    if !policy.answer_question.allow {
        return Err(Refusal::new("answer_question.allow", "This orchestrator may not answer questions."));
    }
    if !target.started_by_me && !policy.act_on_user_sessions.allow {
        return Err(Refusal::new(
            "act_on_user_sessions.allow",
            "This orchestrator may act only on sessions it started.",
        ));
    }
    check_target_mode(target)
}

/// Who wrote a message to a worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageOrigin {
    /// The orchestrator's run, through `orch_send`, and the continue
    /// prompt after any resume, by `orch_resume` or by the user.
    Run,
    /// The engine, for a step that needs no judgement: a merge conflict
    /// sent back to its author, or a review's requested changes. The
    /// engine writes the fixed text around it, but the message may carry
    /// model or repository text: the reviewer's findings, or the names of
    /// conflicting files. That text is always fenced as data and capped.
    Engine,
}

/// Whether the orchestrator may send a message to `target`: a session it
/// started, or any other with `act_on_user_sessions` on too.
pub fn check_send(policy: &Policy, target: Target) -> Result<(), Refusal> {
    if !policy.send_message.allow {
        return Err(Refusal::new("send_message.allow", "This orchestrator may not send messages."));
    }
    check_send_target(policy, target)
}

/// [`check_send`] for a message from `origin`. A message the engine wrote
/// skips only `send_message.allow`: that rule governs what the run says,
/// and the engine's fixed text is not the run's. Every rule about the
/// target still applies, and a session the sender did not start needs
/// `send_message.allow` whoever wrote the message.
pub fn check_send_from(policy: &Policy, target: Target, origin: MessageOrigin) -> Result<(), Refusal> {
    match origin {
        MessageOrigin::Run => check_send(policy, target),
        MessageOrigin::Engine if target.started_by_me => check_send_target(policy, target),
        MessageOrigin::Engine => check_send(policy, target),
    }
}

/// The send rules about the target: a session the sender did not start
/// needs `act_on_user_sessions`, and one in Allow all never gets messages.
fn check_send_target(policy: &Policy, target: Target) -> Result<(), Refusal> {
    if !target.started_by_me && !policy.act_on_user_sessions.allow {
        return Err(Refusal::new(
            "act_on_user_sessions.allow",
            "This orchestrator may send messages only to sessions it started.",
        ));
    }
    check_target_mode(target)
}

/// The orchestrator a message would go to, as the sender's check sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recipient {
    /// The sender itself.
    Itself,
    /// No orchestrator has that id.
    Missing,
    /// Another orchestrator, paused or not.
    Other { paused: bool },
}

/// Whether the orchestrator may send orchestrator `to` a message, given
/// what `to` is and the messages it sent in the last 60 minutes. A message
/// is data for the recipient and never grants it anything (plan decision
/// D6), so this checks only the sender's own rules and that the recipient
/// can take it.
pub fn check_message(policy: &Policy, to: &str, recipient: Recipient, sent_last_hour: usize) -> Result<(), Refusal> {
    if recipient == Recipient::Itself {
        return Err(Refusal::new("message_orchestrators", "An orchestrator cannot send a message to itself."));
    }
    if !policy.message_orchestrators.iter().any(|id| id == to) {
        return Err(Refusal::new(
            "message_orchestrators",
            "This orchestrator may not send messages to that orchestrator. The user lists the orchestrators it may message.",
        ));
    }
    match recipient {
        Recipient::Missing => {
            return Err(Refusal::new("recipient.exists", "That orchestrator no longer exists."));
        }
        Recipient::Other { paused: true } => {
            return Err(Refusal::new("recipient.paused", "That orchestrator is paused, so it takes no messages."));
        }
        _ => {}
    }
    if sent_last_hour >= policy.limits.max_messages_per_hour as usize {
        return Err(Refusal::new(
            "limits.max_messages_per_hour",
            format!("{} messages were sent to orchestrators in the last hour, the most allowed.", sent_last_hour),
        ));
    }
    Ok(())
}

/// The most messages one session may send one orchestrator in any 60
/// minutes. Each can start a run, which uses the user's plan.
pub const SESSION_MESSAGES_PER_HOUR: usize = 10;
/// The most messages one orchestrator takes from all sessions together in
/// any 60 minutes.
pub const RECEIVED_SESSION_MESSAGES_PER_HOUR: usize = 60;

/// Whether an orchestrator may take one more message from a session, given
/// how many it took in the last 60 minutes: `from_session` from that session
/// and `from_all` from every session. The sender has no policy of its own, so
/// the caps are fixed.
pub fn check_session_message(from_session: usize, from_all: usize) -> Result<(), Refusal> {
    if from_session >= SESSION_MESSAGES_PER_HOUR {
        return Err(Refusal::new(
            "session_messages.per_session",
            format!("This session sent that orchestrator {} messages in the last hour, the most allowed.", from_session),
        ));
    }
    if from_all >= RECEIVED_SESSION_MESSAGES_PER_HOUR {
        return Err(Refusal::new(
            "session_messages.per_orchestrator",
            format!("That orchestrator got {} messages from sessions in the last hour, the most allowed.", from_all),
        ));
    }
    Ok(())
}

/// Whether the orchestrator may change `target`'s state (hold, resume,
/// archive, merge). Only its own workers, never the user's sessions.
pub fn check_control(target: Target) -> Result<(), Refusal> {
    if !target.started_by_me {
        return Err(Refusal::new(
            "act_on_user_sessions",
            "An orchestrator may change only sessions it started.",
        ));
    }
    check_target_mode(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestrators::record::Preset;

    const IDLE: StartLoad = StartLoad { live_workers: 0, unit_live: false, holders: Vec::new() };
    const MINE: Target = Target { started_by_me: true, mode: PermissionMode::Ask };
    const USERS: Target = Target { started_by_me: false, mode: PermissionMode::Ask };

    fn preset(p: Preset) -> Policy {
        Policy::for_preset(p, PermissionMode::Ask)
    }

    #[test]
    fn sessions_it_did_not_start_concern_it_only_with_the_rule() {
        let mut policy = preset(Preset::Custom);
        for owner in [Owner::Me, Owner::HandedOff] {
            assert!(check_concern(&policy, owner).is_ok(), "{:?}", owner);
        }
        for owner in [Owner::Other, Owner::User] {
            assert_eq!(check_concern(&policy, owner).unwrap_err().rule, "act_on_user_sessions.allow", "{:?}", owner);
        }
        policy.act_on_user_sessions.allow = true;
        for owner in [Owner::Me, Owner::HandedOff, Owner::Other, Owner::User] {
            assert!(check_concern(&policy, owner).is_ok(), "{:?}", owner);
        }
    }

    #[test]
    fn triage_may_answer_anywhere_but_not_start_or_send() {
        let policy = preset(Preset::Triage);
        assert!(check_answer(&policy, MINE).is_ok());
        assert!(check_answer(&policy, USERS).is_ok());
        assert_eq!(check_start(&policy, "p", IDLE).unwrap_err().rule, "start_session.allow");
        assert_eq!(check_send(&policy, MINE).unwrap_err().rule, "send_message.allow");
    }

    #[test]
    fn without_user_sessions_only_its_own_workers_are_reached() {
        let policy = preset(Preset::Custom);
        assert!(check_send(&policy, MINE).is_ok());
        assert_eq!(check_answer(&policy, USERS).unwrap_err().rule, "act_on_user_sessions.allow");
        assert!(check_answer(&policy, MINE).is_ok());
    }

    #[test]
    fn user_sessions_get_messages_only_with_both_rules_and_never_state_changes() {
        let mut policy = preset(Preset::Custom);
        let origins = [MessageOrigin::Run, MessageOrigin::Engine];
        for origin in origins {
            assert_eq!(check_send_from(&policy, USERS, origin).unwrap_err().rule, "act_on_user_sessions.allow");
        }
        policy.act_on_user_sessions.allow = true;
        let bypass = Target { mode: PermissionMode::AllowAll, ..USERS };
        for origin in origins {
            assert!(check_send_from(&policy, USERS, origin).is_ok());
            assert_eq!(check_send_from(&policy, bypass, origin).unwrap_err().rule, "session.permission_mode");
        }
        policy.send_message.allow = false;
        for origin in origins {
            assert_eq!(check_send_from(&policy, USERS, origin).unwrap_err().rule, "send_message.allow");
        }
        assert_eq!(check_control(USERS).unwrap_err().rule, "act_on_user_sessions");
        assert!(check_control(MINE).is_ok());
    }

    #[test]
    fn sessions_in_allow_all_are_never_acted_on() {
        let policy = preset(Preset::Custom);
        let bypass = Target { started_by_me: true, mode: PermissionMode::AllowAll };
        for refusal in [check_send(&policy, bypass), check_answer(&policy, bypass), check_control(bypass)] {
            assert_eq!(refusal.unwrap_err().rule, "session.permission_mode");
        }
    }

    #[test]
    fn starts_are_limited_by_project_and_load() {
        let mut policy = preset(Preset::Custom);
        assert!(check_start(&policy, "p", IDLE).is_ok());
        policy.start_session.projects = vec!["q".into()];
        assert_eq!(check_start(&policy, "p", IDLE).unwrap_err().rule, "start_session.projects");
        assert!(check_start(&policy, "q", IDLE).is_ok());

        assert!(check_start(&policy, "q", StartLoad { live_workers: 3, ..IDLE }).is_ok());
        let holders = vec!["fc80a149 [VEL-674] working".to_string(), "1b2c3d4e waiting on a question".to_string()];
        let full = StartLoad { live_workers: 4, unit_live: false, holders };
        let refusal = check_start(&policy, "q", full).unwrap_err();
        assert_eq!(refusal.rule, "limits.max_live_workers");
        assert_eq!(
            refusal.message,
            "Its sessions hold 4/4 slots: fc80a149 [VEL-674] working, 1b2c3d4e waiting on a question. Idle sessions hold none."
        );
        assert!(refusal.waits_for_slot());
        let text = refusal.tool_text();
        assert!(!text.contains("orch_escalate") && text.contains("do not escalate") && text.contains("Try again"), "{}", text);
        let other = check_start(&preset(Preset::Triage), "q", IDLE).unwrap_err();
        assert!(!other.waits_for_slot() && other.tool_text().contains("call orch_escalate"), "other refusals may still ask the user");
        let joins_a_live_unit = StartLoad { live_workers: 4, unit_live: true, ..IDLE };
        assert!(check_start(&policy, "q", joins_a_live_unit).is_ok(), "a review of live work takes no new slot");
    }

    fn clean_facts() -> MergeFacts {
        MergeFacts {
            owner: Owner::Me,
            author_allows_merge: true,
            mode: PermissionMode::Ask,
            target: "main".into(),
            approved: true,
            checks_passed: true,
            conflicts: vec![],
        }
    }

    #[test]
    fn merges_need_every_condition() {
        let policy = preset(Preset::MergeQueue);
        assert!(check_merge(&policy, &clean_facts()).is_ok());
        assert!(check_merge(&policy, &MergeFacts { owner: Owner::HandedOff, ..clean_facts() }).is_ok());
        let cases: [(MergeFacts, &str); 8] = [
            (MergeFacts { owner: Owner::User, ..clean_facts() }, "act_on_user_sessions"),
            (MergeFacts { owner: Owner::Other, ..clean_facts() }, "hand_off_to"),
            (MergeFacts { author_allows_merge: false, ..clean_facts() }, "merge.allow"),
            (MergeFacts { mode: PermissionMode::AllowAll, ..clean_facts() }, "session.permission_mode"),
            (MergeFacts { target: "release".into(), ..clean_facts() }, "merge.targets"),
            (MergeFacts { approved: false, ..clean_facts() }, "merge.when.review"),
            (MergeFacts { checks_passed: false, ..clean_facts() }, "merge.when.checks"),
            (MergeFacts { conflicts: vec!["a.rs".into()], ..clean_facts() }, "merge.when.conflicts"),
        ];
        for (facts, rule) in cases {
            assert_eq!(check_merge(&policy, &facts).unwrap_err().rule, rule);
        }
        assert_eq!(check_merge(&preset(Preset::Dispatcher), &clean_facts()).unwrap_err().rule, "merge.allow");
    }

    #[test]
    fn owners_follow_who_started_the_worker_and_hand_offs() {
        let handed = vec!["b".to_string()];
        assert_eq!(owner("a", Some("a"), &[]), Owner::Me);
        assert_eq!(owner("b", Some("a"), &handed), Owner::HandedOff);
        assert_eq!(owner("c", Some("a"), &handed), Owner::Other);
        assert_eq!(owner("a", None, &handed), Owner::User);
        assert!(check_owner(Owner::Other).is_err() && check_owner(Owner::User).is_err());
    }

    #[test]
    fn main_checkout_workers_and_plan_use_are_limited() {
        let mut policy = preset(Preset::Dispatcher);
        assert_eq!(check_main_checkout(&policy).unwrap_err().rule, "workers_in_main_checkout.allow");
        policy.workers_in_main_checkout.allow = true;
        assert!(check_main_checkout(&policy).is_ok());
        assert!(check_plan_share(&policy, PlanUse::Used(99.0)).is_ok(), "no limit set");
        policy.limits.max_weekly_plan_percent = Some(25);
        assert!(check_plan_share(&policy, PlanUse::Used(10.0)).is_ok());
        assert!(check_plan_share(&policy, PlanUse::Unknown).is_err(), "unknown use blocks a limit below 100%");
        assert!(check_plan_share(&policy, PlanUse::NoWeeklyLimit).is_ok(), "a plan with no weekly limit never blocks");
        policy.limits.max_weekly_plan_percent = Some(100);
        assert!(check_plan_share(&policy, PlanUse::Unknown).is_ok(), "a 100% limit never blocks unknown use");
        policy.limits.max_weekly_plan_percent = Some(25);
        assert_eq!(check_plan_share(&policy, PlanUse::Used(25.0)).unwrap_err().rule, "limits.max_weekly_plan_percent");
    }

    #[test]
    fn messages_go_only_to_listed_running_orchestrators_within_the_hourly_limit() {
        const TO: &str = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";
        let mut policy = preset(Preset::Dispatcher);
        let running = Recipient::Other { paused: false };
        assert!(policy.message_orchestrators.is_empty(), "presets message no one");
        assert_eq!(check_message(&policy, TO, running, 0).unwrap_err().rule, "message_orchestrators");
        policy.message_orchestrators = vec![TO.into()];
        assert!(check_message(&policy, TO, running, 0).is_ok());
        assert_eq!(check_message(&policy, TO, Recipient::Itself, 0).unwrap_err().rule, "message_orchestrators");
        assert_eq!(check_message(&policy, TO, Recipient::Missing, 0).unwrap_err().rule, "recipient.exists");
        assert_eq!(check_message(&policy, TO, Recipient::Other { paused: true }, 0).unwrap_err().rule, "recipient.paused");
        assert_eq!(policy.limits.max_messages_per_hour, 20);
        assert!(check_message(&policy, TO, running, 19).is_ok());
        let refusal = check_message(&policy, TO, running, 20).unwrap_err();
        assert_eq!(refusal.rule, "limits.max_messages_per_hour");
        assert!(refusal.tool_text().contains("orch_escalate"));
    }

    #[test]
    fn session_messages_stop_at_the_cap_per_session_and_per_orchestrator() {
        assert!(check_session_message(0, 0).is_ok());
        assert!(check_session_message(9, 59).is_ok());
        assert_eq!(check_session_message(10, 10).unwrap_err().rule, "session_messages.per_session");
        assert_eq!(check_session_message(0, 60).unwrap_err().rule, "session_messages.per_orchestrator");
    }

    #[test]
    fn engine_messages_skip_only_the_send_rule() {
        let policy = preset(Preset::Triage);
        assert!(!policy.send_message.allow);
        assert_eq!(check_send_from(&policy, MINE, MessageOrigin::Run).unwrap_err().rule, "send_message.allow");
        assert!(check_send_from(&policy, MINE, MessageOrigin::Engine).is_ok());
        let users = check_send_from(&policy, USERS, MessageOrigin::Engine).unwrap_err();
        assert_eq!(users.rule, "send_message.allow", "the engine skips the send rule only for its own workers");
        let bypass = Target { started_by_me: true, mode: PermissionMode::AllowAll };
        assert_eq!(check_send_from(&policy, bypass, MessageOrigin::Engine).unwrap_err().rule, "session.permission_mode");
    }

    #[test]
    fn answers_can_be_turned_off() {
        let mut policy = preset(Preset::Triage);
        policy.answer_question.allow = false;
        assert_eq!(check_answer(&policy, MINE).unwrap_err().rule, "answer_question.allow");
    }
}
