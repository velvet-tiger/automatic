/**
 * The Agent Map: a live drawing of the projects in view, the orchestrators
 * that work on them, their worker sessions, reviewers and running
 * subagents. This module is pure. It turns the session list, the
 * orchestrators and the project groups into a model, lays the model out in
 * SVG viewBox units, and works out which parts light up on hover or
 * selection. The React components under src/pages/workspace/agent-map/
 * draw what it returns.
 *
 * The design and the reference layout live in
 * src/pages/utilities/agent-sessions/agent-map-mockup.html.
 */
import {
  isArchivedSession,
  isStagedWork,
  sessionState,
  type AgentId,
  type SessionSummary,
  type SessionWorkStage,
} from "./agentSessions";
import type { OrchestratorSummary } from "./orchestrators";

// ── Thresholds ───────────────────────────────────────────────────────────────

/** More live sessions (not ended) than this switches the map to dense mode. */
export const DENSE_AT = 12;
/** A project with more sessions than this folds into a cluster. */
export const CLUSTER_AT = 8;
/** How long a session that ended stays on the map, in milliseconds. */
export const ENDED_FADE_MS = 25 * 60_000;
/** The most moons a session shows before the rest become a "+N" count. */
export const MAX_MOONS = 5;
/** The most moons a session shows on a dense map. */
export const DENSE_MAX_MOONS = 3;

// ── Layout constants, in viewBox units ───────────────────────────────────────

/** The width of the map's viewBox. */
export const VIEW_W = 1200;
const X0 = 195;
const X1 = 1050;
const TOP = 60;
const ORCH_LEFT = 100;
const ORCH_RIGHT = 1115;
/** The least vertical distance between two orchestrators on one side. */
export const ORCH_GAP = 125;
/** The height of a region's header: its name and counts. */
export const HEAD = 46;
const PAD = 14;
const MAX_COLS = 4;
const CLUSTER_EXTRA = 24;
const MIN_HEIGHT = 640;
/** The radius of a session node, and of a reviewer's smaller node. */
export const SESSION_R = 16;
export const REVIEWER_R = 12;
/** The radius of a cluster's donut background. */
export const CLUSTER_R = 40;
/** The radius of an orchestrator's hexagon. */
export const ORCH_R = 26;

const cellW = (dense: boolean) => (dense ? 100 : 145);
const cellH = (dense: boolean) => (dense ? 96 : 112);
/** A node's centre below the top of its cell. */
const nodeDy = (dense: boolean) => (dense ? 36 : 40);

// ── Colours ──────────────────────────────────────────────────────────────────

/**
 * Group tints, from the theme's chart palette so they follow light, dark
 * and the other themes. Groups take them in name order.
 */
const GROUP_COLOURS = [
  "var(--chart-skills)",
  "var(--chart-mcp)",
  "var(--chart-rules)",
  "var(--chart-agents)",
  "var(--chart-commands)",
  "var(--chart-hooks)",
];
/** The tint of projects in no group. */
export const UNGROUPED_COLOUR = "var(--text-muted)";
/** The label of the block that holds projects in no group. */
export const UNGROUPED_LABEL = "Other Projects";

/**
 * The tint of the group at `index` in name order. Two groups share a tint
 * once there are more groups than colours; the hull label tells them apart.
 */
export function groupColour(index: number): string {
  return GROUP_COLOURS[((index % GROUP_COLOURS.length) + GROUP_COLOURS.length) % GROUP_COLOURS.length]!;
}

// ── Model ────────────────────────────────────────────────────────────────────

/**
 * What a session on the map is doing. `needsYou` wins over the rest. A held
 * session shows On hold. `ended` is a session that stopped running a short
 * while ago (see ENDED_FADE_MS).
 */
export type MapActivity = "needsYou" | "working" | "waiting" | "onHold" | "ended";

/** The four parts of the stage ring, in order. */
export const STAGE_LABELS = ["Working", "Review", "Merge queue", "Done"] as const;

/** A project the map can draw, with the group it is tinted by. */
export interface MapProject {
  /** The project's local key. */
  key: string;
  name: string;
  /** The first group the project belongs to, by name order, or null for none. */
  group: string | null;
}

/** An item an orchestrator holds for the user that names a session. */
export interface MapApproval {
  orchestratorId: string;
  orchestratorName: string;
  summary: string;
  detail: string | null;
  options: string[];
}

/** Why a session needs the user. */
export interface MapNeed {
  /** A question shows "?" on the node. Anything else is an approval and shows "!". */
  kind: "question" | "approval";
  /** The orchestrator items that name the session. Empty when only the session itself asks. */
  approvals: MapApproval[];
}

/** One session as the map draws it. */
export interface MapSession {
  id: string;
  /** The project's local key, or the saved name when no project matches it. */
  project: string;
  ref: string | null;
  /** The session's title, or "New session" when it has none, as the session list shows it. */
  title: string;
  agent: AgentId;
  orchestratorId: string | null;
  /** The author this session reviews, when the author is on the map too. */
  reviews: string | null;
  activity: MapActivity;
  /** The stage ring's current part, 0 to 3, or null when no orchestrator tracks the work. */
  stage: number | null;
  workStage: SessionWorkStage | null;
  need: MapNeed | null;
  /** The ids of the subagents running now. */
  subagents: string[];
  /** Milliseconds since the epoch. */
  startedAt: number;
}

