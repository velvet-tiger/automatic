import { describe, expect, it, vi } from "vitest";
import {
  buildMapModel,
  chainOf,
  chooseSides,
  laneOffset,
  polylineHits,
  roundedPath,
  segmentHitsRect,
  sessionLabel,
  SESSION_LABEL_CHARS,
  CLUSTER_AT,
  clusterBuckets,
  clusterMembers,
  DENSE_AT,
  entry,
  fan,
  HEAD,
  isLit,
  layoutMap,
  needsYouItems,
  nodeIds,
  ORCH_GAP,
  orchestratorsInScope,
  projectGroupOf,
  statusLine,
  UNGROUPED_LABEL,
  type MapInput,
  type MapProject,
} from "./agentMap";
import type { SessionSummary } from "./agentSessions";
import type { OrchestratorSummary } from "./orchestrators";
import { NOW, orchestratorFixture, sessionFixture } from "../test/agentMapFixtures";
import { applySubagentEvent, NO_LIVE_SUBAGENTS, runningSubagentsOf } from "./useRunningSubagents";

const PROJECTS: MapProject[] = [
  { key: "app", name: "automatic-app", group: "Automatic" },
  { key: "cli", name: "automatic-cli", group: "Automatic" },
  { key: "aura", name: "aura", group: "Aurabox" },
  { key: "idle", name: "idle-project", group: null },
];

function input(sessions: SessionSummary[], orchestrators: OrchestratorSummary[] = [], over: Partial<MapInput> = {}): MapInput {
  return {
    sessions,
    orchestrators,
    projects: PROJECTS,
    groups: ["Aurabox", "Automatic"],
    runningSubagents: runningSubagentsOf(sessions, NO_LIVE_SUBAGENTS),
    now: NOW,
    ...over,
  };
}

const many = (n: number, project: string, over: Partial<SessionSummary> = {}) =>
  Array.from({ length: n }, (_, i) => sessionFixture(`${project}-${i}`, project, over, i));

