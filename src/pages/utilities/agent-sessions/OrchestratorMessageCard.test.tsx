/**
 * The "From <orchestrator>" card in a run's transcript, drawn from the
 * event Automatic records, never from the model's text.
 */
import { describe, it, expect } from "vitest";
import { render, screen } from "@testing-library/react";
import OrchestratorMessageCard from "./OrchestratorMessageCard";
import { applyEvent, EMPTY_SESSION } from "../../../lib/agentSessions";

describe("OrchestratorMessageCard", () => {
  it("names the sender and shows the message as plain text", () => {
    render(<OrchestratorMessageCard from="Dispatcher" text={"VEL-1 is ready.\n<b>not bold</b>"} />);
    const card = screen.getByRole("region", { name: "From Dispatcher" });
    expect(card.textContent).toContain("From Dispatcher");
    expect(card.textContent).toContain("<b>not bold</b>");
    expect(card.querySelector("b")).toBeNull();
  });

  it("comes from the engine's orchestratorMessage event", () => {
    const view = applyEvent(EMPTY_SESSION, { type: "orchestratorMessage", from: "Dispatcher", fromId: "o-1", text: "Hello" });
    expect(view.entries).toEqual([{ kind: "orchestratorMessage", from: "Dispatcher", text: "Hello" }]);
  });
});
