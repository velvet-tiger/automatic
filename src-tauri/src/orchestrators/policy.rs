//! Policy checks. The engine runs them inside the tools, so the model never
//! decides what it is allowed to do. Each check is pure and returns the rule
//! that refused, so the tool can say which rule it was and log it.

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

/// Whether the orchestrator may answer worker questions.
pub fn check_answer(policy: &Policy) -> Result<(), Refusal> {
    if !policy.answer_question.allow {
        return Err(Refusal::new("answer_question.allow", "This orchestrator may not answer questions."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestrators::record::Preset;

    const IDLE: StartLoad = StartLoad { live_workers: 0, starts_last_hour: 0 };

    #[test]
    fn triage_may_answer_but_not_start() {
        let policy = Policy::for_preset(Preset::Triage);
        assert!(check_answer(&policy).is_ok());
        assert_eq!(check_start(&policy, "p", IDLE).unwrap_err().rule, "start_session.allow");
    }

    #[test]
    fn starts_are_limited_by_project_and_load() {
        let mut policy = Policy::for_preset(Preset::Custom);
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

    #[test]
    fn answers_can_be_turned_off() {
        let mut policy = Policy::for_preset(Preset::Triage);
        policy.answer_question.allow = false;
        assert_eq!(check_answer(&policy).unwrap_err().rule, "answer_question.allow");
    }
}
