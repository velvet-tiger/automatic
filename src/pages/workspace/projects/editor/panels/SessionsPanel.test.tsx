import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, fireEvent } from "@testing-library/react";
import { mockInvoke, resetInvokeMock } from "../../../../../test/tauriMock";
import type { SessionSummary } from "../../../../../lib/agentSessions";

const open = vi.fn().mockResolvedValue(undefined);
const startDraft = vi.fn();
vi.mock("../../../../utilities/agent-sessions/AgentSessionsProvider", () => ({
  useAgentSessions: () => ({ open, startDraft }),
}));

import { SessionsPanel, newSessionBlockedReason, sessionsForProject } from "./SessionsPanel";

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

/** A project with a folder and no read-only flag. */
const PANEL = { projectKey: "key-a", projectName: "Project A", hasFolder: true, readOnly: false };

describe("sessionsForProject", () => {
  it("keeps sessions saved under the project's key or its name", () => {
    const ids = sessionsForProject(SESSIONS, "key-a", "Project A").map((s) => s.id);
    expect(ids).toEqual(["live", "ask", "old", "by-name"]);
  });
});

describe("newSessionBlockedReason", () => {
  it("returns null when a session can start, and the reason when it cannot", () => {
    expect(newSessionBlockedReason(true, false)).toBeNull();
    expect(newSessionBlockedReason(false, false)).toMatch(/no folder/);
    expect(newSessionBlockedReason(true, true)).toMatch(/read-only/);
  });
});

describe("SessionsPanel", () => {
  beforeEach(() => {
    resetInvokeMock();
    open.mockClear();
    startDraft.mockClear();
  });

  it("groups this project's sessions by what they need", async () => {
    mockInvoke({ agent_session_list: SESSIONS });
    render(<SessionsPanel {...PANEL} onShowSessions={vi.fn()} />);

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
    render(<SessionsPanel {...PANEL} onShowSessions={onShowSessions} />);

    fireEvent.click(await screen.findByText("Old work"));
    expect(onShowSessions).toHaveBeenCalledTimes(1);
    expect(open).toHaveBeenCalledWith("old");
  });

  it("says so when no session has run in the project", async () => {
    mockInvoke({ agent_session_list: [session({ project: "key-b" })] });
    render(<SessionsPanel {...PANEL} onShowSessions={vi.fn()} />);

    expect(await screen.findByText(/No sessions have run in this project yet/)).toBeInTheDocument();
  });

  it("reports a failure to list the sessions", async () => {
    mockInvoke({ agent_session_list: () => { throw new Error("disk gone"); } });
    render(<SessionsPanel {...PANEL} onShowSessions={vi.fn()} />);

    expect(await screen.findByText(/Could not list the sessions/)).toBeInTheDocument();
  });

  describe("New session button", () => {
    it("shows above the sessions when the project has some", async () => {
      mockInvoke({ agent_session_list: SESSIONS });
      render(<SessionsPanel {...PANEL} onShowSessions={vi.fn()} />);

      expect(await screen.findByRole("button", { name: "New session" })).toBeEnabled();
      expect(screen.getByText("Old work")).toBeInTheDocument();
    });

    it("shows in the empty state", async () => {
      mockInvoke({ agent_session_list: [] });
      render(<SessionsPanel {...PANEL} onShowSessions={vi.fn()} />);

      expect(await screen.findByRole("button", { name: "New session" })).toBeEnabled();
    });

    it("opens the new-session form for this project and shows the Workspace", async () => {
      mockInvoke({ agent_session_list: [] });
      const onShowSessions = vi.fn();
      render(<SessionsPanel {...PANEL} onShowSessions={onShowSessions} />);

      fireEvent.click(await screen.findByRole("button", { name: "New session" }));
      expect(startDraft).toHaveBeenCalledWith("key-a", "");
      expect(onShowSessions).toHaveBeenCalledTimes(1);
    });

    it("is off, with the reason, when the project has no folder", async () => {
      mockInvoke({ agent_session_list: [] });
      const onShowSessions = vi.fn();
      render(<SessionsPanel {...PANEL} hasFolder={false} onShowSessions={onShowSessions} />);

      const button = await screen.findByRole("button", { name: "New session" });
      expect(button).toBeDisabled();
      expect(button).toHaveAttribute("title", "This project has no folder, so a session has nowhere to run.");
      fireEvent.click(button);
      expect(startDraft).not.toHaveBeenCalled();
      expect(onShowSessions).not.toHaveBeenCalled();
    });

    it("is off, with the reason, when the project is read-only", async () => {
      mockInvoke({ agent_session_list: [] });
      render(<SessionsPanel {...PANEL} readOnly onShowSessions={vi.fn()} />);

      const button = await screen.findByRole("button", { name: "New session" });
      expect(button).toBeDisabled();
      expect(button).toHaveAttribute("title", "This project is read-only, so it cannot take a new session.");
    });
  });
});
