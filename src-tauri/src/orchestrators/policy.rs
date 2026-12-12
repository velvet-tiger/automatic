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

impl Refusal {
    fn new(rule: &'static str, message: impl Into<String>) -> Self {
        Self { rule, message: message.into() }
    }

    /// The text a tool returns: the rule, the reason and what to do instead.
    pub fn tool_text(&self) -> String {
        format!(
            "Refused by policy rule `{}`: {} If the user should decide, call orch_escalate.",
            self.rule, self.message
        )
    }
}

/// What a start would add to, counted by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartLoad {
    /// Workers this orchestrator started that are running now.
    pub live_workers: usize,
    /// Workers this orchestrator started in the last 60 minutes.
    pub starts_last_hour: usize,
}

/// The session an acting tool would act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    /// This orchestrator started the session.
    pub started_by_me: bool,
    /// The session's permission mode now.
    pub mode: PermissionMode,
}

/// What the engine knows when an orchestrator asks to merge a worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeFacts {
    /// Some orchestrator started the worker. The user's own sessions are
    /// never merged by an orchestrator.
    pub started_by_an_orchestrator: bool,
    pub mode: PermissionMode,
    pub target: String,
    /// The review approved the branch's current head.
    pub approved: bool,
    /// Checks passed on the branch's current head.
    pub checks_passed: bool,
    /// Files that would conflict. Empty for a clean merge.
    pub conflicts: Vec<String>,
}

/// Whether the orchestrator may merge, given `facts` the engine read.
pub fn check_merge(policy: &Policy, facts: &MergeFacts) -> Result<(), Refusal> {
    if !policy.merge.allow {
        return Err(Refusal::new("merge.allow", "This orchestrator may not merge."));
    }
    if !facts.started_by_an_orchestrator {
        return Err(Refusal::new("act_on_user_sessions", "An orchestrator never merges a session the user started."));
    }
    check_target_mode(Target { started_by_me: true, mode: facts.mode })?;
    if !policy.merge.targets.iter().any(|t| t == &facts.target) {
        return Err(Refusal::new("merge.targets", format!("This orchestrator may not merge into {}.", facts.target)));
    }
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
    if load.live_workers >= policy.limits.max_live_workers as usize {
        return Err(Refusal::new(
            "limits.max_live_workers",
            format!("{} workers are already running, the most allowed.", load.live_workers),
        ));
    }
    if load.starts_last_hour >= policy.limits.max_starts_per_hour as usize {
        return Err(Refusal::new(
            "limits.max_starts_per_hour",
            format!("{} workers were started in the last hour, the most allowed.", load.starts_last_hour),
        ));
    }
    Ok(())
}

/// A session whose agent acts with no approvals is never acted on: an
/// orchestrator's message or answer would run unchecked there.
fn check_target_mode(target: Target) -> Result<(), Refusal> {
    if target.mode == PermissionMode::AllowAll {
        return Err(Refusal::new(
            "session.permission_mode",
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

/// Whether the orchestrator may send a message to `target`. Messages go
/// only to sessions it started, whatever `act_on_user_sessions` says.
pub fn check_send(policy: &Policy, target: Target) -> Result<(), Refusal> {
    if !policy.send_message.allow {
        return Err(Refusal::new("send_message.allow", "This orchestrator may not send messages."));
    }
    if !target.started_by_me {
        return Err(Refusal::new(
            "act_on_user_sessions",
            "An orchestrator may send messages only to sessions it started.",
        ));
    }
    check_target_mode(target)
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

    const IDLE: StartLoad = StartLoad { live_workers: 0, starts_last_hour: 0 };
    const MINE: Target = Target { started_by_me: true, mode: PermissionMode::Ask };
    const USERS: Target = Target { started_by_me: false, mode: PermissionMode::Ask };

    fn preset(p: Preset) -> Policy {
        Policy::for_preset(p, PermissionMode::Ask)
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
    fn user_sessions_never_get_messages_or_state_changes() {
        let mut policy = preset(Preset::Custom);
        policy.act_on_user_sessions.allow = true;
        assert_eq!(check_send(&policy, USERS).unwrap_err().rule, "act_on_user_sessions");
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

        let full = StartLoad { live_workers: 4, starts_last_hour: 0 };
        assert_eq!(check_start(&policy, "q", full).unwrap_err().rule, "limits.max_live_workers");
        let busy = StartLoad { live_workers: 0, starts_last_hour: 6 };
        let refusal = check_start(&policy, "q", busy).unwrap_err();
        assert_eq!(refusal.rule, "limits.max_starts_per_hour");
        assert!(refusal.tool_text().contains("orch_escalate"));
    }

    fn clean_facts() -> MergeFacts {
        MergeFacts {
            started_by_an_orchestrator: true,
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
        let cases: [(MergeFacts, &str); 6] = [
            (MergeFacts { started_by_an_orchestrator: false, ..clean_facts() }, "act_on_user_sessions"),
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
    fn answers_can_be_turned_off() {
        let mut policy = preset(Preset::Triage);
        policy.answer_question.allow = false;
        assert_eq!(check_answer(&policy, MINE).unwrap_err().rule, "answer_question.allow");
    }
}
