/**
 * Orchestrators pinned above the session list: a one-line summary each, a
 * badge for what needs the user, a "via" tag on the sessions they started,
 * and only those in scope when a project is open.
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { AgentSessionsProvider, useAgentSessions } from "./AgentSessionsProvider";
import SessionList from "./SessionList";
import type { AgentSetup, SessionSummary } from "../../../lib/agentSessions";
import type { OrchestratorSummary } from "../../../lib/orchestrators";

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
  const { creatingOrchestrator, orchestratorId, orchestratorItem } = useAgentSessions();
  const shown = creatingOrchestrator ? "new" : (orchestratorId ?? "none");
  return <p data-testid="pane">{orchestratorItem ? `${shown}/${orchestratorItem}` : shown}</p>;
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
  beforeEach(() => resetInvokeMock());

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

  it("says when an orchestrator is paused, and shows no badge then", async () => {
    renderList([orchestrator({ paused: true })]);
    expect(await screen.findByText("Paused")).toBeTruthy();
    expect(screen.queryByLabelText("1 need you")).toBeNull();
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

  it("puts what an orchestrator waits on in the Needs you group, and opens it there", async () => {
    const approval = { key: "deploy", summary: "A deploy needs you", detail: null, sessionId: null, since: "t", updatedAt: "t" };
    const { container } = renderList([orchestrator({ approvals: [approval] })]);
    const item = await screen.findByText("A deploy needs you");
    const group = item.closest("div")?.parentElement?.closest("div");
    expect(group?.querySelector("p")?.textContent).toBe("Needs you");
    expect(container.querySelectorAll("[data-orchestrator-need]")).toHaveLength(1);
    fireEvent.click(item);
    expect(screen.getByTestId("pane").textContent).toBe("orch-1/deploy");
  });

  it("keeps a paused orchestrator's items in Needs you, marked paused", async () => {
    const approval = { key: "deploy", summary: "A deploy needs you", detail: null, sessionId: null, since: "t", updatedAt: "t" };
    renderList([orchestrator({ paused: true, approvals: [approval] })]);
    expect(await screen.findByText("A deploy needs you")).toBeTruthy();
    expect(screen.getByText("Question helper · orchestrator, paused", { exact: false })).toBeTruthy();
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
