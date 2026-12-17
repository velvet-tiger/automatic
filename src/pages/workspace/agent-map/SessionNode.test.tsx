import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { buildMapModel, type MapSession } from "../../../lib/agentMap";
import type { SessionSummary } from "../../../lib/agentSessions";
import { runningSubagentsOf, NO_LIVE_SUBAGENTS } from "../../../lib/useRunningSubagents";
import { NOW, sessionFixture } from "../../../test/agentMapFixtures";
import SessionNode from "./SessionNode";

function mapSession(over: Partial<SessionSummary>): MapSession {
  const sessions = [sessionFixture("s", "app", over)];
  const model = buildMapModel({
    sessions,
    orchestrators: [],
    projects: [{ key: "app", name: "app", group: null }],
    groups: [],
    runningSubagents: runningSubagentsOf(sessions, NO_LIVE_SUBAGENTS),
    now: NOW,
  });
  return model.sessions[0]!;
}

function renderNode(session: MapSession, { dense = false, motion = true } = {}) {
  const onSelect = vi.fn();
  const view = render(
    <svg>
      <SessionNode
        session={session}
        slot={{ x: 100, y: 100, row: 0, top: 25 }}
        dense={dense}
        motion={motion}
        selected={false}
        hovered={false}
        lit
        onHover={() => {}}
        onSelect={onSelect}
      />
    </svg>,
  );
  return { ...view, onSelect };
}

const parts = (container: HTMLElement, part: string) => container.querySelectorAll(`[data-part="${part}"]`);

describe("SessionNode", () => {
  it("orbits one moon per running subagent, capped at three plus a count on a dense map", () => {
    const session = mapSession({ runningSubagents: ["a", "b", "c", "d", "e"] });
    const calm = renderNode(session);
    expect(parts(calm.container, "moon")).toHaveLength(5);
    calm.unmount();
    const dense = renderNode(session, { dense: true });
    expect(parts(dense.container, "moon")).toHaveLength(3);
    expect(dense.container).toHaveTextContent("+2");
  });

  it("draws the stage ring for an orchestrator's worker, with the current stage marked", () => {
    const { container } = renderNode(mapSession({ orchestratorId: "o", workStage: "mergeQueue" }));
    expect(parts(container, "stage-past")).toHaveLength(2);
    expect(parts(container, "stage-now")).toHaveLength(1);
    expect(parts(container, "stage-next")).toHaveLength(1);
  });

  it("draws no stage ring for the user's own session", () => {
    const { container } = renderNode(mapSession({}));
    expect(container.querySelectorAll('[data-part^="stage-"]')).toHaveLength(0);
  });

  it("marks a question with a badge and an amber ring, and no working halo", () => {
    const { container } = renderNode(mapSession({ activity: "question" }));
    expect(parts(container, "needs-ring")).toHaveLength(1);
    expect(parts(container, "badge")[0]).toHaveTextContent("?");
    expect(parts(container, "halo")).toHaveLength(0);
  });

  it("breathes while working on a calm map, but not on a dense one", () => {
    const session = mapSession({});
    const calm = renderNode(session);
    expect(parts(calm.container, "halo")).toHaveLength(1);
    calm.unmount();
    expect(parts(renderNode(session, { dense: true }).container, "halo")).toHaveLength(0);
  });

  it("selects on Enter, as a button does", () => {
    const { onSelect } = renderNode(mapSession({ title: "Keyboard" }));
    fireEvent.keyDown(screen.getByRole("button", { name: /Keyboard/ }), { key: "Enter" });
    expect(onSelect).toHaveBeenCalledTimes(1);
  });

  it("shortens a long external ref so the label fits its column, and keeps the full name in the tooltip", () => {
    const session = mapSession({ externalRef: "aikido:velvet-tiger:kelpie-cloud", title: "Aikido: bump @hono/node-server" });
    const calm = renderNode(session);
    const label = calm.container.querySelector('[data-part="label"] text')!;
    expect(label.textContent).toBe("aikido:ve… Aikido: bu…");
    expect(calm.container.querySelector("title")).toHaveTextContent("aikido:velvet-tiger:kelpie-cloud Aikido: bump @hono/node-server");
    calm.unmount();
    const dense = renderNode(session, { dense: true });
    expect(dense.container.querySelector('[data-part="label"] text')!.textContent).toBe("aikido:velvet…");
  });
});