describe("buildMapModel", () => {
  it("hides archived sessions and counts them per project", () => {
    const model = buildMapModel(
      input([
        sessionFixture("live", "app"),
        sessionFixture("old", "app", { running: false, activity: null, archived: true }),
      ]),
    );
    expect(model.sessions.map((s) => s.id)).toEqual(["live"]);
    expect(model.archived.get("app")).toBe(1);
  });

  it("keeps a running archived session, as the session list does", () => {
    const model = buildMapModel(input([sessionFixture("a", "app", { archived: true })]));
    expect(model.sessions.map((s) => s.id)).toEqual(["a"]);
  });

  it("shows a session that ended a short while ago as ended, and drops an older one", () => {
    const recent = new Date(NOW - 5 * 60_000).toISOString();
    const old = new Date(NOW - 60 * 60_000).toISOString();
    const model = buildMapModel(
      input([
        sessionFixture("recent", "app", { running: false, activity: null, updatedAt: recent }),
        sessionFixture("old", "app", { running: false, activity: null, updatedAt: old }),
        sessionFixture("staged", "app", { running: false, activity: null, updatedAt: old, orchestratorId: "o", workStage: "review" }),
      ]),
    );
    expect(model.sessions.map((s) => [s.id, s.activity])).toEqual([
      ["recent", "ended"],
      ["staged", "waiting"],
    ]);
  });

  it("matches a session saved under a project name to the project's key", () => {
    const model = buildMapModel(input([sessionFixture("a", "automatic-cli")]));
    expect(model.sessions[0]!.project).toBe("cli");
  });

  it("marks a session that asks, or that an orchestrator item names, as needing the user", () => {
    const orch = orchestratorFixture("o", ["app"], {
      needsYou: 1,
      approvals: [{ key: "k", summary: "Run the checks?", detail: null, sessionId: "b", since: "", updatedAt: "" }],
    });
    const model = buildMapModel(
      input([sessionFixture("a", "app", { activity: "question" }), sessionFixture("b", "app", { activity: "waiting" })], [orch]),
    );
    expect(model.sessions.map((s) => [s.id, s.activity, s.need?.kind])).toEqual([
      ["a", "needsYou", "question"],
      ["b", "needsYou", "approval"],
    ]);
    expect(model.sessions[1]!.need!.approvals[0]!.summary).toBe("Run the checks?");
    // The item shows on the session, so the orchestrator itself holds nothing more.
    expect(model.orchestrators[0]!.needsYou).toBe(false);
  });

  it("gives the stage ring to an orchestrator's workers only, not to reviewers or the user's sessions", () => {
    const model = buildMapModel(
      input([
        sessionFixture("w", "app", { orchestratorId: "o", workStage: "mergeQueue" }),
        sessionFixture("r", "app", { orchestratorId: "o", reviews: "w" }),
        sessionFixture("mine", "app"),
      ]),
    );
    expect(model.sessions.map((s) => s.stage)).toEqual([2, null, null]);
  });

  it("reads an orchestrator's state from its pause and its live run", () => {
    const run = sessionFixture("run", "app");
    const model = buildMapModel(
      input([], [orchestratorFixture("a", ["app"], { paused: true }), orchestratorFixture("b", ["app"], { run }), orchestratorFixture("c", ["app"])]),
    );
    expect(model.orchestrators.map((o) => o.state)).toEqual(["paused", "thinking", "watching"]);
  });

  it("carries an orchestrator's schedule to the map, or null when it has none", () => {
    const model = buildMapModel(
      input([], [orchestratorFixture("a", ["app"], { scheduleMinutes: 30 }), orchestratorFixture("b", ["app"])]),
    );
    expect(model.orchestrators.map((o) => o.scheduleMinutes)).toEqual([30, null]);
  });

  it("takes running subagents only from the live map, so the last one stopping removes the moons", () => {
    const sessions = [
      sessionFixture("a", "app", { runningSubagents: ["x"] }),
      sessionFixture("c", "app", { running: false, activity: null, runningSubagents: ["z"], updatedAt: new Date(NOW).toISOString() }),
    ];
    const seeded = buildMapModel(input(sessions));
    expect(seeded.sessions.map((s) => s.subagents)).toEqual([["x"], []]);

    const live = applySubagentEvent(NO_LIVE_SUBAGENTS, {
      sessionId: "a",
      seq: 2,
      event: { type: "subagentUpdated", subagentId: "x", toolCallId: null, title: null, agentType: null, activity: null, report: null, usage: null, model: null, status: "completed", atMs: 0 },
    });
    const after = buildMapModel(input(sessions, [], { runningSubagents: runningSubagentsOf(sessions, live) }));
    expect(after.sessions[0]!.subagents).toEqual([]);
    expect(statusLine(after.sessions[0]!)).toBe("Working");
  });

  it("keeps a session with an unreadable timestamp on the map and says so", () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const model = buildMapModel(input([sessionFixture("bad", "app", { running: false, activity: null, updatedAt: "not a time", startedAt: "nor this" })]));
    expect(model.sessions.map((s) => s.id)).toEqual(["bad"]);
    expect(warn).toHaveBeenCalledWith(expect.stringContaining("bad"), "not a time");
    expect(warn).toHaveBeenCalledWith(expect.stringContaining("bad"), "nor this");
    warn.mockRestore();
  });
});

describe("orchestratorsInScope and projectGroupOf", () => {
  it("keeps the orchestrators with a project in scope, by key or name", () => {
    const list = [orchestratorFixture("a", ["app"]), orchestratorFixture("b", ["aura"]), orchestratorFixture("c", ["automatic-cli"])];
    const name = (k: string) => PROJECTS.find((p) => p.key === k)?.name ?? k;
    expect(orchestratorsInScope(list, null, name).map((o) => o.id)).toEqual(["a", "b", "c"]);
    expect(orchestratorsInScope(list, new Set(["app", "cli"]), name).map((o) => o.id)).toEqual(["a", "c"]);
  });

  it("tints a project in two groups by the first group by name", () => {
    const of = projectGroupOf([
      { name: "Zeta", projects: ["a"] },
      { name: "Alpha", projects: ["a", "b"] },
    ]);
    expect(of.get("a")).toBe("Alpha");
    expect(of.get("b")).toBe("Alpha");
  });
});