/** What an orchestrator is doing: running a turn, waiting for events, or paused by the user. */
export type OrchestratorMapState = "thinking" | "watching" | "paused";

/** One orchestrator as the map draws it. */
export interface MapOrchestrator {
  id: string;
  name: string;
  scopeName: string;
  /** The project keys in its scope. */
  projects: string[];
  state: OrchestratorMapState;
  /** True when it holds something for the user that no session on the map shows. */
  needsYou: boolean;
  /** The items it holds for the user. */
  approvals: OrchestratorSummary["approvals"];
}

/** Everything the map shows, before layout. */
export interface MapModel {
  sessions: MapSession[];
  orchestrators: MapOrchestrator[];
  /** Every project in view, by key. */
  projects: ReadonlyMap<string, MapProject>;
  /** Group names in the order their blocks are drawn. */
  groupOrder: string[];
  /** The keys of the projects in view with no session on the map, in name order. */
  quiet: string[];
  /** Archived sessions per project key. */
  archived: ReadonlyMap<string, number>;
}

/** What `buildMapModel` reads. */
export interface MapInput {
  /** The sessions in view, already narrowed to the sidebar's scope. */
  sessions: readonly SessionSummary[];
  /** The orchestrators in view (see `orchestratorsInScope`). */
  orchestrators: readonly OrchestratorSummary[];
  /** The projects in view. A session whose project is not here still shows, under its saved name. */
  projects: readonly MapProject[];
  /** Every group name, sorted. Fixes the group colours and the block order. */
  groups: readonly string[];
  /**
   * Running subagent ids by session id: the only source for the moons. It
   * starts from the session list and follows live events
   * (`useRunningSubagents`). A session missing here runs none.
   */
  runningSubagents: ReadonlyMap<string, readonly string[]>;
  /** Now, in milliseconds since the epoch. */
  now: number;
}

/**
 * The orchestrators to draw for a scope: all of them with no scope, else
 * those with a project in it. A project in a scope can be named by key or
 * by name, as sessions do.
 *
 * @param scope the project keys in view, or null for every project
 * @param projectName the name of a project key
 */
export function orchestratorsInScope(
  orchestrators: readonly OrchestratorSummary[],
  scope: ReadonlySet<string> | null,
  projectName: (key: string) => string,
): OrchestratorSummary[] {
  if (scope === null) return [...orchestrators];
  const names = new Set([...scope].map(projectName));
  return orchestrators.filter((o) => o.projects.some((p) => scope.has(p) || names.has(p)));
}

/**
 * Each project's first group by name order, for tinting. A project in two
 * groups takes the first.
 *
 * @param groups the groups with their member keys
 */
export function projectGroupOf(groups: readonly { name: string; projects: readonly string[] }[]): Map<string, string> {
  const out = new Map<string, string>();
  for (const g of [...groups].sort((a, b) => a.name.localeCompare(b.name))) {
    for (const key of g.projects) if (!out.has(key)) out.set(key, g.name);
  }
  return out;
}

/** The project key a session's saved project names: a key, or the name of exactly one project. */
function resolveProject(project: string, projects: readonly MapProject[]): string {
  if (projects.some((p) => p.key === project)) return project;
  const named = projects.filter((p) => p.name.toLowerCase() === project.toLowerCase());
  return named.length === 1 ? named[0]!.key : project;
}

/**
 * Milliseconds since the epoch for a session's timestamp, or null when it
 * does not parse. A bad timestamp is logged with the session id, so the
 * fault shows instead of quietly moving the session.
 */
function parseTime(value: string, sessionId: string, field: "startedAt" | "updatedAt"): number | null {
  const t = Date.parse(value);
  if (!Number.isNaN(t)) return t;
  console.warn(`[agent-map] session ${sessionId} has an unreadable ${field}`, value);
  return null;
}

/** The stage ring part for a worker's stage. */
function stageIndex(stage: SessionWorkStage | null): number {
  if (stage === "review") return 1;
  if (stage === "mergeQueue") return 2;
  if (stage === "done") return 3;
  return 0;
}

/**
 * Whether a session belongs on the map: not archived, and running, waiting
 * on review or a merge, named by an orchestrator's item, or ended within
 * ENDED_FADE_MS. Archived sessions follow `isArchivedSession`, so a
 * running one stays, as in the session list. A session whose end time
 * does not parse stays, so the fault is visible.
 */
export function isOnMap(session: SessionSummary, now: number, namedByApproval: boolean): boolean {
  if (isArchivedSession(session)) return false;
  if (session.running || isStagedWork(session) || namedByApproval) return true;
  const updated = parseTime(session.updatedAt, session.id, "updatedAt");
  return updated === null || now - updated <= ENDED_FADE_MS;
}

/**
 * A session's activity on the map. A need wins. Then a hold, then the
 * running state from `sessionState`, so colours match the session list.
 * Work waiting on review or a merge that is not running waits on its
 * orchestrator. Anything else has ended.
 */
export function mapActivity(session: SessionSummary, need: MapNeed | null): MapActivity {
  if (need !== null) return "needsYou";
  if (session.onHold === true) return "onHold";
  const state = sessionState(session);
  if (state !== null) return state;
  if (isStagedWork(session)) return "waiting";
  return "ended";
}

