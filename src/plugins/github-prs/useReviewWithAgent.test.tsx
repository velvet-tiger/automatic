import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { AgentSessionsProvider } from "../../pages/utilities/agent-sessions/AgentSessionsProvider";
import { saveMode, savedMode } from "../../lib/agentSessions";
import { useReviewWithAgent } from "./useReviewWithAgent";
import { detail, TAG } from "./fixtures";

const untrusted = { folder: "/w/review-pr-1", trusted: false, settings: [], fingerprint: "fp" };

function Harness() {
  const agent = useReviewWithAgent(vi.fn());
  return (
    <div>
      <button onClick={() => void agent.reviewWithAgent(detail(1, "First change"), TAG)}>review first</button>
      <button onClick={() => void agent.trustAndStart()}>trust</button>
      {agent.review && <p>needs trust</p>}
      {agent.error && <p>{agent.error}</p>}
    </div>
  );
}

beforeEach(() => {
  resetInvokeMock();
  localStorage.clear();
});

describe("useReviewWithAgent", () => {
  it("waits for trust, then starts in Plan mode with the pull request it was made for", async () => {
    // The project's last pick would start a session that acts on its own.
    saveMode(TAG.key, "auto");
    mockInvoke({
      agent_session_create_review_worktree: { folder: untrusted.folder, branch: "review/pr-1", warnings: [], trust: untrusted },
      agent_session_list_agents: [{ agent: "claude", label: "Claude", state: "ready", version: "1", message: null, fix: null }],
      agent_session_models: [],
      agent_session_start: "session-1",
      agent_session_prompt: "sent",
      agent_session_list: [],
      agent_session_transcript: [],
    });
    render(
      <AgentSessionsProvider active={false}>
        <Harness />
      </AgentSessionsProvider>,
    );

    fireEvent.click(screen.getByText("review first"));
    await screen.findByText("needs trust");
    expect(invokeMock.mock.calls.some(([cmd]) => cmd === "agent_session_start")).toBe(false);

    fireEvent.click(screen.getByText("trust"));
    await waitFor(() => expect(invokeMock.mock.calls.some(([cmd]) => cmd === "agent_session_prompt")).toBe(true));

    const start = invokeMock.mock.calls.find(([cmd]) => cmd === "agent_session_start")![1] as Record<string, unknown>;
    expect(start.permissionMode).toBe("plan");
    expect(start.worktree).toEqual({ folder: untrusted.folder, branch: "review/pr-1" });
    const prompt = invokeMock.mock.calls.find(([cmd]) => cmd === "agent_session_prompt")![1] as { text: string };
    expect(prompt.text).toContain("Number: 1");
    expect(prompt.text).toContain("Title: First change");
    // The review's mode is not saved as the project's last pick.
    expect(savedMode(TAG.key)).toBe("auto");
  });
});