describe("layoutMap: regions", () => {
  it("sizes a region from its session count, two to four columns wide", () => {
    const layout = layoutMap(buildMapModel(input([...many(1, "app"), ...many(6, "cli")])), new Set());
    const app = layout.regions.find((r) => r.key === "app")!;
    const cli = layout.regions.find((r) => r.key === "cli")!;
    expect(app.cols).toBe(2);
    expect(cli.cols).toBe(4);
    expect(cli.h).toBe(HEAD + 2 * 112);
    expect(app.h).toBe(HEAD + 112);
  });

  it("packs regions into one block per group, in group order, with ungrouped projects last", () => {
    const layout = layoutMap(
      buildMapModel(input([sessionFixture("a", "app"), sessionFixture("b", "aura"), sessionFixture("c", "stray")])),
      new Set(),
    );
    expect(layout.hulls.map((h) => h.label)).toEqual(["Aurabox", "Automatic", UNGROUPED_LABEL]);
    for (const r of layout.regions) {
      const hull = layout.hulls.find((h) => h.label === (r.group ?? UNGROUPED_LABEL))!;
      expect(r.x).toBeGreaterThanOrEqual(hull.x);
      expect(r.x + r.w).toBeLessThanOrEqual(hull.x + hull.w);
      expect(r.y + r.h).toBeLessThanOrEqual(hull.y + hull.h);
    }
  });

  it("centres a shelf that is narrower than the map", () => {
    const layout = layoutMap(buildMapModel(input([sessionFixture("a", "app")])), new Set());
    const hull = layout.hulls[0]!;
    expect(hull.x + hull.w / 2).toBeCloseTo((195 + 1050) / 2, 5);
  });

  it("places sessions in start order, each reviewer right after its author", () => {
    const sessions = [
      sessionFixture("late", "app", {}, 30),
      sessionFixture("author", "app", { orchestratorId: "o" }, 10),
      sessionFixture("review", "app", { reviews: "author" }, 40),
      sessionFixture("middle", "app", {}, 20),
    ];
    const layout = layoutMap(buildMapModel(input(sessions)), new Set());
    expect(layout.regions[0]!.list.map((s) => s.id)).toEqual(["author", "review", "middle", "late"]);
    const a = layout.sessions.get("author")!;
    const r = layout.sessions.get("review")!;
    expect(r.y).toBe(a.y);
    expect(r.x).toBeGreaterThan(a.x);
    expect(layout.routes.find((x) => x.kind === "tie")!.keys).toEqual([nodeIds.session("review"), nodeIds.session("author")]);
  });

  it("goes dense past DENSE_AT live sessions, and ended ones do not count", () => {
    expect(layoutMap(buildMapModel(input([...many(DENSE_AT - 6, "app"), ...many(6, "cli")])), new Set()).dense).toBe(false);
    expect(layoutMap(buildMapModel(input([...many(DENSE_AT - 5, "app"), ...many(6, "cli")])), new Set()).dense).toBe(true);
    const ended = Array.from({ length: 4 }, (_, i) =>
      sessionFixture(`e${i}`, "aura", { running: false, activity: null, updatedAt: new Date(NOW - 60_000).toISOString() }, i),
    );
    const model = buildMapModel(input([...many(DENSE_AT - 3, "cli"), ...ended]));
    expect(model.sessions).toHaveLength(DENSE_AT + 1);
    expect(layoutMap(model, new Set()).dense).toBe(false);
  });
});