/** The orchestrator items that name a session, by session id. */
function approvalsBySession(orchestrators: readonly OrchestratorSummary[]): Map<string, MapApproval[]> {
  const out = new Map<string, MapApproval[]>();
  for (const o of orchestrators) {
    for (const a of o.approvals) {
      if (a.sessionId === null) continue;
      const list = out.get(a.sessionId) ?? [];
      list.push({ orchestratorId: o.id, orchestratorName: o.name, summary: a.summary, detail: a.detail, options: a.options ?? [] });
      out.set(a.sessionId, list);
    }
  }
  return out;
}

/** A session that stays on the map, with its resolved project and the items that name it. */
interface KeptSession {
  summary: SessionSummary;
  project: string;
  approvals: MapApproval[];
}

/** Split the sessions into those on the map and a count of archived ones per project. */
function keepSessions(input: MapInput, approvals: ReadonlyMap<string, MapApproval[]>): { kept: KeptSession[]; archived: Map<string, number> } {
  const archived = new Map<string, number>();
  const kept: KeptSession[] = [];
  for (const s of input.sessions) {
    const project = resolveProject(s.project, input.projects);
    if (isArchivedSession(s)) {
      archived.set(project, (archived.get(project) ?? 0) + 1);
      continue;
    }
    const named = approvals.get(s.id) ?? [];
    if (isOnMap(s, input.now, named.length > 0)) kept.push({ summary: s, project, approvals: named });
  }
  return { kept, archived };
}

/** Why a session needs the user: its own question or approval, or an orchestrator item naming it. */
function needOf(s: SessionSummary, approvals: MapApproval[]): MapNeed | null {
  const asks = s.running && (s.activity === "question" || s.activity === "needsApproval");
  if (!asks && approvals.length === 0) return null;
  const kind = asks
    ? s.activity === "question"
      ? "question"
      : "approval"
    : approvals.some((a) => a.options.length > 0)
      ? "question"
      : "approval";
  return { kind, approvals };
}

/**
 * One kept session as the map draws it. `onMap` holds the ids of every
 * kept session, for the reviewer link. Running subagents come only from
 * `running`, which already starts from the session list.
 */
function toMapSession(k: KeptSession, onMap: ReadonlySet<string>, running: MapInput["runningSubagents"]): MapSession {
  const s = k.summary;
  const need = needOf(s, k.approvals);
  const orchestratorId = s.orchestratorId ?? null;
  const workStage = s.workStage ?? null;
  // A start time that does not parse sorts last, so the session still shows.
  const startedAt = parseTime(s.startedAt, s.id, "startedAt") ?? Number.MAX_SAFE_INTEGER;
  return {
    id: s.id,
    project: k.project,
    ref: s.externalRef ?? null,
    title: s.title ?? "New session",
    agent: s.agent,
    orchestratorId,
    reviews: typeof s.reviews === "string" && s.reviews !== s.id && onMap.has(s.reviews) ? s.reviews : null,
    activity: mapActivity(s, need),
    stage: orchestratorId !== null && (s.reviews ?? null) === null ? stageIndex(workStage) : null,
    workStage,
    need,
    subagents: s.running ? [...(running.get(s.id) ?? [])] : [],
    startedAt,
  };
}

/** One orchestrator as the map draws it. `shown` holds the ids of the sessions on the map. */
function toMapOrchestrator(o: OrchestratorSummary, shown: ReadonlySet<string>, projects: readonly MapProject[]): MapOrchestrator {
  const loose = o.approvals.filter((a) => a.sessionId === null || !shown.has(a.sessionId)).length;
  return {
    id: o.id,
    name: o.name,
    scopeName: o.scopeName,
    projects: o.projects.map((p) => resolveProject(p, projects)),
    state: o.paused ? "paused" : o.run !== null && o.run.running ? "thinking" : "watching",
    needsYou: loose > 0 || o.needsYou > o.approvals.length,
    approvals: o.approvals,
  };
}

/**
 * Build the map model. Sessions not on the map (see `isOnMap`) are left
 * out. Archived sessions are only counted per project. A reviewer keeps
 * its link to its author only while the author is on the map.
 */
export function buildMapModel(input: MapInput): MapModel {
  const { kept, archived } = keepSessions(input, approvalsBySession(input.orchestrators));
  const onMap = new Set(kept.map((k) => k.summary.id));
  const sessions = kept.map((k) => toMapSession(k, onMap, input.runningSubagents));
  const orchestrators = input.orchestrators.map((o) => toMapOrchestrator(o, onMap, input.projects));

  const projects = new Map<string, MapProject>();
  for (const p of input.projects) projects.set(p.key, p);
  for (const s of sessions) if (!projects.has(s.project)) projects.set(s.project, { key: s.project, name: s.project, group: null });

  const busy = new Set(sessions.map((s) => s.project));
  const quiet = input.projects
    .filter((p) => !busy.has(p.key))
    .sort((a, b) => a.name.localeCompare(b.name))
    .map((p) => p.key);

  return { sessions, orchestrators, projects, groupOrder: [...input.groups], quiet, archived };
}

// ── Layout ───────────────────────────────────────────────────────────────────

