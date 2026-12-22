/**
 * A session an agent asks the user to start: the card shows all that will
 * run, and only its button starts it.
 */
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import NoticeLine from "./NoticeLine";
import type { EngineLinks } from "./EngineMessageCard";
import SessionRequestCard from "./SessionRequestCard";
import { answerSessionRequest, applyEvent, EMPTY_SESSION, type PendingSessionRequest, type SessionEvent, type SessionRequest } from "../../../lib/agentSessions";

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
  modelUnchecked: false,
  permissionMode: "acceptEdits",
  worktree: true,
  repository: null,
  title: "Fix the cart",
  prompt: "Fix the flaky cart test.\nRun npm test.",
  reason: "It is unrelated to this work",
};

let nextId = 0;

/** Shows a card for a request of its own, since answers are kept by request id. */
function showCard(
  changes: Partial<SessionRequest> = {},
  state: Partial<Omit<PendingSessionRequest, "request">> = {},
  onAnswer = vi.fn(() => Promise.resolve()),
  links?: EngineLinks,
) {
  nextId += 1;
  const pending = { request: { ...request, requestId: `card-${nextId}`, ...changes }, starting: false, error: null, ...state };
  const card = <SessionRequestCard pending={pending} links={links} onAnswer={onAnswer} />;
  return { onAnswer, card, ...render(card) };
}

const replay = (events: SessionEvent[]) => events.reduce(applyEvent, EMPTY_SESSION);

beforeEach(() => mockInvoke({ agent_session_models: [] }));
afterEach(() => {
  resetInvokeMock();
  vi.restoreAllMocks();
});

