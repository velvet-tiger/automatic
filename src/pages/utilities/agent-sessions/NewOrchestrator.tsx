import { uiText } from "../../../lib/i18n";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { AlertCircle, Workflow } from "lucide-react";
import { FooterSelect } from "../../../components/FooterSelect";
import { agentChoices, enabledAgentFor, knownPlan, modeLabel, providerLabel, PERMISSION_MODES, type AgentId, type ModelChoice, type PermissionMode } from "../../../lib/agentSessions";
import { McpSelector } from "../../../components/McpSelector";
import {
  createOrchestrator,
  listGroupNames,
  scopeProjects,
  type ScopeProject,
  listLibraryMcpServers,
  scopeMcpServers,
  presetDefaults,
  updateOrchestrator,
  ORCHESTRATOR_NAME_MAX,
  STALL_MINUTES_MAX,
  SCHEDULE_MINUTES_FORM_MAX,
  calendarDayOf,
  ordinalDay,
  scheduleDraftFields,
  scheduleFormOf,
  scheduleUnitTakesTime,
  WEEKDAYS,
  type ScheduleForm,
  type ScheduleUnit,
  type Orchestrator,
  type OrchestratorDraft,
  type OrchestratorPolicy,
  type OrchestratorPreset,
} from "../../../lib/orchestrators";
import { useAgentSessions } from "./AgentSessionsProvider";
import ModelPicker, { useAgentModels } from "./ModelPicker";
import MayMessagePicker from "./MayMessagePicker";
import ScopePicker from "./ScopePicker";

/** The modes an orchestrator's sessions may start in. Allow all is never offered. */
// Orchestrator workers run Claude Code, which has no Read only mode.
const WORKER_MODES = PERMISSION_MODES.filter((m) => m !== "allowAll" && m !== "readOnly").map((m) => ({ value: m, label: modeLabel(m) }));

/** The units the schedule picker offers. */
const SCHEDULE_UNITS: { value: ScheduleUnit; label: string }[] = [
  { value: "minutes", label: "minutes" },
  { value: "hour", label: "hour" },
  { value: "day", label: "day" },
  { value: "week", label: "week" },
  { value: "month", label: "month" },
];

/** The weekdays the schedule picker offers, by the backend's number: 0 is Monday. */
const WEEKDAY_OPTIONS = WEEKDAYS.map((name, i) => ({ value: String(i), label: name }));

/** The schedule a user gets on turning one on: every 30 minutes, no time. Its days are today's, for a week or a month. */
function newSchedule(): ScheduleForm {
  return { unit: "minutes", minutes: 30, ...calendarDayOf(new Date()), time: "" };
}

/** What a daily, weekly or monthly schedule does, in words, under the picker. */
function scheduleHint(schedule: ScheduleForm): string {
  const at = schedule.time === "" ? "" : ` at ${schedule.time}`;
  const first = schedule.time === "" ? "" : " It first wakes at that time, not when you save.";
  switch (schedule.unit) {
    case "month":
      return `Wakes on the ${ordinalDay(schedule.monthlyDay)} of each month${at}. A shorter month wakes on its last day.${first}`;
    case "week":
      return `Wakes every ${WEEKDAYS[schedule.weekday]}${at}.${first}`;
    default:
      return at === "" ? "Wakes every 24 hours from its first wake. Set a time to wake at the same time each day." : `Wakes every day${at}.${first}`;
  }
}

const PRESETS: { value: OrchestratorPreset; label: string; blurb: string }[] = [
  { value: "triage", get label() { return uiText("Triage"); }, blurb: "Answers routine questions from sessions and sends the rest to you." },
  {
    value: "dispatcher",
    get label() { return uiText("Dispatcher"); },
    blurb: "Reads ready tasks from your task manager through its MCP servers and starts a session for each.",
  },
  { value: "reviewer", get label() { return uiText("Reviewer"); }, blurb: "Starts a review session for finished work and runs your checks." },
  { value: "mergeQueue", get label() { return uiText("Merge queue"); }, blurb: "Merges approved work with passing checks, in order. Never pushes." },
  { value: "custom", get label() { return uiText("Custom"); }, blurb: "Your own instructions. Every session event wakes it." },
];