/** Ids of the things the map draws and focuses. Prefixed so kinds never clash. */
export const nodeIds = {
  session: (id: string) => `session:${id}`,
  orchestrator: (id: string) => `orch:${id}`,
  cluster: (project: string) => `cluster:${project}`,
  project: (key: string) => `project:${key}`,
};

/** A point in viewBox units. */
export interface Point {
  x: number;
  y: number;
}

/** Where a session or cluster sits: its centre, its grid row, and how far above the centre a link lands. */
export interface NodeSlot extends Point {
  row: number;
  top: number;
}

/** A project's region on the map. */
export interface MapRegion {
  key: string;
  name: string;
  group: string | null;
  colour: string;
  x: number;
  y: number;
  w: number;
  h: number;
  cols: number;
  /** Every session in the project, in slot order: start order, each reviewer after its author. */
  list: MapSession[];
  /** The sessions drawn as their own nodes. All of `list` unless the project is folded into a cluster. */
  shown: MapSession[];
  /** True while the project is folded into a cluster. */
  collapsed: boolean;
  /** True when the project is big enough to fold and the user expanded it, so it shows Collapse. */
  canCollapse: boolean;
  /** Sessions that have not ended. */
  live: number;
  archived: number;
}

/** The dashed outline around a group's projects. */
export interface MapHull {
  label: string;
  colour: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

/** A project with nothing on the map, as a small chip under the regions. */
export interface QuietChip {
  key: string;
  name: string;
  colour: string;
  x: number;
  y: number;
  w: number;
}

/**
 * A path the map draws between nodes. `beam`: an orchestrator's scope.
 * `trunk`: the bundle from an orchestrator to a project. `link`: from the
 * trunk's entry to one node. `tie`: a reviewer to its author. `keys`: the
 * node ids that must all be lit for the path to be lit.
 */
export interface MapRoute {
  id: string;
  kind: "beam" | "trunk" | "link" | "tie";
  d: string;
  keys: string[];
  /** A trunk's stroke width: wider for more workers. */
  width: number;
  /** A link with working sessions, drawn with moving dashes on a calm map. */
  flow: boolean;
  /** A link to a session that needs the user. */
  ask: boolean;
}

/** The map, laid out. */
export interface MapLayout {
  /** True when the map holds more than DENSE_AT live sessions. Ended ones do not count. */
  dense: boolean;
  width: number;
  height: number;
  regions: MapRegion[];
  hulls: MapHull[];
  /** Session nodes by session id. */
  sessions: Map<string, NodeSlot>;
  /** Cluster nodes by project key. */
  clusters: Map<string, NodeSlot>;
  /** Orchestrator nodes by orchestrator id. */
  orchestrators: Map<string, Point>;
  routes: MapRoute[];
  quiet: QuietChip[];
  /** Where the quiet chips' "Quiet" label sits, or null with none. */
  quietLabel: Point | null;
}

const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));
const avg = (xs: readonly number[]) => xs.reduce((a, b) => a + b, 0) / xs.length;

/**
 * Sessions in start order, each reviewer placed right after its author.
 * A reviewer of a reviewer follows that reviewer. Ties in start time sort by id.
 */
export function orderSessions(sessions: readonly MapSession[]): MapSession[] {
  const byStart = [...sessions].sort((a, b) => a.startedAt - b.startedAt || a.id.localeCompare(b.id));
  const reviewersOf = new Map<string, MapSession[]>();
  for (const s of byStart) {
    if (s.reviews === null) continue;
    const list = reviewersOf.get(s.reviews) ?? [];
    list.push(s);
    reviewersOf.set(s.reviews, list);
  }
  const out: MapSession[] = [];
  const placed = new Set<string>();
  const place = (s: MapSession) => {
    if (placed.has(s.id)) return;
    placed.add(s.id);
    out.push(s);
    for (const r of reviewersOf.get(s.id) ?? []) place(r);
  };
  for (const s of byStart) if (s.reviews === null) place(s);
  // A loop of reviewers has no root. Place what is left in start order.
  for (const s of byStart) place(s);
  return out;
}

/** An arc of radius `r` from angle `a0` to `a1` in degrees, as an SVG path. */
export function arc(r: number, a0: number, a1: number): string {
  const p = (a: number) => [r * Math.cos((a * Math.PI) / 180), r * Math.sin((a * Math.PI) / 180)] as const;
  const [x0, y0] = p(a0);
  const [x1, y1] = p(a1);
  return `M${x0.toFixed(2)} ${y0.toFixed(2)} A${r} ${r} 0 ${a1 - a0 > 180 ? 1 : 0} 1 ${x1.toFixed(2)} ${y1.toFixed(2)}`;
}

/** The points of a hexagon of radius `r`, flat sides left and right. */
export function hexPoints(r: number): string {
  return Array.from({ length: 6 }, (_, i) => {
    const a = ((60 * i - 90) * Math.PI) / 180;
    return `${(r * Math.cos(a)).toFixed(2)},${(r * Math.sin(a)).toFixed(2)}`;
  }).join(" ");
}

/** A gentle curve from `a` to `b`, as an SVG path. */
export function curve(a: Point, b: Point, bend = 0.05): string {
  const mx = (a.x + b.x) / 2;
  const my = (a.y + b.y) / 2;
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  return `M${a.x} ${a.y} Q${(mx - dy * bend).toFixed(1)} ${(my + dx * bend).toFixed(1)} ${b.x} ${b.y}`;
}

