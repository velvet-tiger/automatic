/**
 * A session an agent asks the user to start: the card shows all that will
 * run, and only its button starts it.
 */
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import NoticeLine from "./NoticeLine";
import SessionRequestCard from "./SessionRequestCard";
import { applyEvent, EMPTY_SESSION, type PendingSessionRequest, type SessionEvent, type SessionRequest } from "../../../lib/agentSessions";

const request: SessionRequest = {
  requestId: "r1",
  project: "shop-key",
  projectName: "Shop",
  folder: "/work/shop",
  agent: "claude",
  plan: "work",
  planLabel: "Work",
  model: "opus",
  effort: "high",
  permissionMode: "acceptEdits",
  worktree: true,
  repository: null,
  title: "Fix the cart",
  prompt: "Fix the flaky cart test.\nRun npm test.",
  reason: "It is unrelated to this work",
};

function showCard(changes: Partial<PendingSessionRequest> = {}, onAnswer = vi.fn(() => Promise.resolve())) {
  render(<SessionRequestCard request={{ ...request, error: null, ...changes }} onAnswer={onAnswer} />);
  return onAnswer;
}

const replay = (events: SessionEvent[]) => events.reduce(applyEvent, EMPTY_SESSION);

beforeEach(() => mockInvoke({ agent_session_models: [] }));
afterEach(() => resetInvokeMock());

describe("SessionRequestCard", () => {
  it("shows every value the session will run with, and the whole brief", () => {
    showCard();
    for (const text of ["Shop", "/work/shop", "Claude · Work", "opus", "High", "Accept edits", "A new worktree", "Fix the cart"]) {
      expect(screen.getByText(text)).toBeInTheDocument();
    }
    expect(screen.getByText(/Fix the flaky cart test/)).toHaveTextContent("Fix the flaky cart test. Run npm test.");
    expect(screen.getByText("The agent says:").parentElement).toHaveTextContent("It is unrelated to this work");
  });

  it("says so when it works in the project folder, or in one of its repositories", () => {
    showCard({ worktree: false, model: null, effort: null });
    expect(screen.getByText("The project folder")).toBeInTheDocument();
    expect(screen.getAllByText("Default")).toHaveLength(2);
    showCard({ repository: "api" });
    expect(screen.getByText("A new worktree of api")).toBeInTheDocument();
  });

  it("sends one answer, and takes no second one meanwhile", async () => {
    let finish = () => {};
    const onAnswer = showCard({}, vi.fn(() => new Promise<void>((resolve) => (finish = resolve))));
    expect(onAnswer).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Start session" }));
    expect(screen.getByRole("button", { name: "Starting" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Not now" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Starting" }));
    expect(onAnswer.mock.calls).toEqual([[true]]);
    await act(async () => finish());
  });

  it("declines", async () => {
    const onAnswer = showCard();
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Not now" })));
    expect(onAnswer).toHaveBeenCalledWith(false);
  });

  it("shows why a start failed and can be tried again", async () => {
    showCard({}, vi.fn(() => Promise.reject("The folder is not trusted")));
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Start session" })));
    expect(screen.getByRole("alert")).toHaveTextContent("The folder is not trusted");
    expect(screen.getByRole("button", { name: "Start session" })).toBeEnabled();
  });

  it("shows a failure the transcript holds, as after a restart", () => {
    showCard({ error: "The CLI is turned off" });
    expect(screen.getByRole("alert")).toHaveTextContent("The CLI is turned off");
  });
});

describe("session requests in a transcript", () => {
  const asked: SessionEvent = { type: "sessionRequested", request };

  it("stay open past the turn, the session's end and a restart", () => {
    const view = replay([
      asked,
      { type: "turnEnded", stop: "completed", message: null },
      { type: "exited", code: 0 },
      { type: "resumedAfterRestart" },
      { type: "sessionRequestFailed", requestId: "r1", error: "No" },
    ]);
    expect(view.sessionRequests).toEqual([{ ...request, error: "No" }]);
  });

  it("close with a notice that opens the new session", () => {
    const view = replay([asked, { type: "sessionRequestClosed", requestId: "r1", title: request.title, outcome: { kind: "started", sessionId: "r1" } }]);
    expect(view.sessionRequests).toEqual([]);
    const notice = view.entries[0];
    if (notice?.kind !== "notice") throw new Error("expected a notice");
    const open = vi.fn();
    render(<NoticeLine entry={notice} links={{ title: () => null, open }} />);
    expect(screen.getByRole("note")).toHaveTextContent("Session startedFix the cart");
    fireEvent.click(screen.getByRole("button", { name: "Open session" }));
    expect(open).toHaveBeenCalledWith("r1");
  });

  it("close with a line when declined", () => {
    const view = replay([asked, { type: "sessionRequestClosed", requestId: "r1", title: request.title, outcome: { kind: "declined" } }]);
    expect(view.sessionRequests).toEqual([]);
    expect(view.entries).toEqual([{ kind: "notice", topic: "sessionDeclined", text: 'You declined to start the session "Fix the cart".' }]);
  });

  it("show the new session's first message as from the session that asked, not the user", () => {
    const prompt = (title: string | null): SessionEvent => ({
      type: "userPrompt",
      text: "Fix it",
      origin: { kind: "session", sessionId: "s0", title },
    });
    expect(replay([prompt("Checkout")]).entries).toEqual([{ kind: "orchestrator", text: "Fix it", name: 'the session "Checkout"' }]);
    expect(replay([prompt(null)]).entries).toEqual([{ kind: "orchestrator", text: "Fix it", name: "another session" }]);
  });
});
