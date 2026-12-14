/**
 * The open session's chat reaches its own terminal tab: `!cmd` runs there
 * with Enter, and a reply's Run button types the command without Enter,
 * both in the session's working folder. Neither goes to the agent.
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { render } from "@testing-library/react";
import type { ComponentProps } from "react";
import AgentSessions from "./AgentSessions";
import type SessionPanel from "./agent-sessions/SessionPanel";

type PanelProps = ComponentProps<typeof SessionPanel>;

const captured = vi.hoisted(() => ({ props: null as PanelProps | null }));
const sendToSession = vi.hoisted(() => vi.fn<(command: unknown) => Promise<string | null>>());

vi.mock("./agent-sessions/SessionPanel", () => ({
  default: (props: PanelProps) => {
    captured.props = props;
    return null;
  },
}));

vi.mock("../../components/terminal/TerminalContext", () => ({
  useOptionalTerminal: () => ({ sendToSession }),
}));

const session = {
  id: "s1",
  agent: "claude",
  project: "proj",
  folder: "/work/tree-s1",
  title: "Fix tests",
  agentSessionId: null,
  startedAt: "2026-12-14T00:00:00Z",
  updatedAt: "2026-12-14T00:00:00Z",
  running: true,
  activity: "waiting",
  activitySince: null,
  backgroundTasks: 0,
};

vi.mock("./agent-sessions/AgentSessionsProvider", () => ({
  useAgentSessions: () => ({
    agents: [],
    projects: [],
    sessions: [session],
    feed: { sessionId: "s1", loaded: true, view: { agent: "claude" } },
    error: null,
    sessionError: null,
    setSessionError: () => {},
    refreshAgents: async () => {},
    refreshSessions: async () => {},
    open: async () => {},
    projectName: () => "Proj",
    projectDirectory: () => "/work/proj",
    projectFilter: "proj",
    scopeFilter: null,
    draft: null,
    clearDraft: () => {},
    setArchived: async () => {},
    rename: async () => {},
    showNew: () => {},
    orchestratorId: null,
    creatingOrchestrator: false,
    openOrchestrator: () => {},
    refreshOrchestrators: async () => {},
    orchestratorsOn: false,
  }),
}));

function panelProps(): PanelProps {
  if (!captured.props) throw new Error("the session panel did not render");
  return captured.props;
}

describe("AgentSessions terminal wiring", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({});
    sendToSession.mockReset();
    sendToSession.mockResolvedValue(null);
    captured.props = null;
  });

  it("runs !cmd in the session's tab with Enter, and does not send it to the agent", async () => {
    render(<AgentSessions onOpenSettings={() => {}} />);
    expect(await panelProps().onSend("!npm test", [])).toBe(true);
    expect(sendToSession).toHaveBeenCalledWith({
      sessionId: "s1",
      folder: "/work/tree-s1",
      title: "Fix tests",
      text: "npm test",
      submit: true,
    });
    expect(invokeMock.mock.calls.filter(([cmd]) => cmd === "agent_session_prompt")).toHaveLength(0);
  });

  it("types a reply's Run command into the session's tab without Enter", async () => {
    render(<AgentSessions onOpenSettings={() => {}} />);
    const run = panelProps().onRunCommand;
    if (!run) throw new Error("the Run handler is missing");
    expect(await run("ls -la")).toBeNull();
    expect(sendToSession).toHaveBeenCalledWith({
      sessionId: "s1",
      folder: "/work/tree-s1",
      title: "Fix tests",
      text: "ls -la",
      submit: false,
    });
  });
});