describe("layoutMap: clusters", () => {
  const busy = () => [
    ...many(CLUSTER_AT, "app"),
    sessionFixture("asks", "app", { activity: "question" }, 50),
    sessionFixture("other", "cli"),
  ];

  it("folds a project with more than CLUSTER_AT sessions, keeping the ones that need the user out", () => {
    const model = buildMapModel(input(busy()));
    const layout = layoutMap(model, new Set());
    const app = layout.regions.find((r) => r.key === "app")!;
    expect(app.collapsed).toBe(true);
    expect(app.shown.map((s) => s.id)).toEqual(["asks"]);
    expect(clusterMembers(app)).toHaveLength(CLUSTER_AT);
    expect(layout.clusters.has("app")).toBe(true);
    expect(layout.sessions.has("app-0")).toBe(false);
    expect(layout.sessions.has("asks")).toBe(true);
    expect(layout.regions.find((r) => r.key === "cli")!.collapsed).toBe(false);
    expect(clusterBuckets(clusterMembers(app))).toEqual([{ label: "working", colour: "var(--brand)", count: CLUSTER_AT }]);
  });

  it("unfolds an expanded project, which can then collapse again", () => {
    const layout = layoutMap(buildMapModel(input(busy())), new Set(["app"]));
    const app = layout.regions.find((r) => r.key === "app")!;
    expect(app.collapsed).toBe(false);
    expect(app.canCollapse).toBe(true);
    expect(layout.clusters.size).toBe(0);
    expect(layout.sessions.has("app-0")).toBe(true);
  });
});

describe("layoutMap: orchestrators", () => {
  // Two groups side by side on one shelf: Aurabox on the left, Automatic on the right.
  const sideBySide = () => [sessionFixture("a", "aura", {}, 1), sessionFixture("b", "app", {}, 2), sessionFixture("c", "cli", {}, 3)];

  it("puts an orchestrator on the side nearer the centre of its scope's regions", () => {
    const orchs = [orchestratorFixture("toLeft", ["aura"]), orchestratorFixture("toRight", ["cli"])];
    const model = buildMapModel(input(sideBySide(), orchs));
    const layout = layoutMap(model, new Set());
    const sides = chooseSides(model.orchestrators, layout.regions);
    expect(Object.fromEntries(sides)).toEqual({ toLeft: "left", toRight: "right" });
    expect(layout.orchestrators.get("toLeft")!.x).toBeLessThan(layout.hulls[0]!.x);
    expect(layout.orchestrators.get("toRight")!.x).toBeGreaterThan(Math.max(...layout.hulls.map((h) => h.x + h.w)));
  });

  it("sends orchestrators with nothing on the map to the side with fewer orchestrators", () => {
    const orchs = [orchestratorFixture("r1", ["cli"]), orchestratorFixture("r2", ["cli"]), orchestratorFixture("idle1", ["idle"]), orchestratorFixture("idle2", ["idle"])];
    const model = buildMapModel(input(sideBySide(), orchs));
    const sides = chooseSides(model.orchestrators, layoutMap(model, new Set()).regions);
    expect([sides.get("idle1"), sides.get("idle2")]).toEqual(["left", "left"]);
  });

  it("keeps orchestrators on one side at least ORCH_GAP apart", () => {
    const sessions = [sessionFixture("a", "app")];
    const orchs = ["a", "b", "c", "d"].map((id) => orchestratorFixture(id, ["app"]));
    const layout = layoutMap(buildMapModel(input(sessions, orchs)), new Set());
    const ys = [...layout.orchestrators.values()].map((p) => p.y).sort((m, n) => m - n);
    expect(new Set([...layout.orchestrators.values()].map((p) => p.x)).size).toBe(1);
    for (let i = 1; i < ys.length; i++) expect(ys[i]! - ys[i - 1]!).toBeGreaterThanOrEqual(ORCH_GAP);
    expect(layout.height).toBeGreaterThanOrEqual(Math.max(...ys));
  });
});

