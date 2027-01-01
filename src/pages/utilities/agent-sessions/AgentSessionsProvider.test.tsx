/**
 * The provider's response to the open project changing: a session of a
 * different project closes, a session of the new project stays open (also
 * one saved under the project's name), and a session not in the list yet
 * stays open.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../../test/tauriMock";
import { listen } from "@tauri-apps/api/event";
import { AGENT_SESSION_EVENT, SESSIONS_CHANGED_EVENT, type SessionSummary } from "../../../lib/agentSessions";
import { loadAgentSessionsEnabled, resetAgentSessionsEnabledForTests } from "../../../lib/agentSessionsSetting";
import { ORCHESTRATOR_CHANGED_EVENT, type OrchestratorSummary } from "../../../lib/orchestrators";
import { loadOrchestratorsEnabled, resetOrchestratorsEnabledForTests } from "../../../lib/orchestratorsSetting";
import { link } from "../../../plugins/tasks/fixtures";
import { parseNextStep } from "./nextStep";
import { forgetNextStep, keepNextStep, keptNextStep, startNextStepRead } from "./nextStepCache";
import { AgentSessionsProvider, useAgentSessions, type AgentSessionsState } from "./AgentSessionsProvider";

const session = (id: string, project: string): SessionSummary => ({
  id,
  agent: "claude",
  project,
  folder: "/x",
  title: id,
  agentSessionId: null,
  startedAt: "2026-12-01T00:00:00Z",
  updatedAt: "2026-12-01T00:00:00Z",
  running: false,
  activity: null,
  activitySince: null,
  backgroundTasks: 0,
});

let state: AgentSessionsState | null = null;

/** Shows the open session's id and keeps the state for the test to call. */
function Probe() {
  state = useAgentSessions();
  return <div data-testid="open">{state.feed?.sessionId ?? "none"}</div>;
}

function mount(list: SessionSummary[]) {
  mockInvoke({
    agent_session_list_agents: [],
    agent_session_list: list,
    agent_session_transcript: [],
    get_project_summaries: [
      { name: "App", local_key: "key-app", id: "id-app", directory: "/app" },
      { name: "Docs", local_key: "key-docs", id: "id-docs", directory: "/docs" },
    ],
  });
  const view = render(
    <AgentSessionsProvider active project="key-app">
      <Probe />
    </AgentSessionsProvider>,
  );
  const switchTo = (project: string | null) =>
    view.rerender(
      <AgentSessionsProvider active project={project}>
        <Probe />
      </AgentSessionsProvider>,
    );
  return switchTo;
}

async function openSession(id: string) {
  await act(async () => {
    await state!.open(id);
  });
  expect(screen.getByTestId("open")).toHaveTextContent(id);
}

describe("AgentSessionsProvider when the open project changes", () => {
  beforeEach(() => {
    resetInvokeMock();
    state = null;
  });

  it("closes an open session that belongs to another project", async () => {
    const switchTo = mount([session("s-app", "key-app")]);
    await waitFor(() => expect(state!.sessions).toHaveLength(1));
    await openSession("s-app");
    switchTo("key-docs");
    expect(screen.getByTestId("open")).toHaveTextContent("none");
  });

  it("keeps an open session of the new project, also one saved under its name", async () => {
    const switchTo = mount([session("s-docs", "Docs")]);
    await waitFor(() => expect(state!.sessions).toHaveLength(1));
    await waitFor(() => expect(state!.projects).toHaveLength(2));
    await openSession("s-docs");
    switchTo("key-docs");
    expect(screen.getByTestId("open")).toHaveTextContent("s-docs");
  });

  it("keeps an open session the list does not hold yet", async () => {
    const switchTo = mount([]);
    await waitFor(() => expect(state!.projects).toHaveLength(2));
    await openSession("s-new");
    switchTo("key-docs");
    expect(screen.getByTestId("open")).toHaveTextContent("s-new");
  });

  it("keeps the open session when no project is open, such as in All sessions", async () => {
    const switchTo = mount([session("s-app", "key-app")]);
    await waitFor(() => expect(state!.sessions).toHaveLength(1));
    await openSession("s-app");
    switchTo(null);
    expect(screen.getByTestId("open")).toHaveTextContent("s-app");
    expect(state!.projectFilter).toBeNull();
  });
});

