/**
 * The session's right sidebar: closed by default, opened and closed from
 * the title line, and remembered across sessions. Usage is a Context Rail
 * panel. The sidebar shows it only when the session has no rail.
 */
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import SessionPanel from "./SessionPanel";
import SessionSidebar from "./SessionSidebar";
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
      onSend={() => Promise.resolve(true)}
      onCancel={noop}
      onCompact={noop}
      onAnswer={noop}
      onAnswerQuestion={noop}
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
    subagentId: "a1",
    toolCallId: null,
    title: "Build plugin core",
    agentType: "general-purpose",
    activity: null,
    report: "",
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
    render(<SessionSidebar usage={{ usage, selectedModel: "opus", running: true }} />);
    const sidebar = screen.getByRole("complementary", { name: "Session details" });
    expect(sidebar).toHaveTextContent("Max plan");
    expect(sidebar).toHaveTextContent("Weekly13% used");
    expect(within(sidebar).queryByText(/Fable/)).not.toBeInTheDocument();
    expect(sidebar).toHaveTextContent("Skills10K · 1.0%");
    expect(sidebar).toHaveTextContent("Compacts automatically at 967K tokens");
  });

  it("says when the agent has not reported usage", () => {
    render(<SessionSidebar usage={{ usage: null, selectedModel: null, running: true }} />);
    expect(screen.getByText("The agent has not reported usage yet.")).toBeInTheDocument();
  });

  it("shows no numbers for an ended session", () => {
    render(<SessionSidebar usage={{ usage, selectedModel: null, running: false }} />);
    expect(screen.getByText("Usage shows while the session runs.")).toBeInTheDocument();
    expect(screen.queryByText("Max plan")).not.toBeInTheDocument();
  });
});

describe("SessionSidebar usage with a rail", () => {
  it("leaves usage to the rail", async () => {
    await mockRail();
    renderInRail(<SessionSidebar usage={{ usage, selectedModel: null, running: true }} />);
    expect(await screen.findByRole("complementary", { name: "Session details" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Usage" })).not.toBeInTheDocument();
    expect(screen.queryByText("Max plan")).not.toBeInTheDocument();
  });

  it("shows usage itself when the project cannot be read", async () => {
    await mockRail({ read_project: () => Promise.reject("no such project") });
    renderInRail(<SessionSidebar usage={{ usage, selectedModel: null, running: true }} />);
    expect(await screen.findByRole("region", { name: "Usage" })).toHaveTextContent("Max plan");
  });
});

describe("SessionSidebar Compact now", () => {
  it("compacts when the session can take it", () => {
    const onCompact = vi.fn();
    render(<SessionSidebar usage={{ usage, selectedModel: null, running: true, onCompact }} />);
    fireEvent.click(screen.getByRole("button", { name: "Compact now" }));
    expect(onCompact).toHaveBeenCalledOnce();
  });

  it("is disabled without a handler, as during a turn", () => {
    render(<SessionSidebar usage={{ usage, selectedModel: null, running: true }} />);
    expect(screen.getByRole("button", { name: "Compact now" })).toBeDisabled();
  });

  it("is hidden for an ended session", () => {
    render(<SessionSidebar usage={{ usage, selectedModel: null, running: false, onCompact: () => {} }} />);
    expect(screen.queryByRole("button", { name: "Compact now" })).not.toBeInTheDocument();
  });
});

describe("SessionSidebar subagents", () => {
  const running: SubagentEntry = {
    kind: "subagent",
    subagentId: "a1",
    toolCallId: null,
    title: "Build plugin core",
    agentType: "general-purpose",
    activity: "cargo test",
    report: "",
    status: "running",
    startedAtMs: Date.now() - 65_000,
    runStartedAtMs: Date.now() - 65_000,
    finishedRunsMs: 0,
    endedAtMs: null,
  };

  it("lists the subagents still working, with what each does now", () => {
    render(<SessionSidebar usage={{ usage, selectedModel: null, running: true }} subagents={[running]} />);
    const section = screen.getByRole("region", { name: "Running subagents" });
    expect(section).toHaveTextContent("1 working");
    expect(section).toHaveTextContent("Build plugin core");
    expect(section).toHaveTextContent("general-purpose");
    expect(section).toHaveTextContent("cargo test");
    expect(section).toHaveTextContent("1m 05s");
  });

  it("hides the section when no subagent works", () => {
    render(<SessionSidebar usage={{ usage, selectedModel: null, running: true }} subagents={[]} />);
    expect(screen.queryByRole("region", { name: "Running subagents" })).not.toBeInTheDocument();
  });

  it("shows a subagent in the conversation when its row is clicked", () => {
    const onShow = vi.fn();
    render(<SessionSidebar usage={{ usage, selectedModel: null, running: true }} subagents={[running]} onShowSubagent={onShow} />);
    fireEvent.click(screen.getByRole("button", { name: /Build plugin core/ }));
    expect(onShow).toHaveBeenCalledWith("a1");
  });
});