describe("layoutMap: routes", () => {
  it("enters a region on its header line and follows the gutter above the node's row", () => {
    const sessions = many(5, "app", { orchestratorId: "o" });
    const model = buildMapModel(input(sessions, [orchestratorFixture("o", ["app"])]));
    const layout = layoutMap(model, new Set());
    const region = layout.regions[0]!;
    const op = layout.orchestrators.get("o")!;
    const e = entry(op, region, 0);
    expect(e.x).toBe(region.x);
    expect(e.y).toBe(region.y + HEAD - 4);

    // Row 0: straight along the header line, then down onto the node.
    const first = layout.sessions.get("app-0")!;
    const gutter0 = region.y + HEAD - 4;
    expect(fan(e, first, false)).toBe(
      `M${e.x} ${e.y} H${first.x - 10} Q${first.x} ${gutter0} ${first.x} ${gutter0 + 10} V${first.y - first.top}`,
    );

    // Row 1: down the inside edge to the gutter between the rows first.
    const fifth = layout.sessions.get("app-4")!;
    expect(fifth.row).toBe(1);
    const gutter1 = gutter0 + 112;
    const path = layout.routes.find((r) => r.id === "link:o:session:app-4")!.d;
    expect(path).toContain(`V${gutter1 - 10}`);
    expect(path).toContain(`Q${fifth.x} ${gutter1} ${fifth.x} ${gutter1 + 10}`);
    expect(path.endsWith(`V${fifth.y - fifth.top}`)).toBe(true);
  });

  it("draws a beam per scope project, one trunk per orchestrator and project, and flowing links to working nodes", () => {
    const sessions = [
      sessionFixture("w", "app", { orchestratorId: "o" }, 1),
      sessionFixture("q", "app", { orchestratorId: "o", activity: "question" }, 2),
    ];
    const layout = layoutMap(buildMapModel(input(sessions, [orchestratorFixture("o", ["app", "cli"])])), new Set());
    const kinds = layout.routes.map((r) => r.id);
    expect(kinds).toEqual(["beam:o:app", "trunk:o:app", "link:o:session:w", "link:o:session:q"]);
    const [, trunk, w, q] = layout.routes;
    expect(trunk!.width).toBe(2);
    expect([w!.flow, w!.ask]).toEqual([true, false]);
    expect([q!.flow, q!.ask]).toEqual([false, true]);
  });
});

describe("chainOf", () => {
  const setup = () => {
    const sessions = [
      sessionFixture("author", "app", { orchestratorId: "o" }, 1),
      sessionFixture("review", "app", { orchestratorId: "o", reviews: "author" }, 2),
      sessionFixture("mine", "cli", {}, 3),
    ];
    const model = buildMapModel(input(sessions, [orchestratorFixture("o", ["app"])]));
    return { model, layout: layoutMap(model, new Set()) };
  };

  it("lights a session's orchestrator, reviewer and project", () => {
    const { model, layout } = setup();
    const chain = chainOf(model, layout, nodeIds.session("author"));
    expect([...chain].sort()).toEqual(
      [nodeIds.session("author"), nodeIds.session("review"), nodeIds.orchestrator("o"), nodeIds.project("app")].sort(),
    );
    expect(isLit(chain, [nodeIds.orchestrator("o"), nodeIds.session("author")])).toBe(true);
    expect(isLit(chain, [nodeIds.session("mine")])).toBe(false);
    expect(isLit(null, [nodeIds.session("mine")])).toBe(true);
  });

  it("lights an orchestrator's workers and its scope", () => {
    const { model, layout } = setup();
    const chain = chainOf(model, layout, nodeIds.orchestrator("o"));
    expect(chain.has(nodeIds.session("author"))).toBe(true);
    expect(chain.has(nodeIds.session("review"))).toBe(true);
    expect(chain.has(nodeIds.project("app"))).toBe(true);
    expect(chain.has(nodeIds.session("mine"))).toBe(false);
  });

  it("lights a cluster with the chains of its members", () => {
    const sessions = [...many(CLUSTER_AT + 1, "app", { orchestratorId: "o" }), sessionFixture("mine", "cli")];
    const model = buildMapModel(input(sessions, [orchestratorFixture("o", ["app"])]));
    const layout = layoutMap(model, new Set());
    const chain = chainOf(model, layout, nodeIds.cluster("app"));
    expect(chain.has(nodeIds.cluster("app"))).toBe(true);
    expect(chain.has(nodeIds.orchestrator("o"))).toBe(true);
    expect(chain.has(nodeIds.project("app"))).toBe(true);
    expect(chain.has(nodeIds.session("mine"))).toBe(false);
    // The link from the orchestrator to the cluster lights with it.
    const link = layout.routes.find((r) => r.id === "link:o:cluster:app")!;
    expect(isLit(chain, link.keys)).toBe(true);
  });
});