describe("AgentSessionsProvider.startDraft", () => {
  it("passes the task to the form, and none with a later draft", async () => {
    resetInvokeMock();
    mount([]);
    await waitFor(() => expect(state!.projects).toHaveLength(2));
    act(() => state!.startDraft("key-app", "", link("SHOP-142")));
    expect(state!.draft).toMatchObject({ project: "key-app", text: "", taskLink: link("SHOP-142") });
    act(() => state!.startDraft("key-app", "Tidy up"));
    expect(state!.draft).toMatchObject({ text: "Tidy up", taskLink: undefined });
  });
});

describe("AgentSessionsProvider when an opened chat reads as ended", () => {
  beforeEach(() => {
    resetInvokeMock();
    state = null;
  });

  const ended = [{ seq: 1, event: { type: "exited", code: 0, requested: true } }];
  const recoveries = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "agent_session_recover");

  async function openWith(running: boolean, transcript: unknown[]) {
    mount([]);
    mockInvoke({
      agent_session_list_agents: [],
      agent_session_list: [{ ...session("s-app", "key-app"), running }],
      agent_session_transcript: transcript,
      agent_session_recover: true,
      get_project_summaries: [],
    });
    await act(async () => {
      await state!.refreshSessions();
    });
    await waitFor(() => expect(state!.sessions).toHaveLength(1));
    await openSession("s-app");
  }

  it("restarts it when its agent still runs, each time it is opened", async () => {
    await openWith(true, ended);
    await waitFor(() => expect(recoveries()).toHaveLength(1));
    expect(recoveries()[0][1]).toEqual({ sessionId: "s-app" });
    await openSession("s-app");
    await waitFor(() => expect(recoveries()).toHaveLength(2));
  });

  it("leaves a session alone that has ended", async () => {
    await openWith(false, ended);
    expect(recoveries()).toHaveLength(0);
  });

  it("leaves a running session alone when its chat does not read as ended", async () => {
    await openWith(true, []);
    expect(recoveries()).toHaveLength(0);
  });
});

