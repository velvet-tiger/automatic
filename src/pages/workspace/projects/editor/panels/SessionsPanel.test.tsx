import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, fireEvent } from "@testing-library/react";
import { mockInvoke, resetInvokeMock } from "../../../../../test/tauriMock";
import type { SessionSummary } from "../../../../../lib/agentSessions";

const open = vi.fn().mockResolvedValue(undefined);
vi.mock("../../../../utilities/agent-sessions/AgentSessionsProvider", () => ({
  useAgentSessions: () => ({ open }),
}));

import { SessionsPanel, sessionsForProject } from "./SessionsPanel";

function session(overrides: Partial<SessionSummary>): SessionSummary {
  return {
    id: "s",
    agent: "claude",
    project: "key-a",
    folder: "/a",
    title: "A session",
    agentSessionId: "cli-1",
    startedAt: "2026-12-01T00:00:00Z",
    updatedAt: "2026-12-01T00:00:00Z",
    running: false,
    activity: null,
    activitySince: null,
    ...overrides,
  };
}

const SESSIONS: SessionSummary[] = [
  session({ id: "live", title: "Live work", running: true, activity: "working", activitySince: "2026-12-01T00:00:00Z" }),
  session({ id: "ask", title: "Has a question", running: true, activity: "question", activitySince: "2026-12-01T00:00:00Z" }),
  session({ id: "old", title: "Old work", agent: "codex" }),
  session({ id: "by-name", title: "Saved by name", project: "Project A" }),
  session({ id: "other", title: "Other project", project: "key-b" }),
];

describe("sessionsForProject", () => {
  it("keeps sessions saved under the project's key or its name", () => {
    const ids = sessionsForProject(SESSIONS, "key-a", "Project A").map((s) => s.id);
    expect(ids).toEqual(["live", "ask", "old", "by-name"]);
  });
});

describe("SessionsPanel", () => {
  beforeEach(() => {
    resetInvokeMock();
    open.mockClear();
  });

  it("groups this project's sessions by what they need", async () => {
    mockInvoke({ agent_session_list: SESSIONS });
    render(<SessionsPanel projectKey="key-a" projectName="Project A" onShowSessions={vi.fn()} />);

    expect(await screen.findByText("Needs you")).toBeInTheDocument();
    expect(screen.getByText("Working")).toBeInTheDocument();
    expect(screen.getByText("Earlier")).toBeInTheDocument();
    expect(screen.queryByText("Waiting")).not.toBeInTheDocument();
    expect(screen.getByText(/Question ·/)).toBeInTheDocument();
    expect(screen.getByText("Has a question")).toBeInTheDocument();
    expect(screen.getByText("Live work")).toBeInTheDocument();
    expect(screen.getByText("Old work")).toBeInTheDocument();
    expect(screen.getByText("Saved by name")).toBeInTheDocument();
    expect(screen.queryByText("Other project")).not.toBeInTheDocument();
  });

  it("shows the Workspace and opens the session when a row is clicked", async () => {
    mockInvoke({ agent_session_list: SESSIONS });
    const onShowSessions = vi.fn();
    render(<SessionsPanel projectKey="key-a" projectName="Project A" onShowSessions={onShowSessions} />);

    fireEvent.click(await screen.findByText("Old work"));
    expect(onShowSessions).toHaveBeenCalledTimes(1);
    expect(open).toHaveBeenCalledWith("old");
  });

  it("says so when no session has run in the project", async () => {
    mockInvoke({ agent_session_list: [session({ project: "key-b" })] });
    render(<SessionsPanel projectKey="key-a" projectName="Project A" onShowSessions={vi.fn()} />);

    expect(await screen.findByText(/No sessions have run in this project yet/)).toBeInTheDocument();
  });

  it("reports a failure to list the sessions", async () => {
    mockInvoke({ agent_session_list: () => { throw new Error("disk gone"); } });
    render(<SessionsPanel projectKey="key-a" projectName="Project A" onShowSessions={vi.fn()} />);

    expect(await screen.findByText(/Could not list the sessions/)).toBeInTheDocument();
  });
});