describe("needsYouItems and statusLine", () => {
  it("steps through sessions that need the user, then orchestrators holding items", () => {
    const orch = orchestratorFixture("o", ["app"], {
      needsYou: 1,
      approvals: [{ key: "k", summary: "Merge?", detail: null, sessionId: null, since: "", updatedAt: "" }],
    });
    const model = buildMapModel(input([sessionFixture("a", "app", { activity: "needsApproval" }), sessionFixture("b", "app")], [orch]));
    expect(needsYouItems(model, layoutMap(model, new Set()))).toEqual([nodeIds.session("a"), nodeIds.orchestrator("o")]);
  });

  it("says what a session is doing", () => {
    const model = buildMapModel(
      input([
        sessionFixture("a", "app", { runningSubagents: ["x", "y"] }),
        sessionFixture("b", "app", { activity: "waiting", orchestratorId: "o", workStage: "mergeQueue" }),
        sessionFixture("c", "app", { activity: "question" }),
        sessionFixture("d", "app", { onHold: true }),
        sessionFixture("e", "app", { paused: true }),
        sessionFixture("f", "app", { activity: "waiting" }),
        sessionFixture("g", "app", { activity: "waiting", wait: { on: "orchestrator", orchestratorId: "o", name: "Test Manager", since: "2026-12-07T00:00:00Z" } }),
        sessionFixture("h", "app", { activity: "waiting", wait: { on: "queue", queueId: "q", name: "Builds", since: "2026-12-07T00:00:00Z" }, queuePlace: 2 }),
      ]),
    );
    expect(model.sessions.map(statusLine)).toEqual(["Working · 2 subagents", "Merging", "Asked a question", "On hold", "Paused", "Your turn", "Waiting on others", "Second in Builds"]);
    expect(clusterBuckets(model.sessions).map((b) => b.label)).toContain("on others");
  });
});