describe("AgentSessionsProvider when the backend changes the list", () => {
  beforeEach(() => {
    resetInvokeMock();
    vi.mocked(listen).mockClear();
    state = null;
  });

  it("reads the list again when the backend says it changed, such as after an archive", async () => {
    mount([session("s-app", "key-app")]);
    await waitFor(() => expect(state!.sessions).toHaveLength(1));
    const reads = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "agent_session_list").length;
    const before = reads();
    const subscription = vi.mocked(listen).mock.calls.find(([name]) => name === SESSIONS_CHANGED_EVENT);
    expect(subscription).toBeDefined();
    const handler = subscription![1] as (event: { event: string; id: number; payload: null }) => void;
    await act(async () => {
      handler({ event: SESSIONS_CHANGED_EVENT, id: 1, payload: null });
    });
    await waitFor(() => expect(reads()).toBeGreaterThan(before));
  });

  it("reads the list again when a model named a session, and shows its new title", async () => {
    let title = "the build is broken";
    mount([]);
    mockInvoke({
      agent_session_list_agents: [],
      agent_session_list: () => [{ ...session("s-app", "key-app"), title }],
      agent_session_transcript: [],
      get_project_summaries: [],
    });
    const subscription = vi.mocked(listen).mock.calls.find(([name]) => name === AGENT_SESSION_EVENT);
    const handler = subscription![1] as (event: { event: string; id: number; payload: unknown }) => void;
    title = "Fix the build";
    const event = { type: "autoNamed", title, replaces: "the build is broken" };
    await act(async () => handler({ event: AGENT_SESSION_EVENT, id: 1, payload: { sessionId: "s-app", seq: 3, event } }));
    await waitFor(() => expect(state!.sessions?.map((s) => s.title)).toEqual(["Fix the build"]));
  });

  it("reads the Next Step ahead of time when a turn ends, and drops it when a turn starts", async () => {
    mount([session("s-app", "key-app")]);
    await waitFor(() => expect(state!.sessions).toHaveLength(1));
    invokeMock.mockImplementation((cmd: string) =>
      Promise.resolve(
        cmd === "agent_session_peek_next_step"
          ? { state: "clean", folder: "/x", inWorktree: false, branch: "main", mainBranch: "main", uncommittedFiles: 0, beforeSessionFiles: [], aheadOfMain: 0, sessionCommits: null, head: "abc" }
          : [],
      ),
    );
    const subscription = vi.mocked(listen).mock.calls.find(([name]) => name === AGENT_SESSION_EVENT);
    expect(subscription).toBeDefined();
    const handler = subscription![1] as (event: { event: string; id: number; payload: unknown }) => void;
    const send = (type: string) =>
      act(async () => {
        handler({ event: AGENT_SESSION_EVENT, id: 1, payload: { sessionId: "s-app", seq: 1, event: { type, stop: "completed", message: null } } });
      });
    await send("turnEnded");
    expect(invokeMock).toHaveBeenCalledWith("agent_session_peek_next_step", { sessionId: "s-app" });
    expect(invokeMock).not.toHaveBeenCalledWith("agent_session_next_step", expect.anything());
    await waitFor(() => expect(keptNextStep("s-app")?.state).toBe("clean"));
    await send("turnStarted");
    expect(keptNextStep("s-app")).toBeNull();
    forgetNextStep("s-app");
  });

  it("turns the kept Next Step to merged as soon as the merge is recorded, without a git read", async () => {
    mount([session("s-app", "key-app")]);
    await waitFor(() => expect(state!.sessions).toHaveLength(1));
    keepNextStep(
      "s-app",
      parseNextStep({ state: "unmerged", folder: "/x", inWorktree: true, branch: "session/x", mainBranch: "main", aheadOfMain: 1 }),
      startNextStepRead(),
    );
    const subscription = vi.mocked(listen).mock.calls.find(([name]) => name === AGENT_SESSION_EVENT);
    const handler = subscription![1] as (event: { event: string; id: number; payload: unknown }) => void;
    const merged = (commit: string | null) => {
      const event = { type: "gitActed", action: "merge", branch: "session/x", into: "main", commit };
      return act(async () => handler({ event: AGENT_SESSION_EVENT, id: 1, payload: { sessionId: "s-app", seq: 1, event } }));
    };
    // With no commit, the branch has newer commits that are not merged.
    await merged(null);
    expect(keptNextStep("s-app")?.state).toBe("unmerged");
    await merged("f5c805e7");
    expect(keptNextStep("s-app")?.state).toBe("merged");
    forgetNextStep("s-app");
  });

  it("reads the list again when an orchestrator changed, since a worker's stage shows in it", async () => {
    mount([session("s-app", "key-app")]);
    await waitFor(() => expect(state!.sessions).toHaveLength(1));
    const reads = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "agent_session_list").length;
    const before = reads();
    const subscription = vi.mocked(listen).mock.calls.find(([name]) => name === ORCHESTRATOR_CHANGED_EVENT);
    expect(subscription).toBeDefined();
    const handler = subscription![1] as (event: { event: string; id: number; payload: string }) => void;
    await act(async () => {
      handler({ event: ORCHESTRATOR_CHANGED_EVENT, id: 1, payload: "orch-1" });
    });
    await waitFor(() => expect(reads()).toBeGreaterThan(before));
  });
});

