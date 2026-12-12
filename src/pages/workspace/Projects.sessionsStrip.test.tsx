/**
 * The Workspace front page's "Needs you / Running" strip, as Projects
 * mounts it: shown while agents are on, hidden while they are off, and a
 * row opens its project's Sessions area.
 */
import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen } from "@testing-library/react";
import { mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { renderProjects } from "../../test/renderProjects";
import { loadAgentSessionsEnabled, resetAgentSessionsEnabledForTests } from "../../lib/agentSessionsSetting";
import type { SessionSummary } from "../../lib/agentSessions";

const SESSIONS: SessionSummary[] = [
  {
    id: "s-ask",
    agent: "claude",
    project: "key-alpha",
    folder: "/tmp/alpha",
    title: "Asks first",
    agentSessionId: null,
    startedAt: "2026-12-01T00:00:00Z",
    updatedAt: "2026-12-01T00:00:00Z",
    running: true,
    activity: "question",
    activitySince: null,
  },
  {
    id: "s-done",
    agent: "claude",
    project: "key-alpha",
    folder: "/tmp/alpha",
    title: "Finished work",
    agentSessionId: null,
    startedAt: "2026-12-01T00:00:00Z",
    updatedAt: "2026-12-01T00:00:00Z",
    running: false,
    activity: null,
    activitySince: null,
  },
];

async function mount(agentsEnabled: boolean) {
  mockInvoke({
    read_settings: { agent_sessions_enabled: agentsEnabled },
    get_project_summaries: [{ name: "alpha", local_key: "key-alpha", id: "id-alpha", directory: "/tmp/alpha" }],
    list_groups: [],
    agent_session_list: SESSIONS,
    agent_session_transcript: [],
  });
  await act(() => loadAgentSessionsEnabled());
  const onOpenProjectArea = vi.fn();
  renderProjects({ onOpenProjectArea });
  await screen.findAllByText("alpha");
  return onOpenProjectArea;
}

describe("Projects front page sessions strip", () => {
  beforeEach(() => {
    resetInvokeMock();
    resetAgentSessionsEnabledForTests();
    localStorage.clear();
  });

  it("lists the sessions that need the user, and opens one in its project's Sessions area", async () => {
    const onOpenProjectArea = await mount(true);
    const row = await screen.findByRole("button", { name: /Asks first/ });
    expect(screen.queryByText("Finished work")).toBeNull();
    fireEvent.click(row);
    expect(onOpenProjectArea).toHaveBeenCalledWith("key-alpha", "sessions");
  });

  it("is hidden while agents are off", async () => {
    await mount(false);
    expect(screen.queryByRole("region", { name: "Sessions that need you or are running" })).toBeNull();
    expect(screen.queryByText("Asks first")).toBeNull();
  });
});