/** Where a link from an orchestrator enters a region, and which way it then runs. */
export interface Entry extends Point {
  /** 1: the link runs right from the region's left edge. -1: left from its right edge. */
  dir: 1 | -1;
  lane: number;
  region: { x: number; y: number; w: number };
}

/**
 * Where a link from an orchestrator at `from` enters `region`: the side
 * edge nearer the orchestrator, on the header line. `lane` offsets each
 * orchestrator a little so links into one region stay apart.
 */
export function entry(from: Point, region: { x: number; y: number; w: number }, lane = 0): Entry {
  const left = from.x < region.x + region.w / 2;
  return { x: left ? region.x : region.x + region.w, y: region.y + HEAD - 4 + lane * 4, dir: left ? 1 : -1, lane, region };
}

/**
 * The path inside a region from `e` to the top of the node at `slot`. It
 * runs along the header line, down the inside edge to the gutter above the
 * node's row, along the gutter, then drops onto the node. Links never
 * cross the nodes of earlier rows.
 */
export function fanTail(e: Entry, slot: NodeSlot, dense: boolean): string {
  const gy = e.region.y + HEAD - 4 + slot.row * cellH(dense) + e.lane * 4;
  const vx = e.x + e.dir * (22 + e.lane * 4);
  let d = "";
  if (slot.row > 0) d += `H${vx - e.dir * 10} Q${vx} ${e.y} ${vx} ${e.y + 10} V${gy - 10} Q${vx} ${gy} ${vx + e.dir * 10} ${gy} `;
  return d + `H${slot.x - e.dir * 10} Q${slot.x} ${gy} ${slot.x} ${gy + 10} V${slot.y - slot.top}`;
}

/** The whole link path from an entry to a node. */
export function fan(e: Entry, slot: NodeSlot, dense: boolean): string {
  return `M${e.x} ${e.y} ${fanTail(e, slot, dense)}`;
}

interface Block {
  label: string;
  colour: string;
  regions: (MapRegion & { ox: number; oy: number })[];
  w: number;
  h: number;
  x: number;
  y: number;
}

/** Size each region from its session count. A folded project's cluster takes two cells. */
function sizeRegions(model: MapModel, expanded: ReadonlySet<string>, dense: boolean): (MapRegion & { ox: number; oy: number })[] {
  const byProject = new Map<string, MapSession[]>();
  for (const s of orderSessions(model.sessions)) {
    const list = byProject.get(s.project) ?? [];
    list.push(s);
    byProject.set(s.project, list);
  }
  const groupIndex = new Map(model.groupOrder.map((g, i) => [g, i]));
  const out: (MapRegion & { ox: number; oy: number })[] = [];
  for (const [key, list] of byProject) {
    const project = model.projects.get(key) ?? { key, name: key, group: null };
    const big = list.length > CLUSTER_AT;
    const collapsed = big && !expanded.has(key);
    const shown = collapsed ? list.filter((s) => s.need !== null) : list;
    const slots = shown.length + (collapsed ? 2 : 0);
    const cols = clamp(slots, 2, MAX_COLS);
    const rows = Math.max(1, Math.ceil(slots / cols));
    const headerW = project.name.length * 7 + 150;
    const gi = project.group === null ? undefined : groupIndex.get(project.group);
    out.push({
      key,
      name: project.name,
      group: project.group,
      colour: gi === undefined ? UNGROUPED_COLOUR : groupColour(gi),
      x: 0,
      y: 0,
      w: Math.max(cols * cellW(dense) + 2 * PAD, headerW),
      h: HEAD + rows * cellH(dense) + (collapsed ? CLUSTER_EXTRA : 0),
      cols,
      list,
      shown,
      collapsed,
      canCollapse: big && !collapsed,
      live: list.filter((s) => s.activity !== "ended").length,
      archived: model.archived.get(key) ?? 0,
      ox: 0,
      oy: 0,
    });
  }
  return out;
}

/**
 * Pack the regions into one block per group, in group order with projects
 * in no group last, then pack the blocks onto shelves. Each shelf is
 * centred. Returns the blocks and the bottom of the last shelf.
 */
function packBlocks(regions: (MapRegion & { ox: number; oy: number })[], groupOrder: readonly string[]): { blocks: Block[]; bottom: number } {
  const maxW = X1 - X0;
  const blocks: Block[] = [];
  const groupKeys: (string | null)[] = [...groupOrder, null];
  for (const g of groupKeys) {
    const rs = regions.filter((r) => r.group === g);
    if (rs.length === 0) continue;
    let x = 0;
    let y = 0;
    let rowH = 0;
    let w = 0;
    for (const r of rs) {
      if (x > 0 && x + r.w > maxW - 2 * PAD) {
        x = 0;
        y += rowH + 16;
        rowH = 0;
      }
      r.ox = x;
      r.oy = y;
      x += r.w + 16;
      rowH = Math.max(rowH, r.h);
      w = Math.max(w, x - 16);
    }
    blocks.push({ label: g ?? UNGROUPED_LABEL, colour: rs[0]!.colour, regions: rs, w: w + 2 * PAD, h: y + rowH + 2 * PAD, x: 0, y: 0 });
  }
  const shelves: { items: Block[]; w: number; h: number }[] = [];
  for (const b of blocks) {
    const shelf = shelves[shelves.length - 1];
    if (shelf && shelf.w + 30 + b.w <= maxW) {
      shelf.items.push(b);
      shelf.w += 30 + b.w;
      shelf.h = Math.max(shelf.h, b.h);
    } else shelves.push({ items: [b], w: b.w, h: b.h });
  }
  let y = TOP;
  for (const shelf of shelves) {
    let x = X0 + (maxW - shelf.w) / 2;
    for (const b of shelf.items) {
      b.x = x;
      b.y = y;
      for (const r of b.regions) {
        r.x = x + PAD + r.ox;
        r.y = y + PAD + r.oy;
      }
      x += b.w + 30;
    }
    y += shelf.h + 40;
  }
  return { blocks, bottom: shelves.length > 0 ? y - 40 : TOP };
}

