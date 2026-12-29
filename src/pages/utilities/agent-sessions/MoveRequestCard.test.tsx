/**
 * A move the agent proposes: only the card's button moves the session, and
 * only between turns.
 */
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import MoveRequestCard from "./MoveRequestCard";
import { applyEvent, EMPTY_SESSION, type MoveRequest, type SessionEvent } from "../../../lib/agentSessions";

const request: MoveRequest = {
  requestId: "m1",
  project: "site-key",
  projectName: "Site",
  folder: "/work/site",
  reason: "The task is about the site",
};

let nextId = 0;

/** Shows a card for a request of its own, since answers are kept by request id. */
function showCard(working: boolean, answer: () => unknown = () => null) {
  nextId += 1;
  const calls: unknown[] = [];
  mockInvoke({ agent_session_answer_move: (args: unknown) => (calls.push(args), answer()) });
  const shown = { ...request, requestId: `card-${nextId}` };
  render(<MoveRequestCard sessionId="s1" request={shown} mode="allowAll" working={working} />);
  return { calls, shown };
}

const replay = (events: SessionEvent[]) => events.reduce(applyEvent, EMPTY_SESSION);

afterEach(resetInvokeMock);

describe("MoveRequestCard", () => {
  it("shows where the session would go, and sends back what it showed", async () => {
    const { calls, shown } = showCard(false);
    for (const text of ["Site", "/work/site", "Allow all"]) expect(screen.getByText(text)).toBeInTheDocument();
    expect(screen.getByText("The agent says:").parentElement).toHaveTextContent("The task is about the site");
    await act(async () => void fireEvent.click(screen.getByRole("button", { name: "Move session" })));
    expect(calls).toEqual([{ sessionId: "s1", shown, approve: true }]);
  });

  it("can only be declined while the agent works", async () => {
    const { calls, shown } = showCard(true);
    expect(screen.getByRole("button", { name: "Move session" })).toBeDisabled();
    expect(screen.getByRole("status")).toHaveTextContent("when the agent finishes its turn");
    await act(async () => void fireEvent.click(screen.getByRole("button", { name: "Not now" })));
    expect(calls).toEqual([{ sessionId: "s1", shown, approve: false }]);
  });

  it("shows why a move was refused and can be tried again", async () => {
    showCard(false, () => {
      throw new Error("Trust the folder first");
    });
    await act(async () => void fireEvent.click(screen.getByRole("button", { name: "Move session" })));
    expect(screen.getByRole("alert")).toHaveTextContent("Trust the folder first");
    expect(screen.getByRole("button", { name: "Move session" })).toBeEnabled();
  });
});

describe("a proposed move in a transcript", () => {
  const asked: SessionEvent = { type: "moveRequested", request };

  it("stays open past the turn and the session's end", () => {
    const view = replay([asked, { type: "turnEnded", stop: "completed", message: null }, { type: "exited", code: 0 }]);
    expect(view.moveRequest).toEqual(request);
  });

  it("closes when the session moves, also by hand", () => {
    const view = replay([asked, { type: "projectMoved", project: "docs-key", projectName: "Docs", folder: "/work/docs" }]);
    expect(view.moveRequest).toBeNull();
  });

  it("closes with a line when declined", () => {
    const view = replay([asked, { type: "moveDeclined", requestId: "m1", project: "site-key", projectName: "Site" }]);
    expect(view.moveRequest).toBeNull();
    expect(view.entries).toEqual([{ kind: "notice", topic: "project", text: "You declined to move this session to Site." }]);
  });
});