/** The projects a form starts with: the saved scope's. A new orchestrator starts with none. */
function startProjects(initial: Orchestrator | null): string[] {
  if (initial === null) return [];
  const { scope } = initial;
  if (scope.kind === "project") return [scope.key];
  if (scope.kind === "many") return scope.projects;
  return [];
}

/**
 * The starting MCP servers after a scope change: the scope's servers the
 * user did not remove, then the servers the user added in this form.
 */
function startingMcpServers(fromScope: string[], added: ReadonlySet<string>, removed: ReadonlySet<string>): string[] {
  const kept = fromScope.filter((server) => !removed.has(server));
  return [...new Set([...kept, ...added])];
}

/** The groups a form starts with: the saved scope's. */
function startGroups(initial: Orchestrator | null): string[] {
  if (initial === null) return [];
  const { scope } = initial;
  if (scope.kind === "group") return [scope.name];
  if (scope.kind === "many") return scope.groups;
  return [];
}

/**
 * The form for a new orchestrator, or for editing one (`initial`). The user
 * names it, picks any mix of projects and groups for it to work in, picks a
 * playbook and can edit its text, picks the agent and model its runs use,
 * and sets what it may do. No ids or paths show.
 *
 * The scope is always saved as a `many` scope: the chosen projects and the
 * chosen groups. Picking a playbook fills in its text and rules. In edit
 * mode the saved text and rules stay until the user picks a playbook.
 */