/** Give each session, and each cluster, a grid slot inside its region. */
function placeNodes(regions: readonly MapRegion[], dense: boolean): { sessions: Map<string, NodeSlot>; clusters: Map<string, NodeSlot> } {
  const sessions = new Map<string, NodeSlot>();
  const clusters = new Map<string, NodeSlot>();
  const cw = cellW(dense);
  for (const r of regions) {
    let i = 0;
    const gx = r.x + PAD + (r.w - 2 * PAD - r.cols * cw) / 2;
    if (r.collapsed) {
      clusters.set(r.key, { x: gx + cw, y: r.y + HEAD + 44, row: 0, top: 42 });
      i = 2;
    }
    for (const s of r.shown) {
      const c = i % r.cols;
      const row = Math.floor(i / r.cols);
      sessions.set(s.id, { x: gx + c * cw + cw / 2, y: r.y + HEAD + row * cellH(dense) + nodeDy(dense), row, top: s.reviews !== null ? 18 : 25 });
      i++;
    }
  }
  return { sessions, clusters };
}

/**
 * Put the orchestrators on the left and right edges. They are ranked by
 * the centre of their scope's regions: the left half goes left. On each
 * side they sit level with their scope, at least ORCH_GAP apart, moved up
 * together when they would run past the content, as far as the top margin.
 */
function placeOrchestrators(model: MapModel, regions: readonly MapRegion[], bottom: number): Map<string, Point> {
  const out = new Map<string, Point>();
  const centre = { x: (X0 + X1) / 2, y: (TOP + bottom) / 2 };
  const centroid = (o: MapOrchestrator): Point => {
    const rs = regions.filter((r) => o.projects.includes(r.key));
    return rs.length > 0 ? { x: avg(rs.map((r) => r.x + r.w / 2)), y: avg(rs.map((r) => r.y + r.h / 2)) } : centre;
  };
  const ranked = model.orchestrators.map((o) => ({ o, c: centroid(o) })).sort((a, b) => a.c.x - b.c.x);
  const half = Math.ceil(ranked.length / 2);
  [ranked.slice(0, half), ranked.slice(half)].forEach((side, i) => {
    if (side.length === 0) return;
    side.sort((a, b) => a.c.y - b.c.y);
    const x = i === 0 ? ORCH_LEFT : ORCH_RIGHT;
    let prev = -Infinity;
    const ys = side.map((e) => (prev = Math.max(e.c.y - 30, prev + ORCH_GAP)));
    // Move the side up when it runs past the content, but never above the
    // top margin: the gap matters more than the content's height, which grows to fit.
    const overflow = clamp(ys[ys.length - 1]! - (bottom - 40), 0, Math.max(0, ys[0]! - (TOP + 40)));
    side.forEach((e, j) => out.set(e.o.id, { x, y: ys[j]! - overflow }));
  });
  return out;
}

/**
 * The lane an orchestrator takes into a region: its place among the
 * orchestrators, in model order, that have a worker there. 0 when none.
 */
export function laneOf(orchestratorId: string, region: MapRegion, orchestrators: readonly MapOrchestrator[]): number {
  const users = orchestrators.filter((o) => region.list.some((s) => s.orchestratorId === o.id));
  return Math.max(0, users.findIndex((o) => o.id === orchestratorId));
}

/** The node that stands for a session: its own node, or its project's cluster when folded. */
export function nodeIdOf(layout: MapLayout, session: MapSession): string {
  return layout.sessions.has(session.id) ? nodeIds.session(session.id) : nodeIds.cluster(session.project);
}

