/**
 * Orchestrators pinned above the session list: a one-line summary each, a
 * badge for what needs the user, a "via" tag on the sessions they started,
 * and only those in scope when a project is open.
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import { act, render, screen, fireEvent, waitFor } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../../test/tauriMock";
import { AgentSessionsProvider, useAgentSessions } from "./AgentSessionsProvider";
import SessionList from "./SessionList";
import type { AgentSetup, SessionSummary } from "../../../lib/agentSessions";
import type { OrchestratorSummary } from "../../../lib/orchestrators";
import { loadAgentSessionsEnabled, resetAgentSessionsEnabledForTests } from "../../../lib/agentSessionsSetting";
import {
  loadOrchestratorsEnabled,
  resetOrchestratorsEnabledForTests,
  setOrchestratorsEnabled,
} from "../../../lib/orchestratorsSetting";

const ready: AgentSetup = { agent: "claude", label: "Claude Code", state: "ready", version: "1.0.0", message: null, fix: null };

const worker: SessionSummary = {
  id: "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11",
  agent: "claude",
  project: "key-app",
  folder: "/work/app",
  title: "Fix the build",
  agentSessionId: "cli-1",
  startedAt: "2026-12-07T00:00:00Z",
  updatedAt: "2026-12-07T00:00:00Z",
  running: true,
  activity: "working",
  activitySince: "2026-12-07T00:00:00Z",
  backgroundTasks: 0,
  orchestratorId: "orch-1",
};

const orchestrator = (over: Partial<OrchestratorSummary>): OrchestratorSummary => ({
  id: "orch-1",
  name: "Question helper",
  scope: { kind: "project", key: "key-app" },
  playbook: "Answer questions.",
  preset: "triage",
  agent: "claude",
  model: null,
  effort: null,
  policy: {
    limits: { maxLiveWorkers: 4, maxStartsPerHour: 6, maxMessagesPerHour: 20 },
    startSession: { allow: false, projects: [] },
    answerQuestion: { allow: true },
    sendMessage: { allow: false },
    actOnUserSessions: { allow: true },
    workerPermissionMode: "ask",
    merge: { allow: false, targets: ["main"] },
    handOffTo: [],
    messageOrchestrators: [],
    runChecksWithoutApproval: { allow: false },
    workersInMainCheckout: { allow: false },
  },
  paused: false,
  createdAt: "2026-12-12T00:00:00Z",
  projects: ["key-app"],
  scopeName: "App",
  workers: { working: 3, waiting: 0, question: 0, held: 0 },
  needsYou: 1,
  approvals: [],
  mcpServers: [],
  scheduleMinutes: null,
  checkCommands: {},
  run: null,
  ...over,
});

/** Shows which pane the provider would show, so a test can see a click land. */
function Pane() {
  const { creatingOrchestrator, orchestratorId } = useAgentSessions();
  return <p data-testid="pane">{creatingOrchestrator ? "new" : (orchestratorId ?? "none")}</p>;
}

function renderList(list: OrchestratorSummary[], project: string | null = null) {
  mockInvoke({
    agent_session_list_agents: [ready],
    get_project_summaries: [
      { name: "App", local_key: "key-app", directory: "/work/app" },
      { name: "Docs", local_key: "key-docs", directory: "/work/docs" },
    ],
    agent_session_list: [worker],
    orchestrator_list: list,
  });
  return render(
    <AgentSessionsProvider active project={project}>
      <SessionList />
      <Pane />
    </AgentSessionsProvider>,
  );
}

