/**
 * The form for a new orchestrator: a name, the projects and groups it works
 * in, a playbook that starts from a preset and stays editable, the agent,
 * and the rules.
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import { act, render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { openModelPicker } from "../../../test/footerPickers";
import { mockInvoke, resetInvokeMock, invokeMock, type InvokeArgs } from "../../../test/tauriMock";
import { AgentSessionsProvider } from "./AgentSessionsProvider";
import NewOrchestrator, { parseTargets } from "./NewOrchestrator";
import type { AgentSetup } from "../../../lib/agentSessions";
import { ordinalDay, type OrchestratorPreset } from "../../../lib/orchestrators";
import { loadAgentSessionsEnabled, resetAgentSessionsEnabledForTests } from "../../../lib/agentSessionsSetting";
import { loadOrchestratorsEnabled, resetOrchestratorsEnabledForTests } from "../../../lib/orchestratorsSetting";
import { agentSetup } from "../../../test/agentSetup";

const ready: AgentSetup = agentSetup();

const policy = (custom: boolean) => ({
  limits: { maxLiveWorkers: 4, maxMessagesPerHour: 20, stallMinutes: 30 },
  startSession: { allow: custom, projects: [] },
  answerQuestion: { allow: true },
  sendMessage: { allow: custom },
  actOnUserSessions: { allow: !custom },
  workerPermissionMode: "acceptEdits",
  merge: { allow: false, targets: ["main"] },
  handOffTo: [] as string[],
  messageOrchestrators: [] as string[],
  runChecksWithoutApproval: { allow: false },
  workersInMainCheckout: { allow: false },
});

/** Whether the scope the form sent includes the App project. */
function scopeHoldsApp(args: InvokeArgs): boolean {
  const scope = args?.scope as { kind: string; projects: string[] };
  return scope.kind === "many" && scope.projects.includes("key-app");
}

/**
 * Open the scope picker's list. The button stays off until the projects and
 * groups have loaded, so it waits for that rather than racing the loads.
 */
async function openScopePicker() {
  const button = screen.getByRole("button", { name: "Add a project or group" });
  await waitFor(() => expect(button).toBeEnabled());
  fireEvent.click(button);
}

/** Add a project to the scope, from the picker's list. */
async function addProject(name: string) {
  await openScopePicker();
  fireEvent.click(await screen.findByRole("option", { name }));
}

function renderForm(extra: Record<string, unknown> = {}, sidebarProject: string | null = null) {
  const onSaved = vi.fn();
  mockInvoke({
    agent_session_list_agents: [ready],
    agent_session_models: [],
    get_project_summaries: [{ name: "App", local_key: "key-app", directory: "/work/app" }],
    list_groups: ["Team"],
    list_mcp_server_configs: ["linear", "github"],
    orchestrator_scope_projects: (args: InvokeArgs) => (scopeHoldsApp(args) ? [{ key: "key-app", name: "App" }] : []),
    orchestrator_scope_mcp_servers: (args: InvokeArgs) => (scopeHoldsApp(args) ? ["github"] : []),
    orchestrator_preset: (args: InvokeArgs) =>
      (args?.preset as OrchestratorPreset) === "triage"
        ? { playbook: "You are a triage orchestrator.", policy: policy(false) }
        : { playbook: "Describe what this orchestrator is for.", policy: policy(true) },
    orchestrator_create: (args: InvokeArgs) => ({ ...(args?.draft as object), id: "orch-1", paused: false, createdAt: "t" }),
    ...extra,
  });
  render(
    <AgentSessionsProvider active project={sidebarProject}>
      <NewOrchestrator onSaved={onSaved} />
    </AgentSessionsProvider>,
  );
  return onSaved;
}

/** An orchestrator as the list command returns it. */
function summary(id: string, name: string, messageOrchestrators: string[] = []) {
  return {
    id,
    name,
    scope: { kind: "project" as const, key: "key-app" },
    playbook: "Review.",
    preset: "reviewer" as const,
    agent: "claude" as const,
    model: null,
    effort: null,
    policy: { ...policy(true), messageOrchestrators },
    paused: false,
    createdAt: "t",
    projects: ["key-app"],
    scopeName: "App",
    workers: { working: 0, waiting: 0, question: 0, held: 0 },
    needsYou: 0,
    approvals: [],
    mcpServers: [],
    scheduleMinutes: null,
    checkCommands: {},
    run: null,
  };
}

