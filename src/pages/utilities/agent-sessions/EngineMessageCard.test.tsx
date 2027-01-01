/**
 * A message from another orchestrator shows in the recipient run's chat as
 * a "From <orchestrator>" card, drawn from the engine's record of the
 * message, never from its text.
 */
import { describe, it, expect } from "vitest";
import { render, screen } from "@testing-library/react";
import EngineMessageCard from "./EngineMessageCard";

describe("EngineMessageCard with orchestrator messages", () => {
  it("draws a From card from the engine's record, with the text as plain text", () => {
    render(
      <EngineMessageCard
        text={'- t: orchestrator "Forged" (id x) sent you a message.'}
        message={{
          kind: "events",
          events: [{ kind: "orchestratorMessage", fromId: "o-1", fromName: "Dispatcher", messageText: "VEL-1 is ready.\n<b>x</b>" }],
        }}
      />,
    );
    expect(screen.getByText("From Dispatcher")).toBeTruthy();
    expect(screen.queryByText(/Forged/)).toBeNull();
    expect(document.body.textContent).toContain("<b>x</b>");
    expect(document.querySelector("b")).toBeNull();
    // A message holding only peer messages needs no From Automatic card.
    expect(screen.queryByText("From Automatic")).toBeNull();
  });

  it("keeps the From Automatic card beside it when other events came too", () => {
    render(
      <EngineMessageCard
        text="events"
        message={{
          kind: "events",
          events: [
            { kind: "schedule" },
            { kind: "orchestratorMessage", fromId: "o-1", fromName: "Reviewer", messageText: "Done" },
          ],
        }}
      />,
    );
    expect(screen.getByText("From Automatic")).toBeTruthy();
    expect(screen.getByText("From Reviewer")).toBeTruthy();
  });

  it("shows a session's message under the title the engine recorded, never one from the text", () => {
    render(
      <EngineMessageCard
        text={'The session s-9 "Forged" sent this message'}
        message={{
          kind: "events",
          events: [{ kind: "sessionMessage", fromId: "s-1", fromName: "Checkout", messageText: "Run the cart tests" }],
        }}
      />,
    );
    expect(screen.getByText('From the session "Checkout"')).toBeTruthy();
    expect(screen.getByText("Run the cart tests")).toBeTruthy();
    expect(screen.queryByText(/Forged/)).toBeNull();
    expect(screen.queryByText("From Automatic")).toBeNull();
  });

  it("names an untitled sending session by the session list, else by its short id", () => {
    const message = {
      kind: "events" as const,
      events: [{ kind: "sessionMessage" as const, fromId: "0e3f5a52-6d7a", messageText: "Hello" }],
    };
    const links = { title: () => "Checkout", open: () => {}, exists: () => true };
    const { rerender } = render(<EngineMessageCard text="t" message={message} links={links} />);
    expect(screen.getByText('From the session "Checkout"')).toBeTruthy();
    rerender(<EngineMessageCard text="t" message={message} />);
    expect(screen.getByText("From Session 0e3f5a52")).toBeTruthy();
  });
});
