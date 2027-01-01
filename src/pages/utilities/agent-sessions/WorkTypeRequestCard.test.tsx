/** A change of work type the agent asks for: only the card's button changes it. */
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import WorkTypeRequestCard from "./WorkTypeRequestCard";
import { applyEvent, EMPTY_SESSION, PROMPT_PENDING_NOTICE, type SessionEvent, type WorkTypeRequest } from "../../../lib/agentSessions";

const request: WorkTypeRequest = {
  requestId: "w1",
  workType: "bug-fix",
  name: "Bug fix",
  summary: "Find the cause first",
  current: "Explore",
  reason: "The question became a bug",
};

let nextId = 0;

/** Shows a card for a request of its own, since answers are kept by request id. */
function showCard(blocked: string | null, answer: () => unknown = () => "sent") {
  nextId += 1;
  const calls: unknown[] = [];
  mockInvoke({ agent_session_answer_work_type: (args: unknown) => (calls.push(args), answer()) });
  const shown = { ...request, requestId: `work-type-${nextId}` };
  render(<WorkTypeRequestCard sessionId="s1" request={shown} blocked={blocked} />);
  return { calls, shown };
}

const press = (name: string) => act(async () => void fireEvent.click(screen.getByRole("button", { name })));
const replay = (events: SessionEvent[]) => events.reduce(applyEvent, EMPTY_SESSION);

afterEach(resetInvokeMock);

describe("WorkTypeRequestCard", () => {
  it("shows both types and the reason, and sends back what it showed", async () => {
    const { calls, shown } = showCard(null);
    for (const text of ["Explore", "Bug fix", "Find the cause first"]) expect(screen.getByText(text)).toBeInTheDocument();
    expect(screen.getByText("The agent says:").parentElement).toHaveTextContent("The question became a bug");
    await press("Change work type");
    expect(calls).toEqual([{ sessionId: "s1", shown, approve: true }]);
  });

  it("can only be declined while a change is blocked", async () => {
    const { calls, shown } = showCard("The session is paused.", () => null);
    expect(screen.getByRole("button", { name: "Change work type" })).toBeDisabled();
    expect(screen.getByRole("status")).toHaveTextContent("The session is paused.");
    await press("Not now");
    expect(calls).toEqual([{ sessionId: "s1", shown, approve: false }]);
  });

  it("shows why a change was refused and can be tried again", async () => {
    showCard(null, () => {
      throw new Error("The work types changed");
    });
    await press("Change work type");
    expect(screen.getByRole("alert")).toHaveTextContent("The work types changed");
    expect(screen.getByRole("button", { name: "Change work type" })).toBeEnabled();
  });

  it("says when the agent has not taken the change yet", async () => {
    showCard(null, () => "pending");
    await press("Change work type");
    expect(screen.getByRole("alert")).toHaveTextContent(PROMPT_PENDING_NOTICE);
    for (const name of ["Change work type", "Not now"]) expect(screen.getByRole("button", { name })).toBeDisabled();
  });
});

describe("a work type request in a transcript", () => {
  const asked: SessionEvent = { type: "workTypeRequested", request };

  it("stays open past the turn, the user's messages and the session's end", () => {
    const view = replay([
      asked,
      { type: "turnEnded", stop: "completed", message: null },
      { type: "userPrompt", text: "Go on" },
      { type: "exited", code: 0 },
    ]);
    expect(view.workTypeRequest).toEqual(request);
  });

  it("closes when the type switches, also by hand", () => {
    const view = replay([asked, { type: "userPrompt", text: "New type", origin: { kind: "workType", chosen: { name: "Docs" } } }]);
    expect(view.workTypeRequest).toBeNull();
  });

  it("closes with a line when declined", () => {
    const view = replay([asked, { type: "workTypeDeclined", requestId: "w1", workType: "bug-fix", name: "Bug fix" }]);
    expect(view.workTypeRequest).toBeNull();
    expect(view.entries).toEqual([{ kind: "notice", topic: "workType", text: "You declined to change the work type to Bug fix." }]);
  });
});