/** Press Create once the form has loaded what the scope needs. */
async function clickCreate() {
  const create = screen.getByRole("button", { name: "Create orchestrator" }) as HTMLButtonElement;
  await waitFor(() => expect(create.disabled).toBe(false));
  fireEvent.click(create);
}

function draftSent(): Record<string, unknown> {
  const call = invokeMock.mock.calls.find(([cmd]) => cmd === "orchestrator_create");
  return (call?.[1] as { draft: Record<string, unknown> }).draft;
}

describe("NewOrchestrator", () => {
  beforeEach(async () => {
    resetInvokeMock();
    // Agents and orchestrators are both on, so the provider lists the other
    // orchestrators this one may hand off to or message.
    mockInvoke({ read_settings: { agent_sessions_enabled: true, orchestrators_enabled: true } });
    resetAgentSessionsEnabledForTests();
    resetOrchestratorsEnabledForTests();
    await act(async () => {
      await Promise.all([loadAgentSessionsEnabled(), loadOrchestratorsEnabled()]);
    });
  });

  it("starts from the Triage playbook and creates an orchestrator for a project", async () => {
    const onSaved = renderForm();
    const playbook = await screen.findByLabelText("Playbook instructions");
    await waitFor(() => expect((playbook as HTMLTextAreaElement).value).toBe("You are a triage orchestrator."));
    const create = screen.getByRole("button", { name: "Create orchestrator" });
    expect((create as HTMLButtonElement).disabled).toBe(true);

    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "  Helper " } });
    await addProject("App");
    fireEvent.change(playbook, { target: { value: "Answer only database questions." } });
    await waitFor(() => expect((create as HTMLButtonElement).disabled).toBe(false));
    fireEvent.click(create);

    await waitFor(() => expect(onSaved).toHaveBeenCalled());
    expect(draftSent()).toMatchObject({
      name: "Helper",
      scope: { kind: "many", projects: ["key-app"], groups: [] },
      preset: "triage",
      playbook: "Answer only database questions.",
      agent: "claude",
      policy: policy(false),
      // The project's own MCP servers are the default.
      mcpServers: ["github"],
    });
  });

  it("leaves a turned-off agent out, and defaults to the first one that is on", async () => {
    const onSaved = renderForm({
      agent_session_list_agents: [agentSetup({ enabled: false }), agentSetup({ agent: "codex", label: "Codex" })],
    });
    await screen.findByLabelText("Playbook instructions");
    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Helper" } });
    await addProject("App");
    await openModelPicker();
    const panel = screen.getByRole("dialog", { name: "Model and effort" });
    await waitFor(() => expect(within(panel).queryByRole("button", { name: "Claude Code" })).toBeNull());
    await clickCreate();
    await waitFor(() => expect(onSaved).toHaveBeenCalled());
    expect(draftSent().agent).toBe("codex");
  });

  it("offers every worker mode but Allow all, and sends the rules the user set", async () => {
    renderForm();
    await screen.findByLabelText("Playbook instructions");
    await waitFor(() => expect((screen.getByLabelText("Interact with sessions that the Orchestrator didn't start") as HTMLInputElement).checked).toBe(true));
    expect((screen.getByLabelText("Send messages to the sessions it started") as HTMLInputElement).checked).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Permission mode for it and its sessions" }));
    const modes = (await screen.findAllByRole("option")).map((o) => o.textContent);
    expect(modes).not.toContain("Allow all");
    expect(modes).toContain("Plan");
    fireEvent.click(screen.getByRole("option", { name: "Plan" }));
    fireEvent.click(screen.getByLabelText("Send messages to the sessions it started"));
    fireEvent.click(screen.getByLabelText("Interact with sessions that the Orchestrator didn't start"));

    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Helper" } });
    await addProject("App");
    await clickCreate();
    await waitFor(() => expect(draftSent()).toBeTruthy());
    expect(draftSent()).toMatchObject({
      policy: { sendMessage: { allow: true }, actOnUserSessions: { allow: false }, workerPermissionMode: "plan" },
    });
  });

  it("starts a Dispatcher on a 30 minute schedule the user can change", async () => {
    renderForm();
    await screen.findByLabelText("Playbook instructions");
    expect((screen.getByLabelText("Wake on a schedule, every") as HTMLInputElement).checked).toBe(false);
    fireEvent.click(screen.getByRole("radio", { name: "Dispatcher" }));
    await waitFor(() => expect((screen.getByLabelText("Minutes between wakes") as HTMLInputElement).value).toBe("30"));
    fireEvent.change(screen.getByLabelText("Minutes between wakes"), { target: { value: "15" } });
    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Dispatcher" } });
    await addProject("App");
    await clickCreate();
    await waitFor(() => expect(draftSent()).toBeTruthy());
    expect(draftSent()).toMatchObject({ preset: "dispatcher", scheduleMinutes: 15 });
  });

  it("saves an hourly schedule when the unit is set to hour", async () => {
    renderForm();
    await screen.findByLabelText("Playbook instructions");
    fireEvent.click(screen.getByLabelText("Wake on a schedule, every"));
    fireEvent.click(screen.getByRole("button", { name: "Schedule unit" }));
    fireEvent.click(screen.getByRole("option", { name: "hour" }));
    expect(screen.queryByLabelText("Minutes between wakes")).toBeNull();
    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Hourly" } });
    await addProject("App");
    await clickCreate();
    await waitFor(() => expect(draftSent()).toBeTruthy());
    expect(draftSent()).toMatchObject({ scheduleMinutes: 60, scheduleMonthlyDay: null });
  });

  it("saves a monthly schedule on the day it is set", async () => {
    renderForm();
    await screen.findByLabelText("Playbook instructions");
    fireEvent.click(screen.getByLabelText("Wake on a schedule, every"));
    fireEvent.click(screen.getByRole("button", { name: "Schedule unit" }));
    fireEvent.click(screen.getByRole("option", { name: "month" }));
    const day = new Date().getDate();
    expect(screen.getByText(`Wakes on the ${ordinalDay(day)} of each month. A shorter month wakes on its last day.`)).toBeInTheDocument();
    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Monthly" } });
    await addProject("App");
    await clickCreate();
    await waitFor(() => expect(draftSent()).toBeTruthy());
    expect(draftSent()).toMatchObject({ scheduleMinutes: null, scheduleMonthlyDay: day });
  });

  it("saves a daily schedule at a time, and every 24 hours without one", async () => {
    renderForm();
    await screen.findByLabelText("Playbook instructions");
    fireEvent.click(screen.getByLabelText("Wake on a schedule, every"));
    fireEvent.click(screen.getByRole("button", { name: "Schedule unit" }));
    fireEvent.click(screen.getByRole("option", { name: "day" }));
    expect(screen.getByText("Wakes every 24 hours from its first wake. Set a time to wake at the same time each day.")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Time to wake"), { target: { value: "09:30" } });
    expect(screen.getByText("Wakes every day at 09:30. It first wakes at that time, not when you save.")).toBeInTheDocument();
    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Daily" } });
    await addProject("App");
    await clickCreate();
    await waitFor(() => expect(draftSent()).toBeTruthy());
    expect(draftSent()).toMatchObject({ scheduleMinutes: null, scheduleTime: 570, scheduleWeekday: null, scheduleMonthlyDay: null });
  });

  it("saves a weekly schedule on the chosen weekday, and drops a cleared time", async () => {
    renderForm();
    await screen.findByLabelText("Playbook instructions");
    fireEvent.click(screen.getByLabelText("Wake on a schedule, every"));
    fireEvent.click(screen.getByRole("button", { name: "Schedule unit" }));
    fireEvent.click(screen.getByRole("option", { name: "week" }));
    fireEvent.click(screen.getByRole("button", { name: "Weekday" }));
    fireEvent.click(screen.getByRole("option", { name: "Friday" }));
    fireEvent.change(screen.getByLabelText("Time to wake"), { target: { value: "17:00" } });
    fireEvent.click(screen.getByRole("button", { name: "Clear time" }));
    expect(screen.getByText("Wakes every Friday.")).toBeInTheDocument();
    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Weekly" } });
    await addProject("App");
    await clickCreate();
    await waitFor(() => expect(draftSent()).toBeTruthy());
    expect(draftSent()).toMatchObject({ scheduleMinutes: null, scheduleWeekday: 4, scheduleTime: null });
  });

  it("sets a check command per project and merge rules for a merge queue", async () => {
    renderForm();
    await screen.findByLabelText("Playbook instructions");
    fireEvent.click(screen.getByRole("radio", { name: "Merge queue" }));
    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Queue" } });
    await addProject("App");
    fireEvent.change(await screen.findByLabelText("Check command for App"), { target: { value: "make check" } });
    fireEvent.click(screen.getByLabelText("Merge approved work with passing checks, without asking"));
    fireEvent.change(screen.getByLabelText("Branches it may merge into"), { target: { value: "main, release" } });
    await clickCreate();
    await waitFor(() => expect(draftSent()).toBeTruthy());
    expect(draftSent()).toMatchObject({
      preset: "mergeQueue",
      checkCommands: { "key-app": "make check" },
      policy: { merge: { allow: true, targets: ["main", "release"] } },
    });
  });

  it("keeps the typed branch list as typed and reads it on save", async () => {
    renderForm();
    await screen.findByLabelText("Playbook instructions");
    fireEvent.click(screen.getByRole("radio", { name: "Merge queue" }));
    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Queue" } });
    await addProject("App");
    fireEvent.click(screen.getByLabelText("Merge approved work with passing checks, without asking"));
    const targets = screen.getByLabelText("Branches it may merge into") as HTMLInputElement;
    fireEvent.change(targets, { target: { value: "main, " } });
    // A trailing comma survives typing.
    expect(targets.value).toBe("main, ");
    fireEvent.change(targets, { target: { value: "main, release main" } });
    fireEvent.click(screen.getByLabelText("Run checks without asking me first"));
    fireEvent.click(screen.getByLabelText("Let sessions it starts work in the project's main checkout"));
    fireEvent.click(screen.getByLabelText("Stop starting sessions when the plan's weekly limit is"));
    await clickCreate();
    await waitFor(() => expect(draftSent()).toBeTruthy());
    expect(draftSent()).toMatchObject({
      policy: {
        merge: { targets: ["main", "release"] },
        runChecksWithoutApproval: { allow: true },
        workersInMainCheckout: { allow: true },
        limits: { maxWeeklyPlanPercent: 50 },
      },
    });
  });

  it("reads branch names split by commas or spaces, once each", () => {
    expect(parseTargets(" main,release  main ,, ")).toEqual(["main", "release"]);
    expect(parseTargets("")).toEqual([]);
  });

  it("loads the Custom playbook and its rules, and works in a group", async () => {
    renderForm();
    await screen.findByLabelText("Playbook instructions");
    fireEvent.click(screen.getByRole("radio", { name: "Custom" }));
    await waitFor(() =>
      expect((screen.getByLabelText("Playbook instructions") as HTMLTextAreaElement).value).toBe(
        "Describe what this orchestrator is for.",
      ),
    );
    expect((screen.getByLabelText("Start new sessions") as HTMLInputElement).checked).toBe(true);

    await openScopePicker();
    fireEvent.click(await screen.findByRole("option", { name: "Team" }));
    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Dispatcher" } });
    fireEvent.change(screen.getByLabelText("Sessions working at once, at most"), { target: { value: "2" } });
    const stall = screen.getByLabelText("Minutes idle before a session counts as stalled") as HTMLInputElement;
    expect(stall.value).toBe("30");
    fireEvent.change(stall, { target: { value: "5000" } });
    expect(stall.value).toBe("1440");
    fireEvent.change(stall, { target: { value: "45" } });
    await clickCreate();

    await waitFor(() => expect(draftSent()).toBeTruthy());
    expect(draftSent()).toMatchObject({
      scope: { kind: "many", projects: [], groups: ["Team"] },
      preset: "custom",
      policy: { limits: { maxLiveWorkers: 2, stallMinutes: 45 }, startSession: { allow: true } },
    });
  });

  it("lets the user pick the orchestrators it may message from Automatic's list, and the hourly limit", async () => {
    renderForm({ orchestrator_list: [summary("orch-r", "Reviewer")] });
    await screen.findByLabelText("Playbook instructions");
    const add = await screen.findByRole("button", { name: "Add an orchestrator" });
    expect(document.querySelector("select")).toBeNull();
    expect(screen.queryByLabelText("Messages to orchestrators per hour, at most")).toBeNull();
    fireEvent.click(add);
    fireEvent.click(await screen.findByRole("option", { name: "Reviewer" }));
    expect(screen.getByRole("list", { name: "Orchestrators it may message" }).textContent).toContain("Reviewer");
    expect((screen.getByRole("button", { name: "Add an orchestrator" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("Messages to orchestrators per hour, at most"), { target: { value: "5" } });

    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Dispatcher" } });
    await addProject("App");
    await clickCreate();
    await waitFor(() => expect(draftSent()).toBeTruthy());
    expect(draftSent()).toMatchObject({ policy: { messageOrchestrators: ["orch-r"], limits: { maxMessagesPerHour: 5 } } });
  });

  it("when editing, leaves itself out of May message, shows the saved list and drops a deleted orchestrator on save", async () => {
    const self = summary("orch-self", "Dispatcher", ["orch-r", "orch-gone"]);
    mockInvoke({
      agent_session_list_agents: [ready],
      agent_session_models: [],
      get_project_summaries: [{ name: "App", local_key: "key-app", directory: "/work/app" }],
      list_groups: [],
      list_mcp_server_configs: [],
      orchestrator_list: [self, summary("orch-r", "Reviewer")],
      orchestrator_scope_projects: [{ key: "key-app", name: "App" }],
      orchestrator_update: (args: InvokeArgs) => ({ ...(args?.draft as object), id: "orch-self", paused: false, createdAt: "t" }),
    });
    const onSaved = vi.fn();
    render(
      <AgentSessionsProvider active>
        <NewOrchestrator initial={{ ...self, policy: { ...self.policy, workerPermissionMode: "acceptEdits" } }} onSaved={onSaved} />
      </AgentSessionsProvider>,
    );
    const chosen = await screen.findByRole("list", { name: "Orchestrators it may message" });
    expect(chosen.textContent).toContain("Reviewer");
    expect(chosen.querySelectorAll("li")).toHaveLength(1);
    // Its own name is never offered, so with Reviewer chosen nothing is left.
    expect((screen.getByRole("button", { name: "Add an orchestrator" }) as HTMLButtonElement).disabled).toBe(true);

    const save = screen.getByRole("button", { name: "Save" }) as HTMLButtonElement;
    await waitFor(() => expect(save.disabled).toBe(false));
    fireEvent.click(save);
    await waitFor(() => expect(onSaved).toHaveBeenCalled());
    const call = invokeMock.mock.calls.find(([cmd]) => cmd === "orchestrator_update");
    const draft = (call?.[1] as { draft: { policy: { messageOrchestrators: string[] } } }).draft;
    expect(draft.policy.messageOrchestrators).toEqual(["orch-r"]);
  });

  it("shows why the backend refused", async () => {
    renderForm();
    mockInvoke({
      agent_session_list_agents: [ready],
      get_project_summaries: [{ name: "App", local_key: "key-app", directory: "/work/app" }],
      list_groups: [],
      orchestrator_preset: { playbook: "p", policy: policy(false) },
      orchestrator_create: () => Promise.reject("Each limit must be at least 1"),
    });
    await screen.findByLabelText("Playbook instructions");
    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Helper" } });
    await addProject("App");
    await clickCreate();
    expect((await screen.findByRole("alert")).textContent).toContain("Each limit must be at least 1");
  });

  it("saves every chosen project and group as one scope", async () => {
    renderForm();
    await screen.findByLabelText("Playbook instructions");
    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Mixed" } });
    await openScopePicker();
    fireEvent.click(await screen.findByRole("option", { name: "Team" }));
    await addProject("App");
    await clickCreate();
    await waitFor(() => expect(draftSent()).toBeTruthy());
    expect(draftSent()).toMatchObject({ scope: { kind: "many", projects: ["key-app"], groups: ["Team"] } });
  });

  it("when editing, shows the saved projects and groups and sends them back", async () => {
    const self = { ...summary("orch-self", "Mixed"), scope: { kind: "many" as const, projects: ["key-app"], groups: ["Team"] } };
    mockInvoke({
      agent_session_list_agents: [ready],
      agent_session_models: [],
      get_project_summaries: [{ name: "App", local_key: "key-app", directory: "/work/app" }],
      list_groups: ["Team"],
      list_mcp_server_configs: [],
      orchestrator_list: [self],
      orchestrator_scope_projects: [{ key: "key-app", name: "App" }],
      orchestrator_update: (args: InvokeArgs) => ({ ...(args?.draft as object), id: "orch-self", paused: false, createdAt: "t" }),
    });
    const onSaved = vi.fn();
    render(
      <AgentSessionsProvider active>
        <NewOrchestrator initial={{ ...self, policy: { ...self.policy, workerPermissionMode: "acceptEdits" } }} onSaved={onSaved} />
      </AgentSessionsProvider>,
    );
    const chosen = await screen.findByRole("list", { name: "Projects and groups it works in" });
    // The chips show once the saved scope is read; a project's name follows
    // when the project list loads.
    await waitFor(() => expect(chosen.textContent).toContain("App"));
    expect(chosen.textContent).toContain("Team");

    const save = screen.getByRole("button", { name: "Save" }) as HTMLButtonElement;
    await waitFor(() => expect(save.disabled).toBe(false));
    fireEvent.click(save);
    await waitFor(() => expect(onSaved).toHaveBeenCalled());
    const call = invokeMock.mock.calls.find(([cmd]) => cmd === "orchestrator_update");
    const draft = (call?.[1] as { draft: { scope: unknown } }).draft;
    expect(draft.scope).toEqual({ kind: "many", projects: ["key-app"], groups: ["Team"] });
  });

  it("when editing a group scope, opens with the group chosen and saves it", async () => {
    const self = { ...summary("orch-self", "Dispatcher"), scope: { kind: "group" as const, name: "Team" } };
    mockInvoke({
      agent_session_list_agents: [ready],
      agent_session_models: [],
      get_project_summaries: [{ name: "App", local_key: "key-app", directory: "/work/app" }],
      list_groups: ["Team"],
      list_mcp_server_configs: [],
      orchestrator_list: [self],
      orchestrator_scope_projects: [],
      orchestrator_update: (args: InvokeArgs) => ({ ...(args?.draft as object), id: "orch-self", paused: false, createdAt: "t" }),
    });
    const onSaved = vi.fn();
    render(
      <AgentSessionsProvider active>
        <NewOrchestrator initial={{ ...self, policy: { ...self.policy, workerPermissionMode: "acceptEdits" } }} onSaved={onSaved} />
      </AgentSessionsProvider>,
    );
    const chosen = await screen.findByRole("list", { name: "Projects and groups it works in" });
    expect(chosen.textContent).toContain("Team");

    const save = screen.getByRole("button", { name: "Save" }) as HTMLButtonElement;
    await waitFor(() => expect(save.disabled).toBe(false));
    fireEvent.click(save);
    await waitFor(() => expect(onSaved).toHaveBeenCalled());
    const call = invokeMock.mock.calls.find(([cmd]) => cmd === "orchestrator_update");
    const draft = (call?.[1] as { draft: { scope: unknown } }).draft;
    expect(draft.scope).toEqual({ kind: "many", projects: [], groups: ["Team"] });
  });

  it("starts a new orchestrator in the project the sidebar shows", async () => {
    renderForm({}, "key-app");
    await screen.findByLabelText("Playbook instructions");
    expect(await screen.findByRole("button", { name: "Remove App" })).toBeTruthy();
    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Helper" } });
    await clickCreate();
    await waitFor(() => expect(draftSent()).toBeTruthy());
    expect(draftSent()).toMatchObject({ scope: { kind: "many", projects: ["key-app"], groups: [] }, mcpServers: ["github"] });
  });

  it("does not start in a read-only project the sidebar shows", async () => {
    renderForm(
      {
        get_project_summaries: [
          { name: "App", local_key: "key-app", directory: "/work/app" },
          { name: "Locked", local_key: "key-locked", directory: "/work/locked", read_only: true },
        ],
      },
      "key-locked",
    );
    await screen.findByLabelText("Playbook instructions");
    await openScopePicker();
    // The projects have loaded once App is listed. Locked is not listed and not chosen.
    expect(await screen.findByRole("option", { name: "App" })).toBeTruthy();
    expect(screen.queryByRole("option", { name: "Locked" })).toBeNull();
    expect(screen.queryByRole("list", { name: "Projects and groups it works in" })).toBeNull();
  });

  it("offers no read-only project", async () => {
    renderForm({
      get_project_summaries: [
        { name: "App", local_key: "key-app", directory: "/work/app" },
        { name: "Locked", local_key: "key-locked", directory: "/work/locked", read_only: true },
      ],
    });
    await screen.findByLabelText("Playbook instructions");
    await openScopePicker();
    expect(await screen.findByRole("option", { name: "App" })).toBeTruthy();
    expect(screen.queryByRole("option", { name: "Locked" })).toBeNull();
  });

  it("keeps Create off without a scope, even with a name and a playbook", async () => {
    renderForm();
    const playbook = await screen.findByLabelText("Playbook instructions");
    await waitFor(() => expect((playbook as HTMLTextAreaElement).value).toBe("You are a triage orchestrator."));
    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Helper" } });
    expect(await screen.findByText("Choose projects or groups")).toBeTruthy();
    expect((screen.getByRole("button", { name: "Create orchestrator" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("keeps an MCP server the user removed off when the scope changes, and keeps one the user added", async () => {
    renderForm();
    await screen.findByLabelText("Playbook instructions");
    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Helper" } });
    await addProject("App");
    // The App project's selected server starts the list.
    expect(await screen.findByText("github")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    expect(screen.queryByText("github")).toBeNull();
    // Removing or adding a server must not submit the form.
    expect(invokeMock.mock.calls.some(([cmd]) => cmd === "orchestrator_create")).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Add from Library" }));
    fireEvent.click(await screen.findByRole("button", { name: "linear" }));
    expect(invokeMock.mock.calls.some(([cmd]) => cmd === "orchestrator_create")).toBe(false);

    // Adding the group re-reads the scope's servers, which still include github.
    await openScopePicker();
    fireEvent.click(await screen.findByRole("option", { name: "Team" }));
    await waitFor(() => expect(screen.getByText("linear")).toBeTruthy());
    await clickCreate();
    await waitFor(() => expect(draftSent()).toBeTruthy());
    expect(draftSent()).toMatchObject({ mcpServers: ["linear"] });
  });

  it("creates an orchestrator on the plan picked in the agent rail", async () => {
    const onSaved = renderForm({
      agent_session_list_agents: [ready, agentSetup({ plan: "0123456789abcdef0123456789abcdef", planLabel: "Work" })],
    });
    await screen.findByLabelText("Playbook instructions");
    fireEvent.change(screen.getByPlaceholderText("Question helper"), { target: { value: "Helper" } });
    await addProject("App");
    await openModelPicker();
    fireEvent.click(within(screen.getByRole("group", { name: "Agent" })).getByRole("button", { name: "Claude Code · Work" }));
    await clickCreate();
    await waitFor(() => expect(onSaved).toHaveBeenCalled());
    expect(draftSent()).toMatchObject({ agent: "claude", plan: "0123456789abcdef0123456789abcdef" });
    expect(invokeMock.mock.calls.some(([cmd, args]) => cmd === "agent_session_models" && (args as InvokeArgs)?.plan === "0123456789abcdef0123456789abcdef")).toBe(true);
  });

  it("when editing, says the saved plan was removed and keeps it until another is picked", async () => {
    const self = { ...summary("orch-self", "On Work"), plan: "0123456789abcdef0123456789abcdef" };
    mockInvoke({
      agent_session_list_agents: [ready],
      agent_session_models: [],
      get_project_summaries: [{ name: "App", local_key: "key-app", directory: "/work/app" }],
      list_groups: [],
      list_mcp_server_configs: [],
      orchestrator_list: [self],
      orchestrator_scope_projects: [{ key: "key-app", name: "App" }],
      orchestrator_update: (args: InvokeArgs) => ({ ...(args?.draft as object), id: "orch-self", paused: false, createdAt: "t" }),
    });
    render(
      <AgentSessionsProvider active>
        <NewOrchestrator initial={{ ...self, policy: { ...self.policy, workerPermissionMode: "acceptEdits" } }} onSaved={vi.fn()} />
      </AgentSessionsProvider>,
    );
    expect(await screen.findByText(/The plan this orchestrator runs on was removed/)).toBeTruthy();
    await openModelPicker();
    const rail = screen.getByRole("group", { name: "Agent" });
    expect(within(rail).getByRole("button", { name: "Claude Code · Removed plan" })).toHaveAttribute("aria-pressed", "true");
    expect(within(rail).getByRole("button", { name: "Claude Code" })).toHaveAttribute("aria-pressed", "false");

    fireEvent.click(within(rail).getByRole("button", { name: "Claude Code" }));
    await waitFor(() => expect(screen.queryByText(/The plan this orchestrator runs on was removed/)).toBeNull());
  });
});