export default function NewOrchestrator({
  initial = null,
  onSaved,
  onCancel,
}: {
  initial?: Orchestrator | null;
  onSaved: (orchestrator: Orchestrator) => void;
  onCancel?: () => void;
}) {
  const { agents, projects, projectFilter, orchestrators } = useAgentSessions();
  const [name, setName] = useState(initial?.name ?? "");
  const [scopeProjectsChosen, setScopeProjectsChosen] = useState<string[]>(() => startProjects(initial));
  const [scopeGroupsChosen, setScopeGroupsChosen] = useState<string[]>(() => startGroups(initial));
  // The MCP servers the user added or removed here. A scope change re-reads
  // the starting servers, and must keep those choices.
  const addedMcp = useRef<Set<string>>(new Set());
  const removedMcp = useRef<Set<string>>(new Set());
  // A new orchestrator starts in the sidebar's project, once it is seeded.
  const filterSeeded = useRef(initial !== null);
  const [groups, setGroups] = useState<string[]>([]);
  const [preset, setPreset] = useState<OrchestratorPreset>(initial?.preset ?? "triage");
  const [playbook, setPlaybook] = useState(initial?.playbook ?? "");
  const [policy, setPolicy] = useState<OrchestratorPolicy | null>(initial?.policy ?? null);
  /** The agent and plan picked here. Null: the saved ones, or the first agent turned on. */
  const [picked, setPicked] = useState<{ agent: AgentId; plan: string | null } | null>(
    initial ? { agent: initial.agent, plan: initial.plan ?? null } : null,
  );
  const agent: AgentId =
    picked?.agent ?? enabledAgentFor(agents.filter((a) => a.agent !== "cursor"), "claude") ?? "claude";
  const plan = picked?.plan ?? null;
  // A saved plan removed since in Settings > Coding agents. It stays chosen,
  // and is shown as removed, so the form never claims the Default plan
  // while the saved orchestrator still names the removed one.
  const planRemoved = knownPlan(agents, agent, plan) !== plan;
  // Agents turned off in Settings > Coding agents are not offered. An
  // orchestrator that already runs one keeps it listed.
  const agentOptions = [
    // Orchestrators run on Claude Code or Codex only; the backend refuses Cursor.
    ...agentChoices(agents, (a) => a.agent !== "cursor" && (a.enabled || (a.agent === agent && a.plan === plan))),
    ...(planRemoved && plan !== null ? [{ agent, plan, label: uiText("{0} · Removed plan", agents.find((a) => a.agent === agent)?.label ?? providerLabel(agent)) }] : []),
  ];
  const [choice, setChoice] = useState<ModelChoice>({ model: initial?.model ?? null, effort: initial?.effort ?? null });
  const [mcpServers, setMcpServers] = useState<string[]>(initial?.mcpServers ?? []);
  const [schedule, setSchedule] = useState<ScheduleForm | null>(() => (initial ? scheduleFormOf(initial, new Date()) : null));
  const [checkCommands, setCheckCommands] = useState<Record<string, string>>(initial?.checkCommands ?? {});
  const [inScope, setInScope] = useState<ScopeProject[]>([]);
  // Kept as typed, so commas and spaces survive; read into the policy on save.
  const [targetsText, setTargetsText] = useState((initial?.policy.merge.targets ?? ["main"]).join(", "));
  // The scope's default MCP servers and projects load after a scope is
  // picked. Create waits for them, so a fast click cannot drop them.
  const [scopeLoading, setScopeLoading] = useState(0);
  const [libraryServers, setLibraryServers] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const models = useAgentModels(agent, planRemoved ? null : plan);

  useEffect(() => {
    listGroupNames()
      .then(setGroups)
      .catch((e: unknown) => setError(uiText("Could not list the groups: {0}", String(e))));
    listLibraryMcpServers()
      .then(setLibraryServers)
      .catch((e: unknown) => setError(uiText("Could not list the MCP servers: {0}", String(e))));
  }, []);

  // Both lists are in the key, so a change to either one reloads the scope.
  const scopeKey = JSON.stringify([scopeProjectsChosen, scopeGroupsChosen]);
  const scopeEmpty = scopeProjectsChosen.length === 0 && scopeGroupsChosen.length === 0;
  const scopeDraft = { kind: "many" as const, projects: scopeProjectsChosen, groups: scopeGroupsChosen };

  // The projects in scope, for a check command each.
  useEffect(() => {
    if (scopeEmpty) {
      setInScope([]);
      return;
    }
    let current = true;
    setScopeLoading((n) => n + 1);
    scopeProjects(scopeDraft)
      .then((list) => {
        if (current) setInScope(list);
      })
      .catch((e: unknown) => setError(uiText("Could not read the projects in scope: {0}", String(e))))
      .finally(() => setScopeLoading((n) => n - 1));
    return () => {
      current = false;
    };
    // The scope key covers both lists.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeKey]);

  // A new orchestrator starts with its scope's MCP servers: the selected
  // projects' servers, or none for groups alone. Editing keeps the saved list.
  useEffect(() => {
    if (initial !== null || scopeEmpty) return;
    let current = true;
    setScopeLoading((n) => n + 1);
    scopeMcpServers(scopeDraft)
      .then((servers) => {
        if (current) setMcpServers(startingMcpServers(servers, addedMcp.current, removedMcp.current));
      })
      .catch((e: unknown) => setError(uiText("Could not read the project's MCP servers: {0}", String(e))))
      .finally(() => setScopeLoading((n) => n - 1));
    return () => {
      current = false;
    };
    // The scope key covers both lists.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeKey]);

  // A new orchestrator starts from the Triage playbook.
  useEffect(() => {
    if (initial === null) void choosePreset("triage");
    // Runs once, for a new orchestrator only.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Picking Month sets the day to today. The form then shows that day.
  function pickScheduleUnit(unit: ScheduleUnit) {
    setSchedule((s) => (s === null || s.unit === unit ? s : { ...s, unit, ...calendarDayOf(new Date()) }));
  }

  async function choosePreset(next: OrchestratorPreset) {
    setPreset(next);
    // A dispatcher checks the task manager on a schedule.
    if (initial === null) setSchedule(next === "dispatcher" ? newSchedule() : null);
    try {
      const defaults = await presetDefaults(next);
      setPlaybook(defaults.playbook);
      setPolicy(defaults.policy);
    } catch (e: unknown) {
      setError(uiText("Could not load the playbook: {0}", String(e)));
    }
  }

  const projectOptions = projects
    .filter((p) => !p.readOnly && p.archived !== true)
    .map((p) => ({ value: p.key, label: p.name }));

  // The sidebar's project seeds a new orchestrator only once the form knows
  // it is a project the user can pick. Projects load after the first render.
  const filterIsOption = projectFilter !== null && projectOptions.some((o) => o.value === projectFilter);
  useEffect(() => {
    if (filterSeeded.current || projectFilter === null || !filterIsOption) return;
    filterSeeded.current = true;
    setScopeProjectsChosen((chosen) => (chosen.length === 0 ? [projectFilter] : chosen));
  }, [filterIsOption, projectFilter]);
  const ready =
    name.trim() !== "" && !scopeEmpty && playbook.trim() !== "" && policy !== null && !saving && scopeLoading === 0;

  const save = async () => {
    if (!ready || policy === null) return;
    const targets = parseTargets(targetsText);
    const draft: OrchestratorDraft = {
      name: name.trim(),
      scope: scopeDraft,
      playbook,
      preset,
      agent,
      plan,
      model: choice.model,
      effort: choice.effort,
      policy: {
        ...policy,
        merge: { ...policy.merge, targets },
        handOffTo: policy.handOffTo.filter((h) => handOffOptions.some((o) => o.id === h)),
        // A deleted orchestrator drops out of the list.
        messageOrchestrators: policy.messageOrchestrators.filter((m) => messageOptions.some((o) => o.id === m)),
      },
      mcpServers,
      ...scheduleDraftFields(schedule),
      // Only the projects still in scope keep a command.
      checkCommands: Object.fromEntries(inScope.map((p) => [p.key, checkCommands[p.key] ?? ""]).filter(([, c]) => c.trim() !== "")),
    };
    setSaving(true);
    setError(null);
    try {
      const saved = initial ? await updateOrchestrator(initial.id, draft) : await createOrchestrator(draft);
      onSaved(saved);
    } catch (e: unknown) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  };

  // Other orchestrators that share a project with this scope, which this
  // one can hand its work to.
  const scopeKeys = new Set(inScope.map((p) => p.key));
  const handOffOptions = orchestrators.filter((o) => o.id !== initial?.id && o.projects.some((p) => scopeKeys.has(p)));
  // Every other orchestrator, which this one may be allowed to message.
  const messageOptions = orchestrators.filter((o) => o.id !== initial?.id).map((o) => ({ id: o.id, name: o.name }));

  const setLimit = (key: "maxLiveWorkers" | "maxMessagesPerHour" | "stallMinutes", raw: string, max = 99) => {
    const value = Math.max(1, Math.min(max, Number.parseInt(raw, 10) || 1));
    setPolicy((p) => (p ? { ...p, limits: { ...p.limits, [key]: value } } : p));
  };

  return (
    <form
      aria-label={initial ? uiText("Edit orchestrator") : uiText("New orchestrator")}
      className="flex-1 overflow-y-auto custom-scrollbar px-6 py-5"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <div className="max-w-2xl space-y-5">
        <h1 className="flex items-center gap-2 text-[15px] font-semibold text-text-base">
          <Workflow size={16} className="text-brand" aria-hidden="true" />
          {initial ? uiText("Edit {0}", initial.name) : uiText("New orchestrator")}
        </h1>
        <p className="text-[12px] text-text-muted">
          {uiText("An orchestrator is an agent that looks after your other sessions. It works only through Automatic, and only within the rules you set here.")}
        </p>

        <Field label={uiText("Name")}>
          <input
            value={name}
            maxLength={ORCHESTRATOR_NAME_MAX}
            onChange={(e) => setName(e.target.value)}
            placeholder={uiText("Question helper")}
            className="w-full px-3 py-1.5 rounded-md bg-bg-input border border-border-strong/40 text-[13px] text-text-base focus:outline-none focus:border-brand"
          />
        </Field>

        <Field label={uiText("Works in")}>
          <ScopePicker
            projects={projectOptions}
            groups={groups}
            selectedProjects={scopeProjectsChosen}
            selectedGroups={scopeGroupsChosen}
            onChange={(nextProjects, nextGroups) => {
              setScopeProjectsChosen(nextProjects);
              setScopeGroupsChosen(nextGroups);
            }}
          />
        </Field>

        <Field label={uiText("Playbook")}>
          <Segmented
            label={uiText("Playbook")}
            value={preset}
            options={PRESETS.map(({ value, label }) => ({ value, label }))}
            onChange={(next) => void choosePreset(next as OrchestratorPreset)}
          />
          <p className="mt-1.5 text-[12px] text-text-muted">{PRESETS.find((p) => p.value === preset)?.blurb}</p>
          <textarea
            aria-label={uiText("Playbook instructions")}
            value={playbook}
            onChange={(e) => setPlaybook(e.target.value)}
            rows={9}
            className="mt-2 w-full px-3 py-2 rounded-md bg-bg-input border border-border-strong/40 text-[12px] leading-5 text-text-base font-mono focus:outline-none focus:border-brand"
          />
        </Field>

        <Field label={uiText("Agent")}>
          <div className="inline-flex rounded-md border border-border-strong/40 bg-bg-input text-[12px] text-text-muted">
            <ModelPicker
              agents={agentOptions}
              agent={agent}
              plan={plan}
              onAgentChange={(next, nextPlan) => {
                setPicked({ agent: next, plan: nextPlan });
                setChoice({ model: null, effort: null });
              }}
              models={models}
              value={choice}
              onChange={setChoice}
            />
          </div>
          {planRemoved && (
            <p role="alert" className="mt-1.5 text-[12px] text-danger">
              {uiText("The plan this orchestrator runs on was removed in Settings > Coding agents, so its runs cannot start. Pick another plan and save.")}
            </p>
          )}
        </Field>

        {policy && (
          <Field label={uiText("What it may do")}>
            <div className="space-y-2 text-[13px] text-text-base">
              <Toggle
                label={uiText("Answer questions from sessions")}
                checked={policy.answerQuestion.allow}
                onChange={(allow) => setPolicy({ ...policy, answerQuestion: { allow } })}
              />
              <Toggle
                label={uiText("Interact with sessions that the Orchestrator didn't start")}
                checked={policy.actOnUserSessions.allow}
                onChange={(allow) => setPolicy({ ...policy, actOnUserSessions: { allow } })}
              />
              <Toggle
                label={uiText("Start new sessions")}
                checked={policy.startSession.allow}
                onChange={(allow) => setPolicy({ ...policy, startSession: { ...policy.startSession, allow } })}
              />
              <Toggle
                label={uiText("Send messages to the sessions it started")}
                checked={policy.sendMessage.allow}
                onChange={(allow) => setPolicy({ ...policy, sendMessage: { allow } })}
              />
              <Toggle
                label={uiText("Merge approved work with passing checks, without asking")}
                checked={policy.merge.allow}
                onChange={(allow) => setPolicy({ ...policy, merge: { ...policy.merge, allow } })}
              />
              {policy.merge.allow && (
                <label className="flex items-center gap-2 pl-6 text-[12px] text-text-muted">
                  <span>{uiText("Into branches")}</span>
                  <input
                    aria-label={uiText("Branches it may merge into")}
                    value={targetsText}
                    onChange={(e) => setTargetsText(e.target.value)}
                    onBlur={() => setTargetsText(parseTargets(targetsText).join(", "))}
                    placeholder="main"
                    className="w-48 px-2 py-1 rounded-md bg-bg-input border border-border-strong/40 text-text-base"
                  />
                </label>
              )}
              <Toggle
                label={uiText("Let sessions it starts work in the project's main checkout")}
                checked={policy.workersInMainCheckout.allow}
                onChange={(allow) => setPolicy({ ...policy, workersInMainCheckout: { allow } })}
              />
              <p className="pl-6 text-[12px] text-text-muted">
                {uiText("Off: each session gets a worktree of its own, and its work reaches the main checkout only through review and merge.")}
              </p>
              <Toggle
                label={uiText("Run checks without asking me first")}
                checked={policy.runChecksWithoutApproval.allow}
                onChange={(allow) => setPolicy({ ...policy, runChecksWithoutApproval: { allow } })}
              />
              <p className="pl-6 text-[12px] text-warning">
                {uiText("Checks run commands from files the sessions wrote. A session that can edit files without asking could make a check run anything on this computer.")}
              </p>
              <div className="flex items-center gap-2 text-[12px] text-text-muted">
                <Toggle
                  label={uiText("Stop starting sessions when the plan's weekly limit is")}
                  checked={policy.limits.maxWeeklyPlanPercent != null}
                  onChange={(on) => setPolicy({ ...policy, limits: { ...policy.limits, maxWeeklyPlanPercent: on ? 50 : null } })}
                />
                <input
                  type="number"
                  aria-label={uiText("Weekly plan limit percent")}
                  min={1}
                  max={100}
                  value={policy.limits.maxWeeklyPlanPercent ?? 50}
                  disabled={policy.limits.maxWeeklyPlanPercent == null}
                  onChange={(e) => {
                    const value = Math.max(1, Math.min(100, Number.parseInt(e.target.value, 10) || 1));
                    setPolicy({ ...policy, limits: { ...policy.limits, maxWeeklyPlanPercent: value } });
                  }}
                  className="w-14 px-2 py-1 rounded-md bg-bg-input border border-border-strong/40 text-text-base disabled:opacity-50"
                />
                <span>{uiText("% used")}</span>
              </div>
              {handOffOptions.length > 0 && (
                <div className="space-y-1 pt-1">
                  <p className="text-[12px] text-text-muted">{uiText("Let these orchestrators review, check and merge its work:")}</p>
                  {handOffOptions.map((o) => (
                    <Toggle
                      key={o.id}
                      label={o.name}
                      checked={policy.handOffTo.includes(o.id)}
                      onChange={(on) =>
                        setPolicy({
                          ...policy,
                          handOffTo: on ? [...policy.handOffTo, o.id] : policy.handOffTo.filter((h) => h !== o.id),
                        })
                      }
                    />
                  ))}
                </div>
              )}
              {messageOptions.length > 0 && (
                <div className="space-y-1.5 pt-1">
                  <p className="text-[12px] text-text-muted">
                    {uiText("May message these orchestrators. A message is information for them. They still act only within their own rules.")}
                  </p>
                  <MayMessagePicker
                    options={messageOptions}
                    selected={policy.messageOrchestrators}
                    onChange={(ids) => setPolicy({ ...policy, messageOrchestrators: ids })}
                  />
                  {policy.messageOrchestrators.length > 0 && (
                    <div className="text-[12px] text-text-muted">
                      <NumberField
                        label={uiText("Messages to orchestrators per hour, at most")}
                        value={policy.limits.maxMessagesPerHour}
                        onChange={(v) => setLimit("maxMessagesPerHour", v)}
                      />
                    </div>
                  )}
                </div>
              )}
              <div className="flex items-center gap-2 text-[12px] text-text-muted">
                <span>{uiText("It and the sessions it starts use")}</span>
                <div className="rounded-md border border-border-strong/40 bg-bg-input text-text-base">
                  <FooterSelect
                    label={uiText("Permission mode for it and its sessions")}
                    value={policy.workerPermissionMode}
                    options={WORKER_MODES}
                    onChange={(mode: PermissionMode) => setPolicy({ ...policy, workerPermissionMode: mode })}
                  />
                </div>
              </div>
              <div className="flex flex-wrap gap-4 pt-1 text-[12px] text-text-muted">
                <NumberField
                  label={uiText("Sessions working at once, at most")}
                  value={policy.limits.maxLiveWorkers}
                  onChange={(v) => setLimit("maxLiveWorkers", v)}
                />
                <NumberField
                  label={uiText("Minutes idle before a session counts as stalled")}
                  value={policy.limits.stallMinutes}
                  max={STALL_MINUTES_MAX}
                  onChange={(v) => setLimit("stallMinutes", v, STALL_MINUTES_MAX)}
                />
              </div>
            </div>
          </Field>
        )}

        <Field label={uiText("Schedule")}>
          <div className="flex flex-wrap items-center gap-2 text-[13px] text-text-base">
            <Toggle label={uiText("Wake on a schedule, every")} checked={schedule !== null} onChange={(on) => setSchedule(on ? newSchedule() : null)} />
            {(schedule === null || schedule.unit === "minutes") && (
              <input
                type="number"
                aria-label={uiText("Minutes between wakes")}
                min={1}
                max={SCHEDULE_MINUTES_FORM_MAX}
                value={schedule?.minutes ?? 30}
                disabled={schedule === null}
                onChange={(e) =>
                  setSchedule((s) => s && { ...s, minutes: Math.max(1, Math.min(SCHEDULE_MINUTES_FORM_MAX, Number.parseInt(e.target.value, 10) || 1)) })
                }
                className="w-16 px-2 py-1 rounded-md bg-bg-input border border-border-strong/40 text-text-base disabled:opacity-50"
              />
            )}
            <FooterSelect
              label={uiText("Schedule unit")}
              value={schedule?.unit ?? "minutes"}
              options={SCHEDULE_UNITS}
              disabled={schedule === null}
              onChange={pickScheduleUnit}
            />
            {schedule?.unit === "week" && (
              <>
                <span>{uiText("on")}</span>
                <FooterSelect
                  label={uiText("Weekday")}
                  value={String(schedule.weekday)}
                  options={WEEKDAY_OPTIONS}
                  onChange={(day: string) => setSchedule((s) => s && { ...s, weekday: Number(day) })}
                />
              </>
            )}
            {schedule !== null && scheduleUnitTakesTime(schedule.unit) && (
              <>
                <span>{uiText("at")}</span>
                <input
                  type="time"
                  aria-label={uiText("Time to wake")}
                  value={schedule.time}
                  onChange={(e) => setSchedule((s) => s && { ...s, time: e.target.value })}
                  className="px-2 py-1 rounded-md bg-bg-input border border-border-strong/40 text-text-base"
                />
                {schedule.time !== "" && (
                  <button
                    type="button"
                    onClick={() => setSchedule((s) => s && { ...s, time: "" })}
                    className="text-[12px] text-text-muted hover:text-text-base"
                  >
                    {uiText("Clear time")}
                  </button>
                )}
              </>
            )}
          </div>
          {schedule !== null && scheduleUnitTakesTime(schedule.unit) && (
            <p className="mt-1 text-[12px] text-text-muted">{scheduleHint(schedule)}</p>
          )}
          <p className="mt-1 text-[12px] text-text-muted">{uiText("If the computer sleeps through a wake, Automatic runs one wake after it wakes up. It does not catch up on each missed wake.")}</p>
        </Field>

        {inScope.length > 0 && (
          <Field label={uiText("Checks")}>
            <p className="mb-2 text-[12px] text-text-muted">
              {uiText("The command that checks a project's work, such as")} <code>make check</code>{uiText(". It runs in the session's worktree when the orchestrator asks. Leave it empty to skip checks.")}
            </p>
            <div className="space-y-1.5">
              {inScope.map((p) => (
                <label key={p.key} className="flex items-center gap-2 text-[12px] text-text-muted">
                  <span className="w-32 truncate text-text-base">{p.name}</span>
                  <input
                    aria-label={uiText("Check command for {0}", p.name)}
                    value={checkCommands[p.key] ?? ""}
                    onChange={(e) => setCheckCommands((all) => ({ ...all, [p.key]: e.target.value }))}
                    placeholder="make check"
                    className="flex-1 px-2 py-1 rounded-md bg-bg-input border border-border-strong/40 text-text-base font-mono"
                  />
                </label>
              ))}
            </div>
          </Field>
        )}

        <McpSelector
          label={uiText("MCP servers for its runs")}
          emptyMessage={uiText("No MCP servers. Add one, such as your task manager, for the orchestrator to use.")}
          servers={mcpServers}
          availableServers={libraryServers}
          onAdd={(server) => {
            addedMcp.current.add(server);
            removedMcp.current.delete(server);
            setMcpServers((list) => (list.includes(server) ? list : [...list, server]));
          }}
          onRemove={(index) => {
            const server = mcpServers[index];
            if (server !== undefined) {
              addedMcp.current.delete(server);
              removedMcp.current.add(server);
            }
            setMcpServers((list) => list.filter((_, i) => i !== index));
          }}
          showRemoveButtonAlways
        />

        {error && (
          <div role="alert" className="flex items-start gap-2 text-[12px] text-danger">
            <AlertCircle size={14} className="mt-0.5 shrink-0" />
            <span className="break-words">{error}</span>
          </div>
        )}

        <div className="flex items-center gap-2">
          <button
            type="submit"
            disabled={!ready}
            className="px-3 py-1.5 rounded-md bg-brand text-white text-[13px] font-medium hover:bg-brand-hover disabled:opacity-50 disabled:cursor-not-allowed"
          >
            {initial ? uiText("Save") : uiText("Create orchestrator")}
          </button>
          {onCancel && (
            <button
              type="button"
              onClick={onCancel}
              className="px-3 py-1.5 rounded-md text-[13px] text-text-muted hover:text-text-base hover:bg-bg-sidebar"
            >
              {uiText("Cancel")}
            </button>
          )}
        </div>
      </div>
    </form>
  );
}

/** Branch names from the typed text: split on commas and spaces, without blanks or repeats. */
export function parseTargets(text: string): string[] {
  const names = text.split(/[\s,]+/).map((t) => t.trim()).filter((t) => t !== "");
  return names.filter((name, i) => names.indexOf(name) === i);
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div>
      <p className="mb-1.5 text-[10px] font-semibold uppercase tracking-wider text-text-muted">{label}</p>
      {children}
    </div>
  );
}

/** A row of buttons where one is chosen. */
function Segmented({ label, value, options, onChange }: {
  label: string;
  value: string;
  options: { value: string; label: string }[];
  onChange: (value: string) => void;
}) {
  return (
    <div role="radiogroup" aria-label={label} className="inline-flex shrink-0 rounded-md border border-border-strong/40 bg-bg-input p-0.5">
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          aria-checked={o.value === value}
          onClick={() => onChange(o.value)}
          className={`px-2.5 py-1 rounded text-[12px] transition-colors ${
            o.value === value ? "bg-bg-sidebar text-text-base font-medium" : "text-text-muted hover:text-text-base"
          }`}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

function Toggle({ label, checked, onChange }: { label: string; checked: boolean; onChange: (checked: boolean) => void }) {
  return (
    <label className="flex items-center gap-2 cursor-pointer">
      <input type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} className="accent-brand" />
      {label}
    </label>
  );
}

function NumberField({
  label,
  value,
  onChange,
  max = 99,
}: {
  label: string;
  value: number;
  onChange: (raw: string) => void;
  max?: number;
}) {
  return (
    <label className="flex items-center gap-2">
      <span>{label}</span>
      <input
        type="number"
        min={1}
        max={max}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        className="w-14 px-2 py-1 rounded-md bg-bg-input border border-border-strong/40 text-text-base"
      />
    </label>
  );
}