describe("AgentSessionsProvider when many list changes arrive at once", () => {
  beforeEach(() => {
    resetInvokeMock();
    vi.mocked(listen).mockClear();
    state = null;
  });

  afterEach(() => {
    resetAgentSessionsEnabledForTests();
    resetOrchestratorsEnabledForTests();
  });

  it("keeps one read of each list running, with one follow-up, and shows the last read", async () => {
    // Both settings on, so the orchestrator list is read too.
    let holding = false;
    const held: Array<() => void> = [];
    const reads = { sessions: 0, orchestrators: 0 };
    let lastOrchestrators: OrchestratorSummary[] = [];
    /** Answers now, or once the test releases the reads it holds. */
    const reply = <T,>(value: T): Promise<T> =>
      holding ? new Promise<T>((resolve) => held.push(() => resolve(value))) : Promise.resolve(value);
    mockInvoke({
      read_settings: { agent_sessions_enabled: true, orchestrators_enabled: true },
      agent_session_list_agents: [],
      agent_session_transcript: [],
      get_project_summaries: [],
      agent_session_list: () => {
        reads.sessions += 1;
        return reply([session(`s-${reads.sessions}`, "key-app")]);
      },
      orchestrator_list: () => {
        reads.orchestrators += 1;
        lastOrchestrators = [];
        return reply(lastOrchestrators);
      },
    });
    await act(async () => {
      await loadAgentSessionsEnabled();
      await loadOrchestratorsEnabled();
    });
    render(
      <AgentSessionsProvider active project="key-app">
        <Probe />
      </AgentSessionsProvider>,
    );
    await waitFor(() => expect(state!.orchestratorsLoaded).toBe(true));
    // Let the first load's follow-up reads, such as the sweep's, finish.
    await act(() => new Promise((done) => setTimeout(done, 0)));
    const before = { ...reads };

    const subscriptions = vi.mocked(listen).mock.calls.filter(([name]) => name === AGENT_SESSION_EVENT);
    const handler = subscriptions[subscriptions.length - 1][1] as (event: { event: string; id: number; payload: unknown }) => void;
    holding = true;
    await act(async () => {
      for (let seq = 1; seq <= 100; seq += 1) {
        handler({ event: AGENT_SESSION_EVENT, id: seq, payload: { sessionId: "s-other", seq, event: { type: "started", agentSessionId: null, model: null } } });
      }
    });
    // While the first read of each list waits, the other 99 events share one follow-up.
    expect(reads.sessions - before.sessions).toBe(1);
    expect(reads.orchestrators - before.orchestrators).toBe(1);

    holding = false;
    await act(async () => {
      for (const release of held.splice(0)) release();
    });
    await waitFor(() => expect(reads.sessions - before.sessions).toBe(2));
    await waitFor(() => expect(reads.orchestrators - before.orchestrators).toBe(2));
    await waitFor(() => expect(state!.sessions.map((s) => s.id)).toEqual([`s-${reads.sessions}`]));
    expect(state!.orchestrators).toBe(lastOrchestrators);
  });
});

