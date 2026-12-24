import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { loadSessionDefaults, resetSessionDefaultsForTests } from "../../lib/sessionDefaultsSetting";
import { AgentSessionsProvider } from "../../pages/utilities/agent-sessions/AgentSessionsProvider";
import { saveMode, savedMode } from "../../lib/agentSessions";
import { fixMode, useReviewWithAgent } from "./useReviewWithAgent";
import { fixKey, resetReviewStoreForTests, reviewKey } from "./reviewStore";
import { detail, TAG } from "./fixtures";
import { agentSetup } from "../../test/agentSetup";
import { scannedGit, untrustedFolder } from "../../test/folderTrust";

const untrusted = untrustedFolder("/w/review-pr-1", "fp");

/** A pull request 1 whose head moved on. */
const moved = { ...detail(1, "First change"), headRefOid: "b".repeat(40) };

function Harness({ label = "" }: { label?: string }) {
  const agent = useReviewWithAgent(reviewKey("acme/web", 1), vi.fn());
  return (
    <div>
      <button onClick={() => void agent.reviewWithAgent(detail(1, "First change"), TAG)}>review first{label}</button>
      <button onClick={() => void agent.reviewWithAgent(moved, TAG)}>review moved{label}</button>
      <button onClick={() => void agent.trustAndStart()}>trust</button>
      {agent.review && <p>needs trust</p>}
      {agent.error && <p>{agent.error}</p>}
    </div>
  );
}

/** Fix with agent for pull request 1, which has conflicts. */
function FixHarness() {
  const fixer = useReviewWithAgent(fixKey("acme/web", 1), vi.fn(), "fix");
  const pull = { ...detail(1, "First change"), mergeable: "CONFLICTING" as const, headRef: "feature/login" };
  return (
    <div>
      <button onClick={() => void fixer.reviewWithAgent(pull, TAG)}>fix first</button>
      {fixer.error && <p>{fixer.error}</p>}
    </div>
  );
}

beforeEach(() => {
  resetInvokeMock();
  localStorage.clear();
  resetSessionDefaultsForTests();
  resetReviewStoreForTests();
});

/**
 * The routes already mocked, with `read_settings` answering `settings`, so
 * the new session defaults name a plan.
 */
function wrapSettings(settings: Record<string, unknown>) {
  const routed = invokeMock.getMockImplementation()!;
  return (command: string, args?: unknown) => (command === "read_settings" ? Promise.resolve(settings) : routed(command, args));
}

