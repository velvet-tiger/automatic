import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { buildMapModel, CLUSTER_AT, DENSE_AT, type MapProject } from "../../../lib/agentMap";
import type { SessionSummary } from "../../../lib/agentSessions";
import type { OrchestratorSummary } from "../../../lib/orchestrators";
import { runningSubagentsOf, NO_LIVE_SUBAGENTS } from "../../../lib/useRunningSubagents";
import { NOW, orchestratorFixture, sessionFixture } from "../../../test/agentMapFixtures";
import AgentMapView from "./AgentMapView";

const PROJECTS: MapProject[] = [
  { key: "app", name: "automatic-app", group: "Automatic" },
  { key: "cli", name: "automatic-cli", group: "Automatic" },
];

function model(sessions: SessionSummary[], orchestrators: OrchestratorSummary[] = []) {
  return buildMapModel({ sessions, orchestrators, projects: PROJECTS, groups: ["Automatic"], runningSubagents: runningSubagentsOf(sessions, NO_LIVE_SUBAGENTS), now: NOW });
}

function renderMap(sessions: SessionSummary[], orchestrators: OrchestratorSummary[] = [], motion = true) {
  const onOpenSession = vi.fn();
  const onOpenOrchestrator = vi.fn();
  const view = render(
    <AgentMapView model={model(sessions, orchestrators)} motion={motion} onOpenSession={onOpenSession} onOpenOrchestrator={onOpenOrchestrator} />,
  );
  return { ...view, onOpenSession, onOpenOrchestrator };
}

const node = (container: HTMLElement, id: string) => container.querySelector(`[data-node-id="${id}"]`)!;

