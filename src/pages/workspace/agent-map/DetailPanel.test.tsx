import { describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { buildMapModel } from "../../../lib/agentMap";
import { runningSubagentsOf, NO_LIVE_SUBAGENTS } from "../../../lib/useRunningSubagents";
import { NOW, orchestratorFixture, sessionFixture } from "../../../test/agentMapFixtures";
import DetailPanel from "./DetailPanel";

const orch = orchestratorFixture("o", ["app"], {
  name: "Dispatcher",
  needsYou: 1,
  approvals: [{ key: "k", summary: "Run the check command for VEL-702?", detail: "In its worktree", sessionId: "w", since: "", updatedAt: "" }],
});
const sessions = [
    sessionFixture("w", "app", { externalRef: "VEL-702", title: "Chat box keeps the last draft", orchestratorId: "o", runningSubagents: ["a", "b"] }, 1),
    sessionFixture("r", "app", { externalRef: "VEL-702", agent: "codex", orchestratorId: "o", reviews: "w" }, 2),
    sessionFixture("mine", "app", { title: "My own question" }, 3),
];
const model = buildMapModel({
  sessions,
  orchestrators: [orch],
  projects: [{ key: "app", name: "automatic-app", group: null }],
  groups: [],
  runningSubagents: runningSubagentsOf(sessions, NO_LIVE_SUBAGENTS),
  now: NOW,
});

function renderPanel(selected: string) {
  return render(<DetailPanel model={model} selected={selected} onClose={() => {}} onOpenSession={vi.fn()} onOpenOrchestrator={vi.fn()} />);
}

describe("DetailPanel", () => {
  it("shows the orchestrator item that names the session, its subagents and its reviewer", () => {
    renderPanel("session:w");
    const panel = screen.getByRole("region", { name: "Session details" });
    expect(panel).toHaveTextContent("Waiting on you, from Dispatcher");
    expect(panel).toHaveTextContent("Run the check command for VEL-702?");
    expect(panel).toHaveTextContent("In its worktree");
    expect(panel).toHaveTextContent("2 running");
    expect(panel).toHaveTextContent("Reviewer · Codex");
  });

  it("links a reviewer to its author and shows no stage for it", () => {
    renderPanel("session:r");
    const panel = screen.getByRole("region", { name: "Session details" });
    expect(within(panel).getByRole("heading", { level: 2 })).toHaveTextContent("VEL-702 Review");
    expect(panel).toHaveTextContent("Author · VEL-702 Chat box keeps the last draft");
    expect(within(panel).queryByRole("list", { name: "Stage" })).toBeNull();
  });

  it("says the user started a session no orchestrator started", () => {
    renderPanel("session:mine");
    expect(screen.getByRole("region", { name: "Session details" })).toHaveTextContent("started by you");
  });

  it("counts an orchestrator's workers by stage", () => {
    renderPanel("orch:o");
    const panel = screen.getByRole("region", { name: "Orchestrator details" });
    expect(panel).toHaveTextContent("Workers · 2");
    expect(panel).toHaveTextContent("2 working");
    expect(panel).toHaveTextContent("Waiting on you · 1");
  });

  it("shows nothing for a node it does not know", () => {
    const { container } = renderPanel("session:gone");
    expect(container).toBeEmptyDOMElement();
  });
});