describe("useReviewWithAgent", () => {
  const worktreeCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "agent_session_create_review_worktree");

  it("makes a new worktree when the pull request's head moved", async () => {
    mockInvoke({
      agent_session_create_review_worktree: { folder: untrusted.folder, branch: "review/pr-1", warnings: [], trust: untrusted },
      agent_session_worktree_trust: untrusted,
    });
    render(
      <AgentSessionsProvider active={false}>
        <Harness />
      </AgentSessionsProvider>,
    );
    fireEvent.click(screen.getByText("review first"));
    await screen.findByText("needs trust");
    fireEvent.click(screen.getByText("review moved"));
    await waitFor(() => expect(worktreeCalls()).toHaveLength(2));
    expect((worktreeCalls()[1]![1] as Record<string, unknown>).headOid).toBe("b".repeat(40));
  });

  it("runs one review of a pull request at a time, across panes", async () => {
    let release!: (value: unknown) => void;
    mockInvoke({
      agent_session_create_review_worktree: () => new Promise((resolve) => (release = resolve)),
    });
    render(
      <AgentSessionsProvider active={false}>
        <Harness />
        <Harness label=" again" />
      </AgentSessionsProvider>,
    );
    fireEvent.click(screen.getByText("review first"));
    await waitFor(() => expect(worktreeCalls()).toHaveLength(1));
    fireEvent.click(screen.getByText("review first again"));
    await act(async () => release({ folder: untrusted.folder, branch: "review/pr-1", warnings: [], trust: untrusted }));
    expect(worktreeCalls()).toHaveLength(1);
    expect(screen.getAllByText("needs trust")).toHaveLength(2);
  });

  it("waits for trust, then starts in Plan mode with the pull request it was made for", async () => {
    // The project's last pick would start a session that acts on its own.
    saveMode(TAG.key, "auto");
    mockInvoke({
      agent_session_create_review_worktree: { folder: untrusted.folder, branch: "review/pr-1", warnings: [], trust: untrusted },
      agent_session_list_agents: [agentSetup({ label: "Claude" })],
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
    expect(start.title).toBe("Review #1: First change");
    expect(start.externalRef).toBe("acme/web#1");
    const prompt = invokeMock.mock.calls.find(([cmd]) => cmd === "agent_session_prompt")![1] as { text: string };
    expect(prompt.text).toContain("Number: 1");
    expect(prompt.text).toContain("Title: First change");
    // The review's mode is not saved as the project's last pick.
    expect(savedMode(TAG.key)).toBe("auto");
  });

  it("shows the worktree as it is now after a refused trust, so the next try can work", async () => {
    const changed = untrustedFolder(untrusted.folder, "fp", { git: scannedGit("git-2") });
    mockInvoke({
      agent_session_create_review_worktree: { folder: untrusted.folder, branch: "review/pr-1", warnings: [], trust: untrusted },
      agent_session_worktree_trust: changed,
      agent_session_trust_worktree: () => Promise.reject("The repository's git settings or hooks changed."),
    });
    render(
      <AgentSessionsProvider active={false}>
        <Harness />
      </AgentSessionsProvider>,
    );
    fireEvent.click(screen.getByText("review first"));
    await screen.findByText("needs trust");
    fireEvent.click(screen.getByText("trust"));
    await screen.findByText(/git settings or hooks changed/);
    fireEvent.click(screen.getByText("trust"));
    const shown = () =>
      invokeMock.mock.calls.filter(([cmd]) => cmd === "agent_session_trust_worktree").map(([, args]) => (args as Record<string, unknown>).shown);
    await waitFor(() => expect(shown()).toHaveLength(2));
    expect(shown()).toEqual([
      { fingerprint: "fp", git: { state: "noRepository" } },
      { fingerprint: "fp", git: { state: "scanned", fingerprint: "git-2" } },
    ]);
  });

  /** Route a trusted review worktree and a session start, with `agents`. */
  function mockTrustedReview(agents: unknown[]) {
    mockInvoke({
      agent_session_create_review_worktree: {
        folder: untrusted.folder,
        branch: "review/pr-1",
        warnings: [],
        trust: { ...untrusted, trusted: true },
      },
      agent_session_list_agents: agents,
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
  }

  it("starts with the first agent turned on when the default is off", async () => {
    mockTrustedReview([
      agentSetup({ agent: "claude", label: "Claude", enabled: false }),
      agentSetup({ agent: "codex", label: "Codex" }),
    ]);
    fireEvent.click(screen.getByText("review first"));
    await waitFor(() => expect(invokeMock.mock.calls.some(([cmd]) => cmd === "agent_session_start")).toBe(true));
    const start = invokeMock.mock.calls.find(([cmd]) => cmd === "agent_session_start")![1] as Record<string, unknown>;
    expect(start.agent).toBe("codex");
  });

  it("refuses when every agent is turned off", async () => {
    mockTrustedReview([agentSetup({ enabled: false }), agentSetup({ agent: "codex", label: "Codex", enabled: false })]);
    fireEvent.click(screen.getByText("review first"));
    expect(await screen.findByText(/Every coding agent is turned off/)).toBeTruthy();
    expect(invokeMock.mock.calls.some(([cmd]) => cmd === "agent_session_start")).toBe(false);
  });

  it("starts on the plan the new session defaults name", async () => {
    const defaults = { agent_session_defaults: { agent: "claude", plan: "0123456789abcdef0123456789abcdef" } };
    mockTrustedReview([agentSetup({ label: "Claude" }), agentSetup({ label: "Claude", plan: "0123456789abcdef0123456789abcdef", planLabel: "Work" })]);
    invokeMock.mockImplementation(wrapSettings(defaults));
    await act(() => loadSessionDefaults());
    fireEvent.click(screen.getByText("review first"));
    await waitFor(() => expect(invokeMock.mock.calls.some(([cmd]) => cmd === "agent_session_start")).toBe(true));
    const start = invokeMock.mock.calls.find(([cmd]) => cmd === "agent_session_start")![1] as Record<string, unknown>;
    expect(start.plan).toBe("0123456789abcdef0123456789abcdef");
    expect(invokeMock.mock.calls.some(([cmd, args]) => cmd === "agent_session_models" && (args as Record<string, unknown>).plan === "0123456789abcdef0123456789abcdef")).toBe(true);
  });

  it("starts on the Default plan when the default plan was removed", async () => {
    const defaults = { agent_session_defaults: { agent: "claude", plan: "0123456789abcdef0123456789abcdef" } };
    mockTrustedReview([agentSetup({ label: "Claude" })]);
    invokeMock.mockImplementation(wrapSettings(defaults));
    await act(() => loadSessionDefaults());
    fireEvent.click(screen.getByText("review first"));
    await waitFor(() => expect(invokeMock.mock.calls.some(([cmd]) => cmd === "agent_session_start")).toBe(true));
    const start = invokeMock.mock.calls.find(([cmd]) => cmd === "agent_session_start")![1] as Record<string, unknown>;
    expect(start.plan).toBeNull();
  });
});

describe("Fix with agent", () => {
  it("makes a fix worktree and starts a session that may change files, with the fix prompt", async () => {
    saveMode(TAG.key, "plan");
    mockInvoke({
      agent_session_create_review_worktree: {
        folder: "/w/fix-pr-1",
        branch: "fix/pr-1",
        warnings: [],
        trust: { ...untrusted, folder: "/w/fix-pr-1", trusted: true },
      },
      agent_session_list_agents: [agentSetup({ label: "Claude" })],
      agent_session_models: [],
      agent_session_start: "session-1",
      agent_session_prompt: "sent",
      agent_session_list: [],
      agent_session_transcript: [],
    });
    render(
      <AgentSessionsProvider active={false}>
        <FixHarness />
      </AgentSessionsProvider>,
    );
    fireEvent.click(screen.getByText("fix first"));
    await waitFor(() => expect(invokeMock.mock.calls.some(([cmd]) => cmd === "agent_session_prompt")).toBe(true));

    const made = invokeMock.mock.calls.find(([cmd]) => cmd === "agent_session_create_review_worktree")![1] as Record<string, unknown>;
    expect(made.purpose).toBe("fix");
    const start = invokeMock.mock.calls.find(([cmd]) => cmd === "agent_session_start")![1] as Record<string, unknown>;
    // A Plan last pick gives way to Ask: Plan cannot resolve conflicts.
    expect(start.permissionMode).toBe("ask");
    expect(start.worktree).toEqual({ folder: "/w/fix-pr-1", branch: "fix/pr-1" });
    expect(start.title).toBe("Fix conflicts #1: First change");
    expect(start.externalRef).toBe("acme/web#1");
    const prompt = invokeMock.mock.calls.find(([cmd]) => cmd === "agent_session_prompt")![1] as { text: string };
    expect(prompt.text).toContain("git merge refs/automatic/fix/pr-1/base");
    expect(prompt.text).toContain("git push origin HEAD:refs/heads/feature/login");
  });

  it("starts a fix only in a mode that asks before running commands", () => {
    expect(fixMode("plan")).toBe("ask");
    expect(fixMode("allowAll")).toBe("ask");
    expect(fixMode("auto")).toBe("ask");
    expect(fixMode("ask")).toBe("ask");
    expect(fixMode("acceptEdits")).toBe("acceptEdits");
  });
});
