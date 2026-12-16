import { describe, expect, it, vi } from "vitest";
import {
  buildMapModel,
  chainOf,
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

  it("lists projects with nothing on the map as quiet, by name", () => {
    const model = buildMapModel(input([sessionFixture("a", "app")]));
    expect(model.quiet).toEqual(["aura", "cli", "idle"]);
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
  it("puts an orchestrator on the side nearer its scope", () => {
    const sessions = [sessionFixture("a", "aura"), sessionFixture("b", "app"), sessionFixture("c", "cli")];
    const layout = layoutMap(buildMapModel(input(sessions, [orchestratorFixture("left", ["aura"]), orchestratorFixture("right", ["cli"])])), new Set());
    expect(layout.orchestrators.get("left")!.x).toBe(100);
    expect(layout.orchestrators.get("right")!.x).toBe(1115);
  });

  it("keeps orchestrators on one side at least ORCH_GAP apart", () => {
    const sessions = [sessionFixture("a", "app")];
    const orchs = ["a", "b", "c", "d"].map((id) => orchestratorFixture(id, ["app"]));
    const layout = layoutMap(buildMapModel(input(sessions, orchs)), new Set());
    for (const x of [100, 1115]) {
      const ys = [...layout.orchestrators.values()].filter((p) => p.x === x).map((p) => p.y).sort((m, n) => m - n);
      expect(ys).toHaveLength(2);
      expect(ys[1]! - ys[0]!).toBeGreaterThanOrEqual(ORCH_GAP);
    }
    expect(layout.height).toBeGreaterThanOrEqual(Math.max(...[...layout.orchestrators.values()].map((p) => p.y)));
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
      ]),
    );
    expect(model.sessions.map(statusLine)).toEqual(["Working · 2 subagents", "Merging", "Asked a question", "On hold"]);
  });
});