function routesFor(model: MapModel, layout: MapLayout): MapRoute[] {
  const routes: MapRoute[] = [];
  for (const o of model.orchestrators) {
    const op = layout.orchestrators.get(o.id);
    if (!op) continue;
    const oid = nodeIds.orchestrator(o.id);
    for (const r of layout.regions) {
      const e = entry(op, r, laneOf(o.id, r, model.orchestrators));
      const pid = nodeIds.project(r.key);
      if (o.projects.includes(r.key)) {
        routes.push({ id: `beam:${o.id}:${r.key}`, kind: "beam", d: curve(op, e), keys: [oid, pid], width: 12, flow: false, ask: false });
      }
      const members = r.list.filter((s) => s.orchestratorId === o.id);
      if (members.length === 0) continue;
      routes.push({
        id: `trunk:${o.id}:${r.key}`,
        kind: "trunk",
        d: curve(op, e),
        keys: [oid, pid],
        width: Math.min(5, 1 + members.length * 0.5),
        flow: false,
        ask: false,
      });
      const byNode = new Map<string, MapSession[]>();
      for (const s of members) {
        const nid = nodeIdOf(layout, s);
        byNode.set(nid, [...(byNode.get(nid) ?? []), s]);
      }
      for (const [nid, ms] of byNode) {
        const slot = layout.sessions.get(ms[0]!.id) ?? layout.clusters.get(r.key);
        if (!slot) continue;
        routes.push({
          id: `link:${o.id}:${nid}`,
          kind: "link",
          d: fan(e, slot, layout.dense),
          keys: [oid, nid],
          width: 1.3,
          flow: !layout.dense && ms.some((s) => s.activity === "working"),
          ask: ms.some((s) => s.need !== null),
        });
      }
    }
  }
  for (const s of model.sessions) {
    if (s.reviews === null) continue;
    const a = layout.sessions.get(s.reviews);
    const b = layout.sessions.get(s.id);
    if (!a || !b) continue;
    routes.push({
      id: `tie:${s.id}`,
      kind: "tie",
      d: `M${a.x} ${a.y} L${b.x} ${b.y}`,
      keys: [nodeIds.session(s.id), nodeIds.session(s.reviews)],
      width: 1.3,
      flow: false,
      ask: false,
    });
  }
  return routes;
}

/** Lay the quiet projects out as chips under the regions. Returns the chips and the bottom of the last row. */
function placeQuiet(model: MapModel, top: number): { chips: QuietChip[]; label: Point | null; bottom: number } {
  if (model.quiet.length === 0) return { chips: [], label: null, bottom: top };
  const groupIndex = new Map(model.groupOrder.map((g, i) => [g, i]));
  let x = X0;
  let y = top + 34;
  const label = { x: X0 - 12, y: y + 15 };
  const chips: QuietChip[] = [];
  for (const key of model.quiet) {
    const p = model.projects.get(key) ?? { key, name: key, group: null };
    const w = p.name.length * 6.2 + 26;
    if (x > X0 && x + w > X1 + 60) {
      x = X0;
      y += 30;
    }
    const gi = p.group === null ? undefined : groupIndex.get(p.group);
    chips.push({ key, name: p.name, colour: gi === undefined ? UNGROUPED_COLOUR : groupColour(gi), x, y, w });
    x += w + 6;
  }
  return { chips, label, bottom: y + 22 };
}

/**
 * Lay out `model`. `expanded` holds the project keys the user unfolded.
 * The map goes dense past DENSE_AT live sessions. The height grows to fit the
 * regions, the quiet chips and the orchestrators, and is never below 640.
 */
export function layoutMap(model: MapModel, expanded: ReadonlySet<string>): MapLayout {
  const dense = model.sessions.filter((s) => s.activity !== "ended").length > DENSE_AT;
  const sized = sizeRegions(model, expanded, dense);
  const { blocks, bottom } = packBlocks(sized, model.groupOrder);
  const regions: MapRegion[] = sized.map(({ ox: _ox, oy: _oy, ...r }) => r);
  const { sessions, clusters } = placeNodes(regions, dense);
  const orchestrators = placeOrchestrators(model, regions, bottom);
  const quiet = placeQuiet(model, bottom);
  const orchBottom = Math.max(0, ...[...orchestrators.values()].map((p) => p.y + 70));
  const layout: MapLayout = {
    dense,
    width: VIEW_W,
    height: Math.max(MIN_HEIGHT, quiet.bottom + 24, orchBottom),
    regions,
    hulls: blocks.map((b) => ({ label: b.label, colour: b.colour, x: b.x, y: b.y, w: b.w, h: b.h })),
    sessions,
    clusters,
    orchestrators,
    routes: [],
    quiet: quiet.chips,
    quietLabel: quiet.label,
  };
  layout.routes = routesFor(model, layout);
  return layout;
}

// ── Focus ────────────────────────────────────────────────────────────────────

/** The sessions folded into a project's cluster. */
export function clusterMembers(region: MapRegion): MapSession[] {
  return region.list.filter((s) => !region.shown.includes(s));
}

/**
 * The raw chain of one orchestrator or session node: an orchestrator with
 * its workers and scope projects; a session with its orchestrator, its
 * author and its reviewers.
 */
function baseChain(model: MapModel, id: string): Set<string> {
  const out = new Set([id]);
  if (id.startsWith("orch:")) {
    const oid = id.slice(5);
    const o = model.orchestrators.find((x) => x.id === oid);
    for (const s of model.sessions) if (s.orchestratorId === oid) out.add(nodeIds.session(s.id));
    for (const p of o?.projects ?? []) out.add(nodeIds.project(p));
    return out;
  }
  const sid = id.slice("session:".length);
  const s = model.sessions.find((x) => x.id === sid);
  if (!s) return out;
  if (s.orchestratorId !== null && model.orchestrators.some((o) => o.id === s.orchestratorId)) {
    out.add(nodeIds.orchestrator(s.orchestratorId));
  }
  if (s.reviews !== null) out.add(nodeIds.session(s.reviews));
  for (const r of model.sessions) if (r.reviews === sid) out.add(nodeIds.session(r.id));
  return out;
}