describe("SessionRequestCard", () => {
  it("shows every value the session will run with, and the whole brief", () => {
    showCard();
    for (const text of ["Shop", "/work/shop", "Claude · Work", "opus", "High", "Accept edits", "A new worktree"]) {
      expect(screen.getByText(text)).toBeInTheDocument();
    }
    expect(screen.getByText(/Fix the flaky cart test/)).toHaveTextContent("Fix the flaky cart test. Run npm test.");
    expect(screen.getByText("The agent says:").parentElement).toHaveTextContent("It is unrelated to this work");
    // Menlo draws a box for a character no font has, where others draw nothing.
    expect(screen.getByText(/Fix the flaky cart test/).style.fontFamily).toMatch(/^Menlo/);
    expect(screen.queryByText(/was not checked/)).not.toBeInTheDocument();
    expect(screen.queryByText(/out of view/)).not.toBeInTheDocument();
  });

  it("marks the title as the agent's words", () => {
    showCard({ title: "Security update" });
    expect(screen.getByText("Title from the agent").nextElementSibling).toHaveTextContent('"Security update"');
    expect(screen.queryByText("Security update")).not.toBeInTheDocument();
  });

  it("says so when it works in the project folder, or in one of its repositories", () => {
    showCard({ worktree: false, model: null, effort: null });
    expect(screen.getByText("The project folder")).toBeInTheDocument();
    expect(screen.getAllByText("Default")).toHaveLength(2);
    showCard({ repository: "api" });
    expect(screen.getByText("A new worktree of api")).toBeInTheDocument();
  });

  it("says when the model was not checked", () => {
    showCard({ modelUnchecked: true });
    expect(screen.getByText(/The model was not checked/)).toBeInTheDocument();
  });

  it("says when part of the brief is out of view, and shows all of it", () => {
    vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockReturnValue(900);
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(256);
    showCard({ prompt: Array.from({ length: 80 }, (_, i) => `Step ${i}`).join("\n") });
    expect(screen.getByText(/Part of this message is out of view \(80 lines/)).toBeInTheDocument();
    expect(screen.getByText(/Step 79/).className).toContain("max-h-64");
    fireEvent.click(screen.getByRole("button", { name: "Show all" }));
    expect(screen.getByText(/Step 79/).className).not.toContain("max-h-64");
    expect(screen.queryByText(/out of view/)).not.toBeInTheDocument();
  });

  it("sends one answer, and still shows it after the card mounts again", async () => {
    let finish = () => {};
    const { onAnswer, card, unmount } = showCard({}, {}, vi.fn(() => new Promise<void>((resolve) => (finish = resolve))));
    expect(onAnswer).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Start session" }));
    // The user opens another chat and comes back.
    unmount();
    render(card);
    expect(screen.getByRole("button", { name: "Starting" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Not now" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Starting" }));
    expect(onAnswer.mock.calls).toEqual([["start"]]);
    await act(async () => finish());
    expect(screen.getByRole("button", { name: "Start session" })).toBeEnabled();
  });

  it("declines", async () => {
    const { onAnswer } = showCard();
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Not now" })));
    expect(onAnswer).toHaveBeenCalledWith("decline");
  });

  it("shows why a start failed and can be tried again", async () => {
    showCard({}, {}, vi.fn(() => Promise.reject("The folder is not trusted")));
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Start session" })));
    expect(screen.getByRole("alert")).toHaveTextContent("The folder is not trusted");
    expect(screen.getByRole("button", { name: "Start session" })).toBeEnabled();
  });

  it("shows a failure the transcript holds, as after a restart", () => {
    showCard({}, { error: "The CLI is turned off" });
    expect(screen.getByRole("alert")).toHaveTextContent("The CLI is turned off");
  });

  it("shows a newer error from the transcript instead of a refused click's", async () => {
    const { card, rerender } = showCard({}, { starting: true }, vi.fn(() => Promise.reject("This request is being answered already")));
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Check again" })));
    expect(screen.getByRole("alert")).toHaveTextContent("being answered already");
    const failed = { ...card.props.pending, starting: false, error: 'Claude Code reported: "Not signed in"' };
    rerender(<SessionRequestCard pending={failed} onAnswer={vi.fn(() => Promise.resolve())} />);
    expect(screen.getByRole("alert")).toHaveTextContent('Claude Code reported: "Not signed in"');
  });

  it("does not claim a start the CLI has not confirmed", async () => {
    const open = vi.fn();
    const { onAnswer } = showCard({}, { starting: true }, undefined, { title: () => null, open, exists: () => true });
    expect(screen.getByRole("status")).toHaveTextContent("Claude has not answered yet");
    fireEvent.click(screen.getByRole("button", { name: "Open session" }));
    expect(open).toHaveBeenCalledWith(`card-${nextId}`);
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Check again" })));
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "End it" })));
    expect(onAnswer.mock.calls).toEqual([["check"], ["decline"]]);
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
    expect(view.sessionRequests).toEqual([{ request, starting: false, error: "No" }]);
    const starting = applyEvent(view, { type: "sessionRequestStarting", requestId: "r1" });
    expect(starting.sessionRequests).toEqual([{ request, starting: true, error: null }]);
  });

  it("close with a notice that opens the new session", () => {
    const view = replay([asked, { type: "sessionRequestClosed", requestId: "r1", title: request.title, outcome: { kind: "started", sessionId: "r1" } }]);
    expect(view.sessionRequests).toEqual([]);
    const notice = view.entries[0];
    if (notice?.kind !== "notice") throw new Error("expected a notice");
    const open = vi.fn();
    const { rerender } = render(<NoticeLine entry={notice} links={{ title: () => null, open, exists: () => true }} />);
    expect(screen.getByRole("note")).toHaveTextContent('Session startedThe agent named it "Fix the cart".');
    fireEvent.click(screen.getByRole("button", { name: "Open session" }));
    expect(open).toHaveBeenCalledWith("r1");
    // The user deleted the session.
    rerender(<NoticeLine entry={notice} links={{ title: () => null, open, exists: () => false }} />);
    expect(screen.queryByRole("button", { name: "Open session" })).not.toBeInTheDocument();
  });

  it("close with why the session was kept, and open it", () => {
    const outcome = { kind: "kept" as const, sessionId: "r1", note: "You ended it. Automatic kept the session." };
    const notice = replay([asked, { type: "sessionRequestClosed", requestId: "r1", title: request.title, outcome }]).entries[0];
    if (notice?.kind !== "notice") throw new Error("expected a notice");
    const open = vi.fn();
    render(<NoticeLine entry={notice} links={{ title: () => null, open, exists: () => true }} />);
    expect(screen.getByRole("note")).toHaveTextContent('Session keptThe agent named it "Fix the cart". You ended it. Automatic kept the session.');
    fireEvent.click(screen.getByRole("button", { name: "Open session" }));
    expect(open).toHaveBeenCalledWith("r1");
  });

  it("close with a line when declined", () => {
    const view = replay([asked, { type: "sessionRequestClosed", requestId: "r1", title: request.title, outcome: { kind: "declined" } }]);
    expect(view.sessionRequests).toEqual([]);
    expect(view.entries).toEqual([{ kind: "notice", topic: "sessionDeclined", text: 'You declined to start the session the agent named "Fix the cart".' }]);
  });

  it("send back the request as the card showed it", async () => {
    const calls: unknown[] = [];
    mockInvoke({ agent_session_answer_request: (args: unknown) => (calls.push(args), "r1") });
    await answerSessionRequest("s1", request, "start");
    expect(calls).toEqual([{ sessionId: "s1", shown: request, answer: "start" }]);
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
