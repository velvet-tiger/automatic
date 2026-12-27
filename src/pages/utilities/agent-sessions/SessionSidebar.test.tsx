/**
 * The session's right sidebar: closed by default, opened and closed from
 * the title line, and remembered across sessions. Usage and Changes are
 * Context Rail panels. The sidebar shows them itself only when the rail
 * cannot, and never twice when a pinned copy is shown.
 */
import { invokeMock, mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import SessionPanel from "./SessionPanel";
import SessionSidebar from "./SessionSidebar";
import ContextRail from "./rail/ContextRail";
import { PinnedPanels } from "./rail/RailPanel";
import { mockRail, renderInRail } from "./rail/railFixtures";
import {
  EMPTY_SESSION,
  type SessionSummary,
  type SessionUsage,
  type SessionView,
  type SubagentEntry,
} from "../../../lib/agentSessions";

const usage: SessionUsage = {
  plan: "Max",
  limits: [
    { label: "Weekly", percent: 13, resetsAt: null, windowMinutes: 10080, severity: "normal", model: null },
    { label: "Weekly · Fable", percent: 40, resetsAt: null, windowMinutes: 10080, severity: "normal", model: "Fable" },
  ],
  context: {
    usedTokens: 145_817,
    maxTokens: 1_000_000,
    autoCompactAt: 967_000,
    parts: [{ label: "Skills", tokens: 10_000, kind: "used" }],
  },
};

const session: SessionSummary = {
  id: "s1",
  agent: "claude",
  project: "demo",
  folder: "/tmp/demo",
  title: "Demo",
  agentSessionId: "cli-1",
  startedAt: "2026-12-10T00:00:00Z",
  updatedAt: "2026-12-10T00:00:00Z",
  running: true,
  activity: null,
  activitySince: null,
  backgroundTasks: 0,
};

const view: SessionView = { ...EMPTY_SESSION, usage };

const changes = { sessionId: "s1", projectKey: "key-app", turnActive: false };

const changesReply = {
  available: true,
  folder: "/tmp/demo",
  inWorktree: false,
  baseKind: "forkPoint",
  base: "50a2b9ea",
  mainBranch: "main",
  files: [{ path: "src/app.ts", kind: "modified", insertions: 3, deletions: 1, committed: false, beforeSession: false }],
  truncated: false,
  insertions: 3,
  deletions: 1,
};

function renderPanel(panelView: SessionView = view, loading = false) {
  const noop = () => {};
  return render(panelElement(panelView, loading, noop));
}

function panelElement(panelView: SessionView, loading: boolean, noop: () => void) {
  return (
    <SessionPanel
      session={session}
      agents={[]}
      projectName="demo"
      projectDirectory={null}
      onOpenProject={noop}
      view={panelView}
      loading={loading}
      error={null}
      onDismissError={() => {}}
      onSend={() => Promise.resolve(true)}
      onCancel={noop}
      onCompact={noop}
      onAnswer={noop}
      onAnswerQuestion={noop}
      onAnswerSessionRequest={() => Promise.resolve()}
      onSetMode={noop}
      onSetChoice={noop}
      onSwitchAgent={noop}
      onResume={() => Promise.resolve()}
      onRestartTurn={() => undefined}
      onArchive={() => undefined}
      onRename={() => undefined}
    />
  );
}

beforeEach(() => {
  localStorage.clear();
  mockInvoke({ agent_session_models: [] });
});

afterEach(() => {
  resetInvokeMock();
  localStorage.clear();
});

describe("SessionPanel right sidebar", () => {
  it("starts closed, opens from the toggle, and is remembered", () => {
    const first = renderPanel();
    expect(screen.queryByRole("complementary", { name: "Session details" })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Show session details" }));
    const sidebar = screen.getByRole("complementary", { name: "Session details" });
    expect(sidebar).toHaveTextContent("Max plan");
    expect(sidebar).toHaveTextContent("145,817 of 1,000,000 tokens");
    // The usage bars above the message box stay where they are.
    expect(screen.getByRole("button", { name: "Plan limits and context use" })).toBeInTheDocument();

    first.unmount();
    renderPanel();
    expect(screen.getByRole("complementary", { name: "Session details" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Hide session details" }));
    expect(screen.queryByRole("complementary", { name: "Session details" })).not.toBeInTheDocument();
    expect(localStorage.getItem("automatic.agentSessions.detailsSidebarOpen")).toBe("false");
  });

  const subagent = (status: SubagentEntry["status"]): SubagentEntry => ({
    kind: "subagent",
    entries: [],
    subagentId: "a1",
    toolCallId: null,
    title: "Build plugin core",
    agentType: "general-purpose",
    activity: null,
    report: "",
    usage: null,
    model: null,
    status,
    startedAtMs: Date.now(),
    runStartedAtMs: Date.now(),
    finishedRunsMs: 0,
    endedAtMs: status === "running" ? null : Date.now(),
  });

  it("opens for a session with a running subagent once it loads, without saving", () => {
    const withSubagent: SessionView = { ...view, entries: [subagent("running")] };
    const noop = () => {};
    const { rerender } = render(panelElement({ ...view, entries: [] }, true, noop));
    expect(screen.queryByRole("complementary", { name: "Session details" })).not.toBeInTheDocument();

    rerender(panelElement(withSubagent, false, noop));
    expect(screen.getByRole("complementary", { name: "Session details" })).toBeInTheDocument();
    expect(localStorage.getItem("automatic.agentSessions.detailsSidebarOpen")).toBeNull();
  });

  it("stays closed when no subagent is running", () => {
    renderPanel({ ...view, entries: [subagent("completed")] });
    expect(screen.queryByRole("complementary", { name: "Session details" })).not.toBeInTheDocument();
  });

  it("lists finished subagents in the sidebar once it is open", () => {
    renderPanel({ ...view, entries: [subagent("completed")] });
    fireEvent.click(screen.getByRole("button", { name: "Show session details" }));
    expect(screen.getByRole("region", { name: "Subagents" })).toHaveTextContent("Build plugin core");
  });

  it("does not reopen after the user closes it while a subagent runs", () => {
    const noop = () => {};
    const { rerender } = render(panelElement({ ...view, entries: [subagent("running")] }, false, noop));
    fireEvent.click(screen.getByRole("button", { name: "Hide session details" }));
    rerender(panelElement({ ...view, entries: [subagent("running"), { ...subagent("running"), subagentId: "a2" }] }, false, noop));
    expect(screen.queryByRole("complementary", { name: "Session details" })).not.toBeInTheDocument();
  });
});

describe("SessionSidebar usage without a rail", () => {
  it("shows the plan, the limits for the selected model, and the context breakdown", () => {
    render(<SessionSidebar changes={changes} usage={{ usage, selectedModel: "opus", running: true }} />);
    const sidebar = screen.getByRole("complementary", { name: "Session details" });
    expect(sidebar).toHaveTextContent("Max plan");
    expect(sidebar).toHaveTextContent("Weekly13% used");
    expect(within(sidebar).queryByText(/Fable/)).not.toBeInTheDocument();
    expect(sidebar).toHaveTextContent("Skills10K · 1.0%");
    expect(sidebar).toHaveTextContent("Compacts automatically at 967K tokens");
  });

  it("says when the agent has not reported usage", () => {
    render(<SessionSidebar changes={changes} usage={{ usage: null, selectedModel: null, running: true }} />);
    expect(screen.getByText("The agent has not reported usage yet.")).toBeInTheDocument();
  });

  it("shows no numbers for an ended session", () => {
    render(<SessionSidebar changes={changes} usage={{ usage, selectedModel: null, running: false }} />);
    expect(screen.getByText("Usage shows while the session runs.")).toBeInTheDocument();
    expect(screen.queryByText("Max plan")).not.toBeInTheDocument();
  });
});

describe("SessionSidebar usage with a rail", () => {
  it("leaves usage to the rail", async () => {
    await mockRail();
    renderInRail(<SessionSidebar changes={changes} usage={{ usage, selectedModel: null, running: true }} />);
    expect(await screen.findByRole("complementary", { name: "Session details" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Usage" })).not.toBeInTheDocument();
    expect(screen.queryByText("Max plan")).not.toBeInTheDocument();
  });

  it("shows usage itself when the project cannot be read", async () => {
    await mockRail({ read_project: () => Promise.reject("no such project") });
    renderInRail(<SessionSidebar changes={changes} usage={{ usage, selectedModel: null, running: true }} />);
    expect(await screen.findByRole("region", { name: "Usage" })).toHaveTextContent("Max plan");
  });
});

describe("SessionSidebar Compact now", () => {
  it("compacts when the session can take it", () => {
    const onCompact = vi.fn();
    render(<SessionSidebar changes={changes} usage={{ usage, selectedModel: null, running: true, onCompact }} />);
    fireEvent.click(screen.getByRole("button", { name: "Compact now" }));
    expect(onCompact).toHaveBeenCalledOnce();
  });

  it("is disabled without a handler, as during a turn", () => {
    render(<SessionSidebar changes={changes} usage={{ usage, selectedModel: null, running: true }} />);
    expect(screen.getByRole("button", { name: "Compact now" })).toBeDisabled();
  });

  it("is hidden for an ended session", () => {
    render(<SessionSidebar changes={changes} usage={{ usage, selectedModel: null, running: false, onCompact: () => {} }} />);
    expect(screen.queryByRole("button", { name: "Compact now" })).not.toBeInTheDocument();
  });
});

describe("SessionSidebar subagents", () => {
  // The fixtures are built when the file loads and the tests run later, so
  // the clock is pinned: a slow run must not turn 1m 05s into 1m 06s.
  const now = Date.now();
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(now);
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  const running: SubagentEntry = {
    kind: "subagent",
    entries: [],
    subagentId: "a1",
    toolCallId: null,
    title: "Build plugin core",
    agentType: "general-purpose",
    activity: "cargo test",
    report: "",
    usage: null,
    model: null,
    status: "running",
    startedAtMs: now - 65_000,
    runStartedAtMs: now - 65_000,
    finishedRunsMs: 0,
    endedAtMs: null,
  };

  it("lists the subagents still working, with what each does now", () => {
    render(<SessionSidebar changes={changes} usage={{ usage, selectedModel: null, running: true }} subagents={[running]} />);
    const section = screen.getByRole("region", { name: "Subagents" });
    expect(section).toHaveTextContent("1 working");
    expect(section).toHaveTextContent("Build plugin core");
    expect(section).toHaveTextContent("general-purpose");
    expect(section).toHaveTextContent("cargo test");
    expect(section).toHaveTextContent("1m 05s");
  });

  const finished = (id: string, status: SubagentEntry["status"], title: string): SubagentEntry => ({
    ...running,
    subagentId: id,
    title,
    activity: "last tool call",
    status,
    runStartedAtMs: now - 200_000,
    finishedRunsMs: 42_000,
    endedAtMs: now - 100_000,
  });

  it("lists finished subagents after the running ones, with how each ended and how long it ran", () => {
    render(
      <SessionSidebar
        changes={changes}
        usage={{ usage, selectedModel: null, running: true }}
        subagents={[running, finished("a2", "completed", "Port plan"), finished("a3", "failed", "Run checks")]}
      />,
    );
    const section = screen.getByRole("region", { name: "Subagents" });
    expect(section).toHaveTextContent("1 working · 2 done");
    const rows = within(section).getAllByRole("listitem");
    expect(rows.map((r) => r.textContent)).toEqual([
      expect.stringContaining("Build plugin core"),
      expect.stringContaining("Port plan"),
      expect.stringContaining("Run checks"),
    ]);
    expect(rows[1]).toHaveTextContent("Done");
    expect(rows[1]).toHaveTextContent("42s");
    expect(rows[1]).not.toHaveTextContent("last tool call");
    expect(rows[2]).toHaveTextContent("Failed");
  });

  it("keeps the section once every subagent has finished", () => {
    render(
      <SessionSidebar
        changes={changes}
        usage={{ usage, selectedModel: null, running: true }}
        subagents={[finished("a2", "stopped", "Port plan")]}
      />,
    );
    const section = screen.getByRole("region", { name: "Subagents" });
    expect(section).toHaveTextContent("1 done");
    expect(section).not.toHaveTextContent("working");
    expect(section).toHaveTextContent("Stopped");
  });

  it("shows each subagent's tokens and tools, and the total in the header", () => {
    render(
      <SessionSidebar
        changes={changes}
        usage={{ usage, selectedModel: null, running: true }}
        subagents={[
          { ...running, usage: { totalTokens: 48_200, toolUses: 31 } },
          { ...finished("a2", "completed", "Port plan"), usage: { totalTokens: 162_000, toolUses: 1 } },
          finished("a3", "failed", "Run checks"),
        ]}
      />,
    );
    const section = screen.getByRole("region", { name: "Subagents" });
    expect(within(section).getByRole("heading")).toHaveTextContent("1 working · 2 done · 210k tok");
    const rows = within(section).getAllByRole("listitem");
    expect(rows[0]).toHaveTextContent("48k tok · 31 tools");
    expect(rows[1]).toHaveTextContent("162k tok · 1 tool");
    expect(rows[2]).not.toHaveTextContent("tok");
  });

  it("leaves the token total out until a subagent reports usage", () => {
    render(<SessionSidebar changes={changes} usage={{ usage, selectedModel: null, running: true }} subagents={[running]} />);
    const section = screen.getByRole("region", { name: "Subagents" });
    expect(within(section).getByRole("heading")).not.toHaveTextContent("tok");
  });

  it("hides the section when the session has no subagents", () => {
    render(<SessionSidebar changes={changes} usage={{ usage, selectedModel: null, running: true }} subagents={[]} />);
    expect(screen.queryByRole("region", { name: "Subagents" })).not.toBeInTheDocument();
  });

  it("shows a subagent in the conversation when its row is clicked", () => {
    const onShow = vi.fn();
    render(<SessionSidebar changes={changes} usage={{ usage, selectedModel: null, running: true }} subagents={[running]} onShowSubagent={onShow} />);
    fireEvent.click(screen.getByRole("button", { name: /Build plugin core/ }));
    expect(onShow).toHaveBeenCalledWith("a1");
  });
});

describe("SessionSidebar changes", () => {
  it("shows the changes itself when the session has no rail", async () => {
    mockInvoke({ agent_session_changes: changesReply });
    render(<SessionSidebar changes={changes} usage={{ usage: null, selectedModel: null, running: true }} />);
    const region = screen.getByRole("region", { name: "Changes" });
    expect(await within(region).findByText("Since the branch left main (50a2b9ea)")).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("agent_session_changes", { sessionId: "s1" });
  });

  it("leaves the changes to the rail when it can show them", async () => {
    await mockRail({ agent_session_changes: changesReply });
    renderInRail(<SessionSidebar changes={changes} usage={{ usage: null, selectedModel: null, running: true }} />);
    expect(await screen.findByRole("complementary", { name: "Session details" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Changes" })).not.toBeInTheDocument();
    expect(invokeMock).not.toHaveBeenCalledWith("agent_session_changes", expect.anything());
  });

  it("shows Changes itself when the project cannot be read and it is not pinned", async () => {
    await mockRail({ read_project: () => Promise.reject("no such project"), agent_session_changes: changesReply });
    renderInRail(<SessionSidebar changes={changes} usage={{ usage: null, selectedModel: null, running: true }} />);
    const region = await screen.findByRole("region", { name: "Changes" });
    expect(await within(region).findByText("Since the branch left main (50a2b9ea)")).toBeInTheDocument();
  });

  it("shows no Changes for an orchestrator run, even pinned", async () => {
    localStorage.setItem("automatic.agentSessions.rail.pinnedPanels", JSON.stringify(["changes"]));
    await mockRail({ agent_session_changes: changesReply });
    renderInRail(
      <>
        <ContextRail />
        <SessionSidebar changes={null} usage={{ usage: null, selectedModel: null, running: true }}>
          <PinnedPanels />
        </SessionSidebar>
      </>,
      null,
      { changesOn: false },
    );
    expect(await screen.findByText("Pin a panel from the rail to keep it here.")).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Changes" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Changes/ })).not.toBeInTheDocument();
    expect(invokeMock).not.toHaveBeenCalledWith("agent_session_changes", expect.anything());
  });

  it("shows a pinned Usage once when the project cannot be read", async () => {
    localStorage.setItem("automatic.agentSessions.rail.pinnedPanels", JSON.stringify(["usage"]));
    await mockRail({ read_project: () => Promise.reject("no such project") });
    renderInRail(
      <>
        <ContextRail />
        <SessionSidebar changes={changes} usage={{ usage: null, selectedModel: null, running: true }}>
          <PinnedPanels />
        </SessionSidebar>
      </>,
      null,
      { usage },
    );
    expect(await screen.findByText(/Could not read the project/)).toBeInTheDocument();
    await waitFor(() => expect(screen.getAllByRole("region", { name: "Usage" })).toHaveLength(1));
    expect(screen.getByRole("region", { name: "Usage" })).toHaveTextContent("Max plan");
  });

  it("says how to fill the sidebar when no panel is pinned", async () => {
    await mockRail();
    renderInRail(<SessionSidebar changes={changes} usage={{ usage: null, selectedModel: null, running: true }} />);
    expect(await screen.findByText("Pin a panel from the rail to keep it here.")).toBeInTheDocument();
  });

  it("drops that line once a panel is pinned", async () => {
    localStorage.setItem("automatic.agentSessions.rail.pinnedPanels", JSON.stringify(["changes"]));
    await mockRail({ agent_session_changes: changesReply });
    renderInRail(
      <SessionSidebar changes={changes} usage={{ usage: null, selectedModel: null, running: true }}>
        <PinnedPanels />
      </SessionSidebar>,
    );
    expect(await screen.findByRole("region", { name: "Changes" })).toBeInTheDocument();
    expect(screen.queryByText("Pin a panel from the rail to keep it here.")).not.toBeInTheDocument();
  });

  it("shows a pinned Changes once when the project cannot be read", async () => {
    localStorage.setItem("automatic.agentSessions.rail.pinnedPanels", JSON.stringify(["changes"]));
    await mockRail({ read_project: () => Promise.reject("no such project"), agent_session_changes: changesReply });
    renderInRail(
      <>
        <ContextRail />
        <SessionSidebar changes={changes} usage={{ usage: null, selectedModel: null, running: true }}>
          <PinnedPanels />
        </SessionSidebar>
      </>,
    );
    expect(await screen.findByText(/Could not read the project/)).toBeInTheDocument();
    await waitFor(() => expect(screen.getAllByRole("region", { name: "Changes" })).toHaveLength(1));
  });
});