/**
 * Every node id that lights up when the node `id` is hovered or selected.
 * A cluster lights the chains of all its members. A session also lights
 * the node that stands for it (its cluster when folded) and its project's
 * region.
 */
export function chainOf(model: MapModel, layout: MapLayout, id: string): Set<string> {
  let raw: Set<string>;
  if (id.startsWith("cluster:")) {
    raw = new Set([id]);
    const region = layout.regions.find((r) => r.key === id.slice("cluster:".length));
    for (const s of region ? clusterMembers(region) : []) for (const k of baseChain(model, nodeIds.session(s.id))) raw.add(k);
  } else raw = baseChain(model, id);
  const out = new Set<string>();
  for (const k of raw) {
    out.add(k);
    if (!k.startsWith("session:")) continue;
    const s = model.sessions.find((x) => x.id === k.slice("session:".length));
    if (!s) continue;
    out.add(nodeIdOf(layout, s));
    out.add(nodeIds.project(s.project));
  }
  return out;
}

/** Whether a drawn thing with `keys` is lit under `focus`. With no focus, everything is. */
export function isLit(focus: ReadonlySet<string> | null, keys: readonly string[]): boolean {
  return focus === null || keys.every((k) => focus.has(k));
}

// ── Needs you ────────────────────────────────────────────────────────────────

/**
 * The node ids waiting on the user, in the order the chip steps through
 * them: sessions in slot order, then orchestrators.
 */
export function needsYouItems(model: MapModel, layout: MapLayout): string[] {
  const sessions = layout.regions.flatMap((r) => r.shown.filter((s) => s.need !== null).map((s) => nodeIds.session(s.id)));
  const orchestrators = model.orchestrators.filter((o) => o.needsYou).map((o) => nodeIds.orchestrator(o.id));
  return [...sessions, ...orchestrators];
}

// ── Labels ───────────────────────────────────────────────────────────────────

/** The second label line under a session: what it is doing, in words. */
export function statusLine(s: MapSession): string {
  if (s.need !== null) return s.need.kind === "question" ? "Asked a question" : "Wants approval";
  if (s.activity === "ended") return s.workStage === "done" ? "Merged" : "Ended";
  if (s.activity === "onHold") return "On hold";
  if (s.workStage === "review") return "In review";
  if (s.workStage === "mergeQueue") return s.activity === "working" ? "Merging" : "Ready to merge";
  if (s.activity === "working") {
    const n = s.subagents.length;
    return n > 0 ? `Working · ${n} subagent${n === 1 ? "" : "s"}` : "Working";
  }
  return "Waiting";
}

/** Cut `s` to `n` characters, ending in an ellipsis when cut. */
export function truncate(s: string, n: number): string {
  return s.length > n ? `${s.slice(0, n - 1)}…` : s;
}

/** One slice of a cluster's donut. */
export interface ClusterBucket {
  label: string;
  colour: string;
  count: number;
}

/** The cluster bucket each kind of member falls in, in donut order. */
const CLUSTER_BUCKETS: readonly { key: string; label: string; colour: string }[] = [
  { key: "working", label: "working", colour: "var(--brand)" },
  { key: "review", label: "in review", colour: "var(--chart-agents)" },
  { key: "mergeQueue", label: "ready", colour: "var(--chart-mcp)" },
  { key: "waiting", label: "waiting", colour: "var(--success)" },
  { key: "onHold", label: "on hold", colour: "var(--on-hold)" },
  { key: "ended", label: "ended", colour: "var(--text-muted)" },
];

/** The one bucket a cluster member counts in. */
function bucketOf(s: MapSession): string {
  if (s.activity === "working" || s.activity === "ended" || s.activity === "onHold") return s.activity;
  if (s.workStage === "review" || s.workStage === "mergeQueue") return s.workStage;
  return "waiting";
}

/**
 * Split a cluster's members by what they are doing, for its donut. Each
 * member counts in one bucket, so the counts add up to the members. Empty
 * buckets are left out.
 */
export function clusterBuckets(members: readonly MapSession[]): ClusterBucket[] {
  return CLUSTER_BUCKETS.map((b) => ({ label: b.label, colour: b.colour, count: members.filter((s) => bucketOf(s) === b.key).length })).filter(
    (b) => b.count > 0,
  );
}

// ── Colours by state ─────────────────────────────────────────────────────────

/** The colour of a session's activity, as the session list's dots use it. */
export function activityColour(activity: MapActivity): string {
  switch (activity) {
    case "needsYou":
      return "var(--warning)";
    case "working":
      return "var(--brand)";
    case "waiting":
      return "var(--success)";
    case "onHold":
      return "var(--on-hold)";
    case "ended":
      return "var(--text-muted)";
  }
}

/** The words for an orchestrator's state. */
export const ORCHESTRATOR_STATE_LABELS: Record<OrchestratorMapState, string> = {
  thinking: "Thinking",
  watching: "Watching",
  paused: "Paused",
};

/** The colour of an orchestrator's state. */
export function orchestratorColour(state: OrchestratorMapState): string {
  return state === "thinking" ? "var(--brand)" : "var(--text-muted)";
}