describe("AgentSessionsProvider list errors", () => {
  beforeEach(() => {
    resetInvokeMock();
    vi.mocked(listen).mockClear();
    state = null;
  });

  afterEach(() => {
    resetAgentSessionsEnabledForTests();
    resetOrchestratorsEnabledForTests();
  });

  /** Delivers a window event to the handler the provider subscribed last. */
  function fire(name: string, payload: unknown) {
    const subscriptions = vi.mocked(listen).mock.calls.filter(([event]) => event === name);
    const handler = subscriptions[subscriptions.length - 1][1] as (event: { event: string; id: number; payload: unknown }) => void;
    return act(async () => handler({ event: name, id: 1, payload }));
  }
  const sessionReads = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "agent_session_list").length;

  it("clears a sessions error when a later sessions read succeeds", async () => {
    let fail = true;
    mockInvoke({
      agent_session_list_agents: [],
      agent_session_list: () => (fail ? Promise.reject(new Error("Too many open files")) : Promise.resolve([session("s-app", "key-app")])),
      agent_session_transcript: [],
      get_project_summaries: [],
    });
    render(
      <AgentSessionsProvider active project="key-app">
        <Probe />
      </AgentSessionsProvider>,
    );
    await waitFor(() => expect(state!.error).toContain("Could not list the sessions: Error: Too many open files"));
    fail = false;
    await fire(SESSIONS_CHANGED_EVENT, null);
    await waitFor(() => expect(state!.error).toBeNull());
    expect(state!.sessions.map((s) => s.id)).toEqual(["s-app"]);
  });

  it("keeps an orchestrator error through a sessions read, and clears it when the orchestrator read succeeds", async () => {
    let failOrchestrators = true;
    mockInvoke({
      read_settings: { agent_sessions_enabled: true, orchestrators_enabled: true },
      agent_session_list_agents: [],
      agent_session_list: [session("s-app", "key-app")],
      agent_session_transcript: [],
      get_project_summaries: [],
      orchestrator_list: () => (failOrchestrators ? Promise.reject(new Error("denied")) : Promise.resolve([])),
    });
    await act(async () => {
      await loadAgentSessionsEnabled();
      await loadOrchestratorsEnabled();
    });
    render(
      <AgentSessionsProvider active project="key-app">
        <Probe />
      </AgentSessionsProvider>,
    );
    await waitFor(() => expect(state!.error).toContain("Could not list the orchestrators: Error: denied"));

    const before = sessionReads();
    const orchestratorReads = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "orchestrator_list").length;
    const orchestratorsBefore = orchestratorReads();
    await fire(SESSIONS_CHANGED_EVENT, null);
    await waitFor(() => expect(sessionReads()).toBeGreaterThan(before));
    // Their worker counts follow the sessions, so they are read again too.
    await waitFor(() => expect(orchestratorReads()).toBeGreaterThan(orchestratorsBefore));
    await act(() => new Promise((done) => setTimeout(done, 0)));
    expect(state!.error).toContain("Could not list the orchestrators");

    failOrchestrators = false;
    await fire(ORCHESTRATOR_CHANGED_EVENT, "orch-1");
    await waitFor(() => expect(state!.error).toBeNull());
  });

  it("dismisses the error shown, then the one behind it, and shows a failure that happens again", async () => {
    mockInvoke({
      agent_session_list_agents: [],
      agent_session_list: () => Promise.reject(new Error("EMFILE")),
      agent_session_transcript: [],
      get_project_summaries: () => Promise.reject(new Error("registry damaged")),
    });
    render(
      <AgentSessionsProvider active project="key-app">
        <Probe />
      </AgentSessionsProvider>,
    );
    await waitFor(() => expect(state!.error).toContain("Could not list the sessions"));
    await act(() => new Promise((done) => setTimeout(done, 0)));

    act(() => state!.dismissError());
    expect(state!.error).toContain("Could not load projects");
    act(() => state!.dismissError());
    expect(state!.error).toBeNull();

    await fire(SESSIONS_CHANGED_EVENT, null);
    await waitFor(() => expect(state!.error).toContain("Could not list the sessions"));
  });

  it("keeps an unrelated error after a sessions read fails and then succeeds", async () => {
    let failSessions = false;
    mockInvoke({
      agent_session_list_agents: [],
      agent_session_list: () => (failSessions ? Promise.reject(new Error("EMFILE")) : Promise.resolve([])),
      agent_session_transcript: [],
      get_project_summaries: () => Promise.reject(new Error("registry damaged")),
    });
    render(
      <AgentSessionsProvider active project="key-app">
        <Probe />
      </AgentSessionsProvider>,
    );
    await waitFor(() => expect(state!.error).toContain("Could not load projects"));

    failSessions = true;
    await fire(SESSIONS_CHANGED_EVENT, null);
    await waitFor(() => expect(state!.error).toContain("Could not list the sessions"));

    failSessions = false;
    await fire(SESSIONS_CHANGED_EVENT, null);
    await waitFor(() => expect(state!.error).toContain("Could not load projects"));
  });

  it("clears the orchestrator error when orchestrators are turned off", async () => {
    let settings = { agent_sessions_enabled: true, orchestrators_enabled: true };
    mockInvoke({
      read_settings: () => settings,
      agent_session_list_agents: [],
      agent_session_list: [],
      agent_session_transcript: [],
      get_project_summaries: [],
      orchestrator_list: () => Promise.reject(new Error("denied")),
    });
    await act(async () => {
      await loadAgentSessionsEnabled();
      await loadOrchestratorsEnabled();
    });
    render(
      <AgentSessionsProvider active project="key-app">
        <Probe />
      </AgentSessionsProvider>,
    );
    await waitFor(() => expect(state!.error).toContain("Could not list the orchestrators"));

    settings = { agent_sessions_enabled: true, orchestrators_enabled: false };
    await act(async () => {
      await loadOrchestratorsEnabled();
    });
    await waitFor(() => expect(state!.error).toBeNull());
  });
});

