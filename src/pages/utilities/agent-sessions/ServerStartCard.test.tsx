/** A dev server the agent asks to start: only the card's button starts it. */
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import ServerStartCard from "./ServerStartCard";
import { applyEvent, EMPTY_SESSION, type ServerStartRequest, type SessionEvent } from "../../../lib/agentSessions";

const request: ServerStartRequest = {
  requestId: "d1",
  serverId: "web-id",
  name: "web",
  command: "npm run dev",
  checkout: "session",
  folder: "/work/shop/.automatic/worktrees/one",
  reason: "To check the page",
};

let nextId = 0;

/** Shows a card for a request of its own, since answers are kept by request id. */
function showCard(answer: () => unknown = () => null) {
  nextId += 1;
  const calls: unknown[] = [];
  mockInvoke({ agent_session_answer_server_start: (args: unknown) => (calls.push(args), answer()) });
  const shown = { ...request, requestId: `server-${nextId}` };
  render(<ServerStartCard sessionId="s1" request={shown} />);
  return { calls, shown };
}

const press = (name: string) => act(async () => void fireEvent.click(screen.getByRole("button", { name })));

afterEach(resetInvokeMock);

describe("ServerStartCard", () => {
  it("shows what will run and where, and sends back what it showed", async () => {
    const { calls, shown } = showCard();
    for (const text of ["npm run dev", "This session's code", request.folder]) expect(screen.getByText(text)).toBeInTheDocument();
    expect(screen.getByText("The agent says:").parentElement).toHaveTextContent("To check the page");
    await press("Start server");
    expect(calls).toEqual([{ sessionId: "s1", shown, approve: true }]);
  });

  it("can be declined", async () => {
    const { calls, shown } = showCard();
    await press("Not now");
    expect(calls).toEqual([{ sessionId: "s1", shown, approve: false }]);
  });

  it("shows why a start failed and can be tried again", async () => {
    showCard(() => {
      throw new Error("Port 3000 is already in use");
    });
    await press("Start server");
    expect(screen.getByRole("alert")).toHaveTextContent("Port 3000 is already in use");
    expect(screen.getByRole("button", { name: "Start server" })).toBeEnabled();
  });
});

describe("a server start in a transcript", () => {
  const other = { ...request, requestId: "d2", name: "api" };
  const asked: SessionEvent[] = [request, other].map((r) => ({ type: "serverStartRequested", request: r }));
  const replay = (events: SessionEvent[]) => events.reduce(applyEvent, EMPTY_SESSION);

  it.each([
    [true, "You started the dev server web."],
    [false, "You declined to start the dev server web."],
  ])("closes only the answered request (started: %s)", (started, text) => {
    const view = replay([...asked, { type: "exited", code: 0 }, { type: "serverStartClosed", requestId: "d1", serverId: "web-id", name: "web", started }]);
    expect(view.serverStarts).toEqual([other]);
    expect(view.entries[view.entries.length - 1]).toEqual({ kind: "notice", topic: "server", text });
  });
});