describe("orchestrator routes", () => {
  const projects: MapProject[] = [
    { key: "app", name: "automatic-app", group: "Automatic" },
    { key: "cli", name: "automatic-cli", group: "Automatic" },
    { key: "web", name: "automatic-webapp", group: "Automatic" },
    { key: "aura", name: "aura", group: "Aurabox" },
    { key: "uhura", name: "uhura", group: "Aurabox" },
    { key: "story", name: "storybook", group: "Sirius" },
    { key: "stray", name: "stray", group: null },
  ];
  const keys = projects.map((p) => p.key);

  /** Several shelves; regions side by side inside a block; blocks side by side on a shelf. */
  function busyLayout() {
    const sessions = [
      ...many(4, "app", { orchestratorId: "west" }),
      ...many(4, "cli", { orchestratorId: "east" }),
      ...many(4, "web"),
      ...many(2, "aura", { orchestratorId: "east" }),
      ...many(2, "uhura", { orchestratorId: "west" }),
      sessionFixture("s1", "story", { orchestratorId: "east" }),
      sessionFixture("x1", "stray", { orchestratorId: "west" }),
    ];
    const orchs = [
      orchestratorFixture("west", keys),
      orchestratorFixture("east", keys),
      orchestratorFixture("west2", ["aura"]),
      orchestratorFixture("east2", ["web"]),
    ];
    const model = buildMapModel(input(sessions, orchs, { projects, groups: ["Aurabox", "Automatic", "Sirius"] }));
    return layoutMap(model, new Set());
  }

  it("never touches a region or hull other than its target and the target's hull", () => {
    const layout = busyLayout();
    expect(new Set(layout.hulls.map((h) => h.y)).size).toBeGreaterThan(1);
    const routed = layout.routes.filter((r) => r.kind === "beam" || r.kind === "trunk");
    expect(routed.length).toBeGreaterThan(10);
    for (const route of routed) {
      const target = layout.regions.find((r) => r.key === route.target)!;
      const hull = layout.hulls.find((h) => target.x >= h.x && target.x + target.w <= h.x + h.w && target.y >= h.y && target.y + target.h <= h.y + h.h)!;
      const others = [...layout.regions.filter((r) => r !== target), ...layout.hulls.filter((h) => h !== hull)];
      expect(polylineHits(route.points, others), route.id).toBe(false);
      // Every run is horizontal or vertical.
      for (let i = 1; i < route.points.length; i++) {
        const [a, b] = [route.points[i - 1]!, route.points[i]!];
        expect(a.x === b.x || a.y === b.y, route.id).toBe(true);
      }
      // It ends on the region's edge, on the header line.
      const end = route.points[route.points.length - 1]!;
      expect([target.x, target.x + target.w]).toContain(end.x);
      expect(end.y).toBeGreaterThan(target.y);
      expect(end.y).toBeLessThan(target.y + HEAD);
    }
  });

  it("takes the gutter when a neighbour blocks the header line", () => {
    const layout = busyLayout();
    const aura = layout.regions.find((r) => r.key === "aura")!;
    const uhura = layout.regions.find((r) => r.key === "uhura")!;
    expect(aura.y).toBe(uhura.y);
    const west = layout.orchestrators.get("west")!;
    const blocked = layout.routes.find((r) => r.id === `trunk:west:${aura.x < uhura.x ? "uhura" : "aura"}`)!;
    // It rises above the region's top before going in.
    expect(Math.min(...blocked.points.map((p) => p.y))).toBeLessThan(Math.min(aura.y, uhura.y));
    expect(west.x).toBeLessThan(aura.x);
  });

  it("gives each orchestrator on a side its own channel, and each its own lane into a region", () => {
    const layout = busyLayout();
    const channel = (id: string) => layout.routes.find((r) => r.id.startsWith(`beam:${id}:`))!.points[2]!.x;
    const sides = new Map<number, string[]>();
    for (const id of ["west", "east", "west2", "east2"]) {
      const x = layout.orchestrators.get(id)!.x;
      sides.set(x, [...(sides.get(x) ?? []), id]);
    }
    for (const ids of sides.values()) expect(new Set(ids.map(channel)).size).toBe(ids.length);
    const last = (id: string) => {
      const points = layout.routes.find((r) => r.id === id)!.points;
      return points[points.length - 1]!;
    };
    const ends = ["west", "east", "east2"].map((id) => last(`beam:${id}:web`).y);
    expect(new Set(ends).size).toBe(3);
  });

  it("keeps every entry inside the header when many orchestrators scope one project", () => {
    const orchs = Array.from({ length: 7 }, (_, i) => orchestratorFixture(`o${i}`, ["app"]));
    const layout = layoutMap(buildMapModel(input(many(4, "app", { orchestratorId: "o0" }), orchs)), new Set());
    const app = layout.regions[0]!;
    const ends = layout.routes.filter((r) => r.kind === "beam").map((r) => r.points[r.points.length - 1]!.y);
    expect(ends).toHaveLength(7);
    for (const y of ends) {
      expect(y).toBeGreaterThan(app.y + 22);
      expect(y).toBeLessThanOrEqual(app.y + HEAD - 4);
    }
    expect(new Set(ends.slice(0, 4)).size).toBe(4);
  });

  it("gives every orchestrator on a side its own channel outside the content, however many there are", () => {
    const orchs = Array.from({ length: 24 }, (_, i) => orchestratorFixture(`o${i}`, [i % 2 === 0 ? "aura" : "cli"]));
    const sessions = [sessionFixture("a", "aura", {}, 1), sessionFixture("b", "app", {}, 2), sessionFixture("c", "cli", {}, 3)];
    const layout = layoutMap(buildMapModel(input(sessions, orchs)), new Set());
    const left = Math.min(...layout.hulls.map((h) => h.x));
    const right = Math.max(...layout.hulls.map((h) => h.x + h.w));
    for (const side of [90, 1155]) {
      const ids = orchs.map((o) => o.id).filter((id) => layout.orchestrators.get(id)!.x === side);
      expect(ids.length).toBeGreaterThan(9);
      const channels = ids.map((id) => layout.routes.find((r) => r.id.startsWith(`beam:${id}:`))!.points[2]!.x);
      expect(new Set(channels).size).toBe(ids.length);
      for (const x of channels) expect(x > right || x < left).toBe(true);
    }
  });

  it("spreads lanes evenly in the room they have", () => {
    expect(laneOffset(0, 1, 16, 4)).toBe(0);
    expect(laneOffset(3, 4, 16, 4)).toBe(12);
    expect(laneOffset(9, 10, 18, 4)).toBe(18);
  });

  it("draws scope beams thin with a connector dot, and trunks wider on the same route", () => {
    const layout = busyLayout();
    const beam = layout.routes.find((r) => r.id === "beam:west:app")!;
    const trunk = layout.routes.find((r) => r.id === "trunk:west:app")!;
    expect(beam.width).toBeLessThan(1.5);
    expect(beam.dot).toEqual(beam.points[beam.points.length - 1]);
    expect(trunk.dot).toBeNull();
    expect(trunk.width).toBe(3);
    expect(trunk.d).toBe(beam.d);
  });

  it("checks segments against rectangles and rounds corners", () => {
    const rect = { x: 10, y: 10, w: 10, h: 10 };
    expect(segmentHitsRect({ x: 0, y: 15 }, { x: 30, y: 15 }, rect)).toBe(true);
    expect(segmentHitsRect({ x: 0, y: 25 }, { x: 30, y: 25 }, rect)).toBe(false);
    expect(segmentHitsRect({ x: 0, y: 0 }, { x: 30, y: 30 }, rect)).toBe(true);
    expect(segmentHitsRect({ x: 0, y: 8 }, { x: 8, y: 0 }, rect)).toBe(false);
    expect(roundedPath([{ x: 0, y: 0 }, { x: 20, y: 0 }, { x: 20, y: 20 }])).toBe("M0 0 L14 0 Q20 0 20 6 L20 20");
  });
});

describe("sessionLabel", () => {
  it("keeps a short ref whole and gives the title the rest of the budget", () => {
    expect(sessionLabel("VEL-12", "Fix the drift check", SESSION_LABEL_CHARS)).toEqual({ ref: "VEL-12", title: "Fix the drift " + "…" });
  });

  it("shortens a long ref so the whole label stays inside the budget", () => {
    const label = sessionLabel("aikido:velvet-tiger:kelpie", "Aikido: bump hono", SESSION_LABEL_CHARS);
    expect(label.ref).toBe("aikido:ve…");
    expect(`${label.ref} ${label.title}`.length).toBeLessThanOrEqual(SESSION_LABEL_CHARS);
  });

  it("gives the whole budget to the title when there is no ref", () => {
    expect(sessionLabel(null, "A title that is far too long to fit", SESSION_LABEL_CHARS).title).toHaveLength(SESSION_LABEL_CHARS);
    expect(sessionLabel(null, "Short", SESSION_LABEL_CHARS)).toEqual({ ref: null, title: "Short" });
  });
});