describe("AgentMapView", () => {
  it("tiles the dot grid over the whole viewport, outside the panned group, with the pattern following the view", () => {
    const { container } = renderMap([sessionFixture("w", "app")]);
    const grid = container.querySelector('[data-layer="grid"]')!;
    expect(grid.getAttribute("width")).toBe("100%");
    expect(grid.getAttribute("height")).toBe("100%");
    expect(grid.closest('[data-layer="view"]')).toBeNull();
    const view = container.querySelector('[data-layer="view"]')!.getAttribute("transform");
    expect(container.querySelector("#agent-map-dots")!.getAttribute("patternTransform")).toBe(view);
  });

  it("says so when nothing is running", () => {
    renderMap([]);
    expect(screen.getByText(/Nothing is running here/)).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: "Agent map" })).toBeNull();
  });

  it("opens a session's details on click, and Open session opens it", () => {
    const orch = orchestratorFixture("o", ["app"], { name: "Dispatcher" });
    const { onOpenSession } = renderMap(
      [sessionFixture("w", "app", { title: "Chat box keeps the last draft", externalRef: "VEL-702", orchestratorId: "o", workStage: "review" })],
      [orch],
    );
    fireEvent.click(screen.getByRole("button", { name: /VEL-702 Chat box keeps the last draft/ }));
    const panel = screen.getByRole("region", { name: "Session details" });
    expect(within(panel).getByRole("heading", { name: "VEL-702 Chat box keeps the last draft" })).toBeInTheDocument();
    expect(panel).toHaveTextContent("automatic-app");
    expect(panel).toHaveTextContent("started by Dispatcher");
    expect(within(panel).getByText("Review")).toHaveAttribute("aria-current", "step");
    fireEvent.click(within(panel).getByRole("button", { name: "Open session" }));
    expect(onOpenSession).toHaveBeenCalledWith("w");

    fireEvent.click(within(panel).getByRole("button", { name: "Close details" }));
    expect(screen.queryByRole("region", { name: "Session details" })).toBeNull();
  });

  it("opens an orchestrator's details with its workers and items, and Open orchestrator opens it", () => {
    const orch = orchestratorFixture("o", ["app"], {
      name: "Dispatcher",
      scopeName: "Group: Automatic",
      needsYou: 1,
      approvals: [{ key: "k", summary: "Merge VEL-690 into main?", detail: null, sessionId: null, since: "", updatedAt: "" }],
    });
    const { onOpenOrchestrator } = renderMap([sessionFixture("w", "app", { orchestratorId: "o", title: "Pin ports" })], [orch]);
    fireEvent.click(screen.getByRole("button", { name: /^Orchestrator Dispatcher/ }));
    const panel = screen.getByRole("region", { name: "Orchestrator details" });
    expect(panel).toHaveTextContent("Group: Automatic");
    expect(panel).toHaveTextContent("Workers · 1");
    expect(panel).toHaveTextContent("Pin ports");
    expect(panel).toHaveTextContent("Merge VEL-690 into main?");
    fireEvent.click(within(panel).getByRole("button", { name: "Open orchestrator" }));
    expect(onOpenOrchestrator).toHaveBeenCalledWith("o");
  });

  it("marks a scheduled orchestrator on the map, and says how often it wakes", () => {
    const { container } = renderMap([], [
      orchestratorFixture("o", ["app"], { name: "Dispatcher", scheduleMinutes: 30 }),
      orchestratorFixture("p", ["app"], { name: "Quiet helper" }),
    ]);
    expect(node(container, "orch:o").querySelector('[data-part="schedule"]')).not.toBeNull();
    expect(screen.getByRole("button", { name: /^Orchestrator Dispatcher.*Wakes every 30 min/ })).toBeTruthy();
    expect(node(container, "orch:p").querySelector('[data-part="schedule"]')).toBeNull();
  });

  it("dims everything outside the hovered session's chain", () => {
    const { container } = renderMap(
      [sessionFixture("a", "app", { orchestratorId: "o" }, 1), sessionFixture("b", "cli", {}, 2)],
      [orchestratorFixture("o", ["app"])],
    );
    fireEvent.mouseEnter(node(container, "session:a"));
    expect(node(container, "session:a")).toHaveAttribute("opacity", "1");
    expect(node(container, "orch:o")).toHaveAttribute("opacity", "1");
    expect(node(container, "session:b")).toHaveAttribute("opacity", "0.1");
    fireEvent.mouseLeave(node(container, "session:a"));
    expect(node(container, "session:b")).toHaveAttribute("opacity", "1");
  });

  it("steps through what waits on the user from the chip", () => {
    renderMap([
      sessionFixture("a", "app", { activity: "question", title: "First" }, 1),
      sessionFixture("b", "app", { activity: "needsApproval", title: "Second" }, 2),
      sessionFixture("c", "app", { title: "Calm" }, 3),
    ]);
    const chip = screen.getByRole("button", { name: "2 waiting on you" });
    fireEvent.click(chip);
    expect(screen.getByRole("region", { name: "Session details" })).toHaveTextContent("First");
    fireEvent.click(chip);
    expect(screen.getByRole("region", { name: "Session details" })).toHaveTextContent("Second");
    fireEvent.click(chip);
    expect(screen.getByRole("region", { name: "Session details" })).toHaveTextContent("First");
  });

  it("folds a busy project into a cluster that expands on click and collapses again", () => {
    const sessions = [
      ...Array.from({ length: CLUSTER_AT }, (_, i) => sessionFixture(`s${i}`, "app", {}, i)),
      sessionFixture("asks", "app", { activity: "question" }, 30),
    ];
    const { container } = renderMap(sessions);
    expect(node(container, "session:s0")).toBeNull();
    expect(node(container, "session:asks")).not.toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /^8 sessions in automatic-app/ }));
    expect(node(container, "session:s0")).not.toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Collapse automatic-app" }));
    expect(node(container, "session:s0")).toBeNull();
  });

  it("shows only the ref on a dense map until a node is hovered", () => {
    const sessions = Array.from({ length: DENSE_AT + 1 }, (_, i) =>
      sessionFixture(`s${i}`, i % 2 === 0 ? "app" : "cli", { externalRef: `VEL-${i}`, title: `Task number ${i}` }, i),
    );
    const { container } = renderMap(sessions);
    const target = node(container, "session:s0");
    const label = () => node(container, "session:s0").querySelector('[data-part="label"]');
    expect(label()).toHaveTextContent(/^VEL-0$/);
    fireEvent.mouseEnter(target);
    expect(label()).toHaveTextContent("Task number 0");
  });

  it("draws no animation when motion is reduced", () => {
    const sessions = [sessionFixture("a", "app", { orchestratorId: "o", runningSubagents: ["x"] }), sessionFixture("q", "app", { activity: "question" })];
    const orchs = [orchestratorFixture("o", ["app"], { run: sessionFixture("run", "app") }), orchestratorFixture("p", ["app"])];
    const moving = renderMap(sessions, orchs, true);
    expect(moving.container.querySelectorAll("animate, animateTransform").length).toBeGreaterThan(0);
    moving.unmount();
    const still = renderMap(sessions, orchs, false);
    expect(still.container.querySelectorAll("animate, animateTransform")).toHaveLength(0);
  });

  it("drops a selection whose node left the map", () => {
    const onOpen = vi.fn();
    const sessions = [sessionFixture("a", "app", { title: "Leaves" }), sessionFixture("b", "app")];
    const { rerender } = render(<AgentMapView model={model(sessions)} motion onOpenSession={onOpen} onOpenOrchestrator={onOpen} />);
    fireEvent.click(screen.getByRole("button", { name: /Leaves/ }));
    expect(screen.getByRole("region", { name: "Session details" })).toBeInTheDocument();
    rerender(<AgentMapView model={model([sessions[1]!])} motion onOpenSession={onOpen} onOpenOrchestrator={onOpen} />);
    expect(screen.queryByRole("region", { name: "Session details" })).toBeNull();
  });

  it("hides scope lines at rest, even for an orchestrator with no workers", () => {
    const { container } = renderMap([sessionFixture("a", "app"), sessionFixture("c", "cli", {}, 1)], [orchestratorFixture("o", ["app", "cli"])]);
    expect(container.querySelector('[data-route="beam"]')).toBeNull();
    expect(container.querySelector("[data-connector]")).toBeNull();
    fireEvent.mouseEnter(node(container, "orch:o"));
    expect(container.querySelectorAll('[data-route="beam"]')).toHaveLength(2);
    fireEvent.mouseLeave(node(container, "orch:o"));
    expect(container.querySelector('[data-route="beam"]')).toBeNull();
  });

  it("draws scope lines dotted with a connector dot on hover, and worker trunks solid, without quiet chips or a floating legend", () => {
    const { container } = renderMap([sessionFixture("w", "app", { orchestratorId: "o" })], [orchestratorFixture("o", ["app", "cli"])]);
    expect(container.querySelector('[data-route="trunk"]')).not.toBeNull();
    fireEvent.mouseEnter(node(container, "orch:o"));
    const beam = container.querySelector('[data-route="beam"]')!;
    const trunk = container.querySelector('[data-route="trunk"]')!;
    expect(beam.getAttribute("stroke-dasharray")).not.toBeNull();
    expect(Number(beam.getAttribute("stroke-width"))).toBeLessThan(1.5);
    expect(trunk.getAttribute("stroke-dasharray")).toBeNull();
    expect(trunk.getAttribute("d")).toBe(beam.getAttribute("d"));
    expect(container.querySelectorAll('[data-connector="app"]')).toHaveLength(1);
    expect(container.querySelector('[data-layer="quiet"]')).toBeNull();
    expect(screen.queryByRole("complementary", { name: "Map key" })).toBeNull();
    expect(screen.getByRole("toolbar", { name: "Map view" })).toBeInTheDocument();
  });

  it("pans to a node off screen when the chip steps to it", () => {
    const rect = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(
      { x: 0, y: 0, left: 0, top: 0, right: 800, bottom: 400, width: 800, height: 400, toJSON: () => ({}) } satisfies DOMRect,
    );
    try {
      // Five groups stack on several shelves, so the last project sits below a 400 px viewport.
      const projects: MapProject[] = ["a", "b", "c", "d", "e"].map((g) => ({ key: g, name: `project-${g}`, group: `Group ${g}` }));
      const sessions = [
        ...["a", "b", "c", "d"].map((p, i) => sessionFixture(`s-${p}`, p, {}, i)),
        sessionFixture("far", "e", { activity: "question", title: "Far away" }, 9),
      ];
      const far = buildMapModel({
        sessions,
        orchestrators: [],
        projects,
        groups: projects.map((p) => p.group!),
        runningSubagents: new Map(),
        now: NOW,
      });
      const { container } = render(<AgentMapView model={far} motion={false} onOpenSession={() => {}} onOpenOrchestrator={() => {}} />);
      const transform = () => container.querySelector('[data-layer="view"]')!.getAttribute("transform");
      const before = transform();
      expect(before).toMatch(/^translate\(-?[\d.]+ 0\) scale\(1\)$/);
      fireEvent.click(screen.getByRole("button", { name: "1 waiting on you" }));
      expect(screen.getByRole("region", { name: "Session details" })).toHaveTextContent("Far away");
      const after = transform()!;
      expect(after).not.toBe(before);
      const y = Number(/translate\(\S+ (-?[\d.]+)\)/.exec(after)![1]);
      expect(y).toBeLessThan(0);
    } finally {
      rect.mockRestore();
    }
  });

  it("pans to a node that keyboard focus reaches, but not to one a pointer press focuses", () => {
    const rect = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(
      { x: 0, y: 0, left: 0, top: 0, right: 800, bottom: 400, width: 800, height: 400, toJSON: () => ({}) } satisfies DOMRect,
    );
    try {
      const projects: MapProject[] = ["a", "b", "c", "d", "e"].map((g) => ({ key: g, name: `project-${g}`, group: `Group ${g}` }));
      const far = buildMapModel({
        sessions: [...["a", "b", "c", "d"].map((p, i) => sessionFixture(`s-${p}`, p, {}, i)), sessionFixture("far", "e", {}, 9)],
        orchestrators: [],
        projects,
        groups: projects.map((p) => p.group!),
        runningSubagents: new Map(),
        now: NOW,
      });
      const { container } = render(<AgentMapView model={far} motion={false} onOpenSession={() => {}} onOpenOrchestrator={() => {}} />);
      const transform = () => container.querySelector('[data-layer="view"]')!.getAttribute("transform");
      const before = transform();
      const farNode = node(container, "session:far");

      fireEvent.pointerDown(farNode);
      fireEvent.focus(farNode);
      expect(transform()).toBe(before);

      fireEvent.keyDown(farNode, { key: "Tab" });
      fireEvent.focus(farNode);
      expect(transform()).not.toBe(before);
    } finally {
      rect.mockRestore();
    }
  });
});