describe("AgentSessionsProvider Pause All and Stop All", () => {
  const running = (id: string): SessionSummary => ({ ...session(id, "key-app"), running: true, activity: "working", turnActive: true });

  beforeEach(() => {
    resetInvokeMock();
    state = null;
  });

  it("pauses the orchestrators first, then each session, and reads the list before and after", async () => {
    mount([running("s1"), running("s2")]);
    await waitFor(() => expect(state!.sessions).toHaveLength(2));
    invokeMock.mockClear();
    const reads = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "agent_session_list").length;
    const before = reads();

    let message: string | null = "unset";
    await act(async () => {
      message = await state!.pauseAll({ sessionIds: ["s1", "s2"], orchestratorIds: ["o1"] });
    });

    const commands = invokeMock.mock.calls.map(([cmd]) => cmd);
    expect(commands.indexOf("orchestrator_pause")).toBeLessThan(commands.indexOf("agent_session_pause"));
    expect(invokeMock).toHaveBeenCalledWith("orchestrator_pause", { id: "o1" });
    expect(invokeMock).toHaveBeenCalledWith("agent_session_pause", { sessionId: "s1" });
    expect(invokeMock).toHaveBeenCalledWith("agent_session_pause", { sessionId: "s2" });
    expect(reads() - before).toBe(2);
    expect(message).toBeNull();
    expect(state!.sessionError).toBeNull();
    expect(state!.bulkBusy).toBe(false);
  });

  it("keeps going after one session fails, and returns the count", async () => {
    mount([running("s1"), running("s2")]);
    await waitFor(() => expect(state!.sessions).toHaveLength(2));
    mockInvoke({
      agent_session_list_agents: [],
      agent_session_list: [running("s1"), running("s2")],
      agent_session_transcript: [],
      get_project_summaries: [],
      agent_session_pause: (args: InvokeArgs) => {
        if (args?.sessionId === "s2") throw new Error("backend said no");
        return "sent";
      },
    });

    let message: string | null = "unset";
    await act(async () => {
      message = await state!.pauseAll({ sessionIds: ["s1", "s2"], orchestratorIds: [] });
    });

    expect(invokeMock).toHaveBeenCalledWith("agent_session_pause", { sessionId: "s1" });
    expect(message).toBe("Could not pause 1 of 2: Error: backend said no");
    expect(state!.sessionError).toBeNull();
  });

  it("leaves out a session that stopped working while the orchestrators paused", async () => {
    mount([running("s1"), running("s2")]);
    await waitFor(() => expect(state!.sessions).toHaveLength(2));
    mockInvoke({
      agent_session_list_agents: [],
      agent_session_list: [running("s1"), { ...running("s2"), activity: "waiting" }],
      agent_session_transcript: [],
      get_project_summaries: [],
    });
    invokeMock.mockClear();

    let message: string | null = "unset";
    await act(async () => {
      message = await state!.pauseAll({ sessionIds: ["s1", "s2"], orchestratorIds: [] });
    });

    expect(invokeMock).toHaveBeenCalledWith("agent_session_pause", { sessionId: "s1" });
    expect(invokeMock).not.toHaveBeenCalledWith("agent_session_pause", { sessionId: "s2" });
    expect(message).toBeNull();
  });

  it("cancels each target's running turn when it stops them", async () => {
    mount([running("s1")]);
    await waitFor(() => expect(state!.sessions).toHaveLength(1));
    invokeMock.mockClear();

    await act(async () => {
      await state!.stopAll({ sessionIds: ["s1"], orchestratorIds: [] });
    });

    expect(invokeMock).toHaveBeenCalledWith("agent_session_cancel", { sessionId: "s1" });
    expect(invokeMock).not.toHaveBeenCalledWith("agent_session_pause", expect.anything());
  });

  it("leaves out a session whose turn has ended while a subagent still runs", async () => {
    mount([running("s1")]);
    await waitFor(() => expect(state!.sessions).toHaveLength(1));
    mockInvoke({
      agent_session_list_agents: [],
      agent_session_list: [{ ...running("s1"), turnActive: false, runningSubagents: ["a1"] }],
      agent_session_transcript: [],
      get_project_summaries: [],
    });
    invokeMock.mockClear();

    let message: string | null = "unset";
    await act(async () => {
      message = await state!.stopAll({ sessionIds: ["s1"], orchestratorIds: [] });
    });

    expect(invokeMock).not.toHaveBeenCalledWith("agent_session_cancel", expect.anything());
    expect(message).toBeNull();
  });
});