describe("OrchestratorList", () => {
  beforeEach(async () => {
    resetInvokeMock();
    // Agents and orchestrators are both on. The tests below mock other
    // commands, so these settings are read once here.
    mockInvoke({ read_settings: { agent_sessions_enabled: true, orchestrators_enabled: true } });
    resetAgentSessionsEnabledForTests();
    resetOrchestratorsEnabledForTests();
    await act(async () => {
      await Promise.all([loadAgentSessionsEnabled(), loadOrchestratorsEnabled()]);
    });
  });

  it("is not shown, and orchestrators are not read, while orchestrators are off", async () => {
    mockInvoke({
      read_settings: { agent_sessions_enabled: true, orchestrators_enabled: false },
      agent_session_list_agents: [ready],
      get_project_summaries: [{ name: "App", local_key: "key-app", directory: "/work/app" }],
      agent_session_list: [worker],
      orchestrator_list: [orchestrator({})],
    });
    await act(() => loadOrchestratorsEnabled());
    render(
      <AgentSessionsProvider active>
        <SessionList />
      </AgentSessionsProvider>,
    );
    expect(await screen.findByText("Fix the build")).toBeTruthy();
    expect(screen.queryByRole("region", { name: "Orchestrators" })).toBeNull();
    expect(invokeMock.mock.calls.some(([cmd]) => cmd === "orchestrator_list")).toBe(false);
  });

  it("reads the orchestrators when they turn on, even while the Sessions area is closed", async () => {
    let stored: Record<string, unknown> = { agent_sessions_enabled: true, orchestrators_enabled: true };
    mockInvoke({
      read_settings: () => stored,
      write_settings: (args: InvokeArgs) => {
        stored = (args as { settings: Record<string, unknown> }).settings;
        return null;
      },
      orchestrator_list: [orchestrator({})],
    });
    await act(() => setOrchestratorsEnabled(false));
    render(
      <AgentSessionsProvider active={false}>
        <SessionList />
      </AgentSessionsProvider>,
    );
    const listed = () => invokeMock.mock.calls.some(([cmd]) => cmd === "orchestrator_list");
    expect(listed()).toBe(false);

    await act(() => setOrchestratorsEnabled(true));
    await waitFor(() => expect(listed()).toBe(true));
  });

  it("hides the section when orchestrators are turned off, and shows it again when they are turned on", async () => {
    let stored: Record<string, unknown> = { agent_sessions_enabled: true, orchestrators_enabled: true };
    mockInvoke({
      read_settings: () => stored,
      write_settings: (args: InvokeArgs) => {
        stored = (args as { settings: Record<string, unknown> }).settings;
        return null;
      },
      agent_session_list_agents: [ready],
      get_project_summaries: [{ name: "App", local_key: "key-app", directory: "/work/app" }],
      agent_session_list: [worker],
      orchestrator_list: [orchestrator({})],
    });
    render(
      <AgentSessionsProvider active>
        <SessionList />
      </AgentSessionsProvider>,
    );
    expect(await screen.findByRole("region", { name: "Orchestrators" })).toBeTruthy();

    const listReads = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "orchestrator_list").length;

    await act(() => setOrchestratorsEnabled(false));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Orchestrators" })).toBeNull());
    const readsWhileOff = listReads();

    // Turning them on reads the list again, even though the section was closed.
    await act(() => setOrchestratorsEnabled(true));
    expect(await screen.findByRole("region", { name: "Orchestrators" })).toBeTruthy();
    expect(listReads()).toBeGreaterThan(readsWhileOff);
  });

  it("pins each orchestrator with its summary and what needs the user", async () => {
    renderList([orchestrator({})]);
    expect(await screen.findByText("Question helper")).toBeTruthy();
    expect(screen.getByText("3 working, 1 needs you")).toBeTruthy();
    expect(screen.getByLabelText("1 need you")).toBeTruthy();
    // The pinned list sits above the sessions.
    const section = screen.getByRole("region", { name: "Orchestrators" });
    const row = screen.getByText("Fix the build");
    expect(section.compareDocumentPosition(row) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("tags a session an orchestrator started with its name", async () => {
    const { container } = renderList([orchestrator({})]);
    await screen.findByText("Fix the build");
    await waitFor(() => expect(container.querySelector("[data-via-orchestrator]")?.textContent).toContain("via Question helper"));
  });

  it("says when an orchestrator is paused, and still shows what waits on the user, muted", async () => {
    renderList([orchestrator({ paused: true })]);
    expect(await screen.findByText("Paused")).toBeTruthy();
    const badge = screen.getByLabelText("1 need you");
    expect(badge.className).toContain("text-text-muted");
    expect(badge.getAttribute("title")).toContain("Resume the orchestrator");
  });

  it("opens an orchestrator, or the form for a new one", async () => {
    renderList([orchestrator({})]);
    fireEvent.click(await screen.findByText("Question helper"));
    expect(screen.getByTestId("pane").textContent).toBe("orch-1");
    fireEvent.click(screen.getByRole("button", { name: "New orchestrator" }));
    expect(screen.getByTestId("pane").textContent).toBe("new");
  });

  it("shows only orchestrators whose scope holds the open project", async () => {
    renderList(
      [orchestrator({}), orchestrator({ id: "orch-2", name: "Docs helper", projects: ["key-docs"] })],
      "key-docs",
    );
    expect(await screen.findByText("Docs helper")).toBeTruthy();
    expect(screen.queryByText("Question helper")).toBeNull();
  });

  it("shows what an orchestrator waits on only on its own row, with no Needs you rows of its own", async () => {
    const approval = (key: string) => ({ key, summary: `${key} needs you`, detail: null, sessionId: null, since: "t", updatedAt: "t" });
    const { container } = renderList([orchestrator({ needsYou: 2, approvals: [approval("deploy"), approval("rename")] })]);
    expect(await screen.findByLabelText("2 need you")).toBeTruthy();
    expect(screen.queryByText("deploy needs you")).toBeNull();
    expect(screen.queryByText("rename needs you")).toBeNull();
    // The worker is working, so the list's only group is Working: the
    // orchestrator's items add no Needs you group and no rows.
    const headings = [...container.querySelectorAll("p")]
      .map((p) => p.textContent)
      .filter((t) => ["Needs you", "Working", "Waiting", "On hold", "Complete", "Earlier"].includes(t ?? ""));
    expect(headings).toEqual(["Working"]);
    fireEvent.click(screen.getByText("Question helper"));
    expect(screen.getByTestId("pane").textContent).toBe("orch-1");
  });

  it("keeps a paused orchestrator's items out of the session list, counted on its own row", async () => {
    const approval = { key: "deploy", summary: "A deploy needs you", detail: null, sessionId: null, since: "t", updatedAt: "t" };
    renderList([orchestrator({ paused: true, approvals: [approval] })]);
    expect(await screen.findByText("Paused")).toBeTruthy();
    expect(screen.queryByText("A deploy needs you")).toBeNull();
    expect(screen.getByLabelText("1 need you")).toBeTruthy();
  });

  it("closes an orchestrator once it is gone from the list", async () => {
    let list = [orchestrator({})];
    mockInvoke({
      agent_session_list_agents: [ready],
      get_project_summaries: [{ name: "App", local_key: "key-app", directory: "/work/app" }],
      agent_session_list: [worker],
      orchestrator_list: () => list,
    });
    function Refresh() {
      const { refreshOrchestrators } = useAgentSessions();
      return <button onClick={() => void refreshOrchestrators()}>refresh</button>;
    }
    render(
      <AgentSessionsProvider active>
        <SessionList />
        <Pane />
        <Refresh />
      </AgentSessionsProvider>,
    );
    fireEvent.click(await screen.findByText("Question helper"));
    expect(screen.getByTestId("pane").textContent).toBe("orch-1");
    list = [];
    fireEvent.click(screen.getByText("refresh"));
    await waitFor(() => expect(screen.getByTestId("pane").textContent).toBe("none"));
  });

  it("tells the backend which session is open while the window has focus", async () => {
    renderList([orchestrator({})]);
    fireEvent.click(await screen.findByText("Fix the build"));
    const calls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "orchestrator_set_focused_session").map(([, a]) => a);
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    fireEvent.focus(window);
    await waitFor(() => expect(calls()).toContainEqual({ sessionId: worker.id }));
    vi.spyOn(document, "hasFocus").mockReturnValue(false);
    fireEvent.blur(window);
    await waitFor(() => expect(calls()[calls().length - 1]).toEqual({ sessionId: null }));
  });

  it("invites the user to make one when there are none", async () => {
    renderList([]);
    expect(await screen.findByText("An orchestrator can answer routine questions for you.")).toBeTruthy();
  });
});
