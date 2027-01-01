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
  isPaused,
  isStagedWork,
  sessionState,
  type AgentId,
  type SessionSummary,
  type SessionWorkStage,
} from "./agentSessions";
import type { OrchestratorSummary } from "./orchestrators";
import { queuePlaceLabel } from "./queues";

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

const X0 = 195;
const X1 = 1050;
/** The width of the drawing. The margins either side of the content match. */
export const VIEW_W = X0 + X1;
const TOP = 60;
const ORCH_LEFT = 90;
const ORCH_RIGHT = VIEW_W - ORCH_LEFT;
/**
 * Where the first orchestrator's channel runs on each side. Channels step
 * inwards from there, inside CHANNEL_ROOM before the content.
 */
const CHANNEL_LEFT = 135;
const CHANNEL_RIGHT = VIEW_W - CHANNEL_LEFT;
const CHANNEL_ROOM = X0 - CHANNEL_LEFT - 6;
const CHANNEL_STEP = 6;
/**
 * Entry points into a region sit on the header line and above it, inside
 * the header and clear of its text. Four lanes fit; a fifth orchestrator
 * into one region shares lane 0's height.
 */
const ENTRY_LANES = 4;
const ENTRY_STEP = 2.5;
/** The radius of a route's rounded corners. */
const CORNER_R = 6;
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
  "var(--paused)",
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
 * session shows On hold, and a paused one Paused. `ended` is a session that stopped running a short
 * while ago (see ENDED_FADE_MS).
 */
export type MapActivity = "needsYou" | "working" | "waiting" | "onOthers" | "onHold" | "paused" | "ended";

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
  /** The session's place in the queue it waits in, such as "First in Tests and builds", or null. */
  queuePlace: string | null;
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
  /** Wake every this many minutes, or null for no schedule. */
  scheduleMinutes: number | null;
  /** Wake on this day of the month, or null. Set instead of `scheduleMinutes`. */
  scheduleMonthlyDay: number | null;
  /** Wake on this weekday, 0 (Monday) to 6 (Sunday), or null. */
  scheduleWeekday: number | null;
  /** The local time it wakes at, in minutes after midnight, or null. */
  scheduleTime: number | null;
}

/** Everything the map shows, before layout. */
export interface MapModel {
  sessions: MapSession[];
  orchestrators: MapOrchestrator[];
  /** Every project in view, by key. */
  projects: ReadonlyMap<string, MapProject>;
  /** Group names in the order their blocks are drawn. */
  groupOrder: string[];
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
 * A session's activity on the map. A need wins. Then a hold, then a pause, then the
 * running state from `sessionState`, so colours match the session list.
 * Work waiting on review or a merge that is not running waits on its
 * orchestrator. Anything else has ended.
 */
export function mapActivity(session: SessionSummary, need: MapNeed | null): MapActivity {
  if (need !== null) return "needsYou";
  if (session.onHold === true) return "onHold";
  if (isPaused(session)) return "paused";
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
    queuePlace: s.wait?.on === "queue" ? queuePlaceLabel(s.wait.name, s.queuePlace ?? null) : null,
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
    scheduleMinutes: o.scheduleMinutes,
    scheduleMonthlyDay: o.scheduleMonthlyDay ?? null,
    scheduleWeekday: o.scheduleWeekday ?? null,
    scheduleTime: o.scheduleTime ?? null,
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

  return { sessions, orchestrators, projects, groupOrder: [...input.groups], archived };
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

/**
 * A path the map draws between nodes. `beam`: an orchestrator's scope,
 * thin and dotted, ending in a connector dot on the region's edge. The
 * layout always routes beams, so lanes stay put, but the canvas draws one
 * only while its orchestrator's chain is hovered or selected.
 * `trunk`: the bundle from an orchestrator to a project, on the same
 * route. Both run orthogonally like circuit traces (see `orchestratorRoute`).
 * `link`: from the trunk's entry to one node. `tie`: a reviewer to its
 * author. `keys`: the node ids that must all be lit for the path to be lit.
 */
export interface MapRoute {
  id: string;
  kind: "beam" | "trunk" | "link" | "tie";
  d: string;
  keys: string[];
  /** For a beam or trunk: the corners of its route, start to end. Empty for links and ties. */
  points: Point[];
  /** For a beam or trunk: the key of the project it ends in. Null for links and ties. */
  target: string | null;
  /** For a beam: where its connector dot sits on the region's edge. Null otherwise. */
  dot: Point | null;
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

/** Where a link from an orchestrator enters a region, and which way it then runs. */
export interface Entry extends Point {
  /** 1: the link runs right from the region's left edge. -1: left from its right edge. */
  dir: 1 | -1;
  lane: number;
  region: { x: number; y: number; w: number };
}

/**
 * Where a link from an orchestrator at `from` enters `region`: the side
 * edge nearer the orchestrator, on the header line for lane 0 and a little
 * above it for the next lanes, so links into one region stay apart and
 * every entry stays inside the header (see ENTRY_LANES).
 */
export function entry(from: Point, region: { x: number; y: number; w: number }, lane = 0): Entry {
  const left = from.x < region.x + region.w / 2;
  const y = region.y + HEAD - 4 - (lane % ENTRY_LANES) * ENTRY_STEP;
  return { x: left ? region.x : region.x + region.w, y, dir: left ? 1 : -1, lane: lane % ENTRY_LANES, region };
}

/**
 * The path inside a region from `e` to the top of the node at `slot`. It
 * runs along the header line, down the inside edge to the gutter above the
 * node's row, along the gutter, then drops onto the node. Links never
 * cross the nodes of earlier rows.
 */
export function fanTail(e: Entry, slot: NodeSlot, dense: boolean): string {
  const gy = e.y + slot.row * cellH(dense);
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
  /** The top of the shelf the block sits on. */
  shelfY: number;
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
    blocks.push({ label: g ?? UNGROUPED_LABEL, colour: rs[0]!.colour, regions: rs, shelfY: 0, w: w + 2 * PAD, h: y + rowH + 2 * PAD, x: 0, y: 0 });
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
      b.shelfY = y;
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

/** Which edge an orchestrator sits on. */
export type MapSide = "left" | "right";

/** The horizontal centre of the content, between the two orchestrator columns. */
const CONTENT_CENTRE_X = (X0 + X1) / 2;

/**
 * The side each orchestrator sits on: the side nearer the centre of its
 * scope's regions on the map, left when the centre is exactly in the middle. Orchestrators with no region on the map go,
 * one at a time in model order, to the side with fewer orchestrators so
 * far, left on a tie.
 */
export function chooseSides(orchestrators: readonly MapOrchestrator[], regions: readonly MapRegion[]): Map<string, MapSide> {
  const out = new Map<string, MapSide>();
  const homeless: MapOrchestrator[] = [];
  for (const o of orchestrators) {
    const rs = regions.filter((r) => o.projects.includes(r.key));
    if (rs.length === 0) homeless.push(o);
    else out.set(o.id, avg(rs.map((r) => r.x + r.w / 2)) <= CONTENT_CENTRE_X ? "left" : "right");
  }
  for (const o of homeless) {
    const left = [...out.values()].filter((v) => v === "left").length;
    out.set(o.id, left <= out.size - left ? "left" : "right");
  }
  return out;
}

/**
 * Put the orchestrators on the side `chooseSides` picks. On each side
 * they sit level with the middle of their scope, at least ORCH_GAP apart,
 * moved up together when they would run past the content, as far as the
 * top margin.
 */
function placeOrchestrators(model: MapModel, regions: readonly MapRegion[], bottom: number, sides: ReadonlyMap<string, MapSide>): Map<string, Point> {
  const out = new Map<string, Point>();
  const centreY = (TOP + bottom) / 2;
  const middleY = (o: MapOrchestrator): number => {
    const rs = regions.filter((r) => o.projects.includes(r.key));
    return rs.length > 0 ? avg(rs.map((r) => r.y + r.h / 2)) : centreY;
  };
  for (const side of ["left", "right"] as const) {
    const list = model.orchestrators
      .filter((o) => sides.get(o.id) === side)
      .map((o) => ({ o, y: middleY(o) }))
      .sort((a, b) => a.y - b.y);
    if (list.length === 0) continue;
    const x = side === "left" ? ORCH_LEFT : ORCH_RIGHT;
    let prev = -Infinity;
    const ys = list.map((e) => (prev = Math.max(e.y - 30, prev + ORCH_GAP)));
    // Move the side up when it runs past the content, but never above the
    // top margin: the gap matters more than the content's height, which grows to fit.
    const overflow = clamp(ys[ys.length - 1]! - (bottom - 40), 0, Math.max(0, ys[0]! - (TOP + 40)));
    list.forEach((e, j) => out.set(e.o.id, { x, y: ys[j]! - overflow }));
  }
  return out;
}

/** An axis-aligned rectangle. */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/**
 * Whether the straight segment from `a` to `b` touches `rect`, edges
 * included. Works for any segment; the map's routes only use horizontal
 * and vertical ones.
 */
export function segmentHitsRect(a: Point, b: Point, rect: Rect): boolean {
  const minX = Math.min(a.x, b.x);
  const maxX = Math.max(a.x, b.x);
  const minY = Math.min(a.y, b.y);
  const maxY = Math.max(a.y, b.y);
  if (maxX < rect.x || minX > rect.x + rect.w || maxY < rect.y || minY > rect.y + rect.h) return false;
  if (a.x === b.x || a.y === b.y) return true;
  // A slanted segment: clip it to the rectangle's x range and test the y range there.
  const t0 = (Math.max(minX, rect.x) - a.x) / (b.x - a.x);
  const t1 = (Math.min(maxX, rect.x + rect.w) - a.x) / (b.x - a.x);
  const y0 = a.y + (b.y - a.y) * t0;
  const y1 = a.y + (b.y - a.y) * t1;
  return Math.max(y0, y1) >= rect.y && Math.min(y0, y1) <= rect.y + rect.h;
}

/** Whether any segment of the polyline `points` touches any of `rects`. */
export function polylineHits(points: readonly Point[], rects: readonly Rect[]): boolean {
  for (let i = 1; i < points.length; i++) {
    for (const r of rects) if (segmentHitsRect(points[i - 1]!, points[i]!, r)) return true;
  }
  return false;
}

/**
 * An SVG path through `points` with straight runs and rounded corners of
 * up to `radius`. A corner on a short run gets a smaller radius, so runs
 * never overlap.
 */
export function roundedPath(points: readonly Point[], radius = CORNER_R): string {
  if (points.length === 0) return "";
  const fmt = (n: number) => String(Math.round(n * 100) / 100);
  let d = `M${fmt(points[0]!.x)} ${fmt(points[0]!.y)}`;
  for (let i = 1; i < points.length - 1; i++) {
    const prev = points[i - 1]!;
    const at = points[i]!;
    const next = points[i + 1]!;
    const inLen = Math.hypot(at.x - prev.x, at.y - prev.y);
    const outLen = Math.hypot(next.x - at.x, next.y - at.y);
    const r = Math.min(radius, inLen / 2, outLen / 2);
    if (r <= 0) continue;
    const before = { x: at.x - ((at.x - prev.x) / inLen) * r, y: at.y - ((at.y - prev.y) / inLen) * r };
    const after = { x: at.x + ((next.x - at.x) / outLen) * r, y: at.y + ((next.y - at.y) / outLen) * r };
    d += ` L${fmt(before.x)} ${fmt(before.y)} Q${fmt(at.x)} ${fmt(at.y)} ${fmt(after.x)} ${fmt(after.y)}`;
  }
  const last = points[points.length - 1]!;
  return `${d} L${fmt(last.x)} ${fmt(last.y)}`;
}

/** Drop corners that do not turn, so a straight run is one segment. */
function simplify(points: readonly Point[]): Point[] {
  const out: Point[] = [];
  for (const p of points) {
    const prev = out[out.length - 1];
    if (prev && prev.x === p.x && prev.y === p.y) continue;
    const before = out[out.length - 2];
    if (before && prev && ((before.x === prev.x && prev.x === p.x) || (before.y === prev.y && prev.y === p.y))) out.pop();
    out.push(p);
  }
  return out;
}

/** What `orchestratorRoute` needs to know about one orchestrator. */
export interface RouteStart {
  at: Point;
  side: MapSide;
  /** The x of its own vertical channel between its column and the content. */
  channelX: number;
  /** Its place among all the orchestrators, 0 first, for its offsets in gutters and gaps. */
  lane: number;
  /** How many orchestrators share the gutters and gaps. */
  lanes: number;
}

/**
 * The offset of `lane` of `lanes` in a gap of `room` pixels: `step` apart
 * while they fit, squeezed evenly to fit the room past that. So every
 * orchestrator keeps its own line, though past about ten they sit less
 * than two pixels apart.
 */
export function laneOffset(lane: number, lanes: number, room: number, step: number): number {
  return lanes <= 1 ? 0 : lane * Math.min(step, room / (lanes - 1));
}

/** The space the map routes around: every region and group hull, with the hull of each region. */
export interface RouteObstacles {
  regions: readonly MapRegion[];
  hulls: readonly (MapHull & { shelfY: number })[];
  hullOf: ReadonlyMap<string, MapHull & { shelfY: number }>;
}

/**
 * The orthogonal route from an orchestrator to entry point `e` of
 * `region`. It leaves the orchestrator sideways into its channel, runs
 * along the channel, then goes in. It runs straight in along the header
 * line when nothing lies between the channel and the region on that line.
 * Otherwise it takes the gutter above the region's shelf, drops down the
 * inside edge of the region's group hull, and, when another region of the
 * group is in the way, follows the gap above the region's row and the gap
 * beside the region. The route never touches a region or hull other than
 * its target and the target's hull.
 */
export function orchestratorRoute(start: RouteStart, region: MapRegion, e: Entry, obstacles: RouteObstacles): Point[] {
  const hull = obstacles.hullOf.get(region.key);
  const others: Rect[] = [...obstacles.regions.filter((r) => r.key !== region.key), ...obstacles.hulls.filter((h) => h !== hull)];
  const left = start.side === "left";
  const dir = left ? 1 : -1;
  const out = { x: start.at.x + dir * ORCH_R, y: start.at.y };
  const head = [start.at, out, { x: start.channelX, y: start.at.y }];
  const direct = simplify([...head, { x: start.channelX, y: e.y }, { x: e.x, y: e.y }]);
  if (!polylineHits(direct, others) || !hull) return direct;

  // The gutter above a shelf has 16 px clear of the group labels; the hull's inside edge has 10.
  const gutterY = hull.shelfY - 20 - laneOffset(start.lane, start.lanes, 16, 4);
  const edgeInset = 3 + laneOffset(start.lane, start.lanes, 9, 2);
  const edgeX = left ? hull.x + edgeInset : hull.x + hull.w - edgeInset;
  const viaEdge = simplify([...head, { x: start.channelX, y: gutterY }, { x: edgeX, y: gutterY }, { x: edgeX, y: e.y }, { x: e.x, y: e.y }]);
  if (!polylineHits(viaEdge, others)) return viaEdge;

  // The gaps above a region's row and beside it are at least 14 px wide.
  const gap = 3 + laneOffset(start.lane, start.lanes, 9, 2);
  const rowGapY = region.y - gap;
  const besideX = left ? region.x - gap : region.x + region.w + gap;
  return simplify([
    ...head,
    { x: start.channelX, y: gutterY },
    { x: edgeX, y: gutterY },
    { x: edgeX, y: rowGapY },
    { x: besideX, y: rowGapY },
    { x: besideX, y: e.y },
    { x: e.x, y: e.y },
  ]);
}

/**
 * The lane an orchestrator takes into a region: its place among the
 * orchestrators, in model order, that have the region in scope or a worker
 * there. 0 when it has neither.
 */
export function laneOf(orchestratorId: string, region: MapRegion, orchestrators: readonly MapOrchestrator[]): number {
  const users = orchestrators.filter((o) => o.projects.includes(region.key) || region.list.some((s) => s.orchestratorId === o.id));
  return Math.max(0, users.findIndex((o) => o.id === orchestratorId));
}

/** The centre of the node with id `id` (see `nodeIds`), or null when it is not drawn. */
export function nodePoint(layout: MapLayout, id: string): Point | null {
  if (id.startsWith("session:")) return layout.sessions.get(id.slice("session:".length)) ?? null;
  if (id.startsWith("orch:")) return layout.orchestrators.get(id.slice("orch:".length)) ?? null;
  if (id.startsWith("cluster:")) return layout.clusters.get(id.slice("cluster:".length)) ?? null;
  return null;
}

/** The node that stands for a session: its own node, or its project's cluster when folded. */
export function nodeIdOf(layout: MapLayout, session: MapSession): string {
  return layout.sessions.has(session.id) ? nodeIds.session(session.id) : nodeIds.cluster(session.project);
}

/** Each orchestrator's channel and gutter lane, from its side and its place on that side. */
function routeStarts(model: MapModel, layout: MapLayout, sides: ReadonlyMap<string, MapSide>): Map<string, RouteStart> {
  const out = new Map<string, RouteStart>();
  for (const side of ["left", "right"] as const) {
    const onSide = model.orchestrators
      .filter((o) => sides.get(o.id) === side && layout.orchestrators.has(o.id))
      .sort((a, b) => layout.orchestrators.get(a.id)!.y - layout.orchestrators.get(b.id)!.y);
    onSide.forEach((o, i) => {
      const step = laneOffset(i, onSide.length, CHANNEL_ROOM, CHANNEL_STEP);
      out.set(o.id, {
        at: layout.orchestrators.get(o.id)!,
        side,
        channelX: side === "left" ? CHANNEL_LEFT + step : CHANNEL_RIGHT - step,
        lane: model.orchestrators.indexOf(o),
        lanes: model.orchestrators.length,
      });
    });
  }
  return out;
}

function routesFor(model: MapModel, layout: MapLayout, sides: ReadonlyMap<string, MapSide>, obstacles: RouteObstacles): MapRoute[] {
  const routes: MapRoute[] = [];
  const starts = routeStarts(model, layout, sides);
  const none = { points: [], target: null, dot: null };
  for (const o of model.orchestrators) {
    const start = starts.get(o.id);
    if (!start) continue;
    const oid = nodeIds.orchestrator(o.id);
    for (const r of layout.regions) {
      const members = r.list.filter((s) => s.orchestratorId === o.id);
      const inScope = o.projects.includes(r.key);
      if (!inScope && members.length === 0) continue;
      const e = entry(start.at, r, laneOf(o.id, r, model.orchestrators));
      const points = orchestratorRoute(start, r, e, obstacles);
      const d = roundedPath(points);
      const pid = nodeIds.project(r.key);
      if (inScope) {
        routes.push({ id: `beam:${o.id}:${r.key}`, kind: "beam", d, keys: [oid, pid], points, target: r.key, dot: { x: e.x, y: e.y }, width: 1.2, flow: false, ask: false });
      }
      if (members.length === 0) continue;
      routes.push({
        id: `trunk:${o.id}:${r.key}`,
        kind: "trunk",
        d,
        keys: [oid, pid],
        points,
        target: r.key,
        dot: null,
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
          ...none,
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
      points: [],
      target: null,
      dot: null,
      width: 1.3,
      flow: false,
      ask: false,
    });
  }
  return routes;
}

/**
 * Lay out `model`. `expanded` holds the project keys the user unfolded.
 * The map goes dense past DENSE_AT live sessions. The height grows to fit the
 * regions and the orchestrators, and is never below 640.
 */
export function layoutMap(model: MapModel, expanded: ReadonlySet<string>): MapLayout {
  const dense = model.sessions.filter((s) => s.activity !== "ended").length > DENSE_AT;
  const sized = sizeRegions(model, expanded, dense);
  const { blocks, bottom } = packBlocks(sized, model.groupOrder);
  const regions: MapRegion[] = sized.map(({ ox: _ox, oy: _oy, ...r }) => r);
  const { sessions, clusters } = placeNodes(regions, dense);
  const sides = chooseSides(model.orchestrators, regions);
  const orchestrators = placeOrchestrators(model, regions, bottom, sides);
  const orchBottom = Math.max(0, ...[...orchestrators.values()].map((p) => p.y + 70));
  const hulls = blocks.map((b) => ({ label: b.label, colour: b.colour, x: b.x, y: b.y, w: b.w, h: b.h, shelfY: b.shelfY }));
  const hullOf = new Map<string, (typeof hulls)[number]>();
  blocks.forEach((b, i) => b.regions.forEach((r) => hullOf.set(r.key, hulls[i]!)));
  const layout: MapLayout = {
    dense,
    width: VIEW_W,
    height: Math.max(MIN_HEIGHT, bottom + 40, orchBottom),
    regions,
    hulls: hulls.map(({ shelfY: _shelfY, ...h }) => h),
    sessions,
    clusters,
    orchestrators,
    routes: [],
  };
  layout.routes = routesFor(model, layout, sides, { regions, hulls, hullOf });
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
  if (s.activity === "paused") return "Paused";
  if (s.workStage === "review") return "In review";
  if (s.workStage === "mergeQueue") return s.activity === "working" ? "Merging" : "Ready to merge";
  if (s.activity === "working") {
    const n = s.subagents.length;
    return n > 0 ? `Working · ${n} subagent${n === 1 ? "" : "s"}` : "Working";
  }
  return s.activity === "onOthers" ? (s.queuePlace ?? "Waiting on others") : "Your turn";
}

/** Cut `s` to `n` characters, ending in an ellipsis when cut. */
export function truncate(s: string, n: number): string {
  return s.length > n ? `${s.slice(0, n - 1)}…` : s;
}

/** Characters a session's full label may use: about one node column (145 px at 11 px type). */
export const SESSION_LABEL_CHARS = 22;
/** Characters a session's short label on a dense map may use: one dense column (100 px). */
export const DENSE_LABEL_CHARS = 14;
/** Characters an external ref may use inside a session label. Refs come from any source, so their length is unknown. */
export const REF_LABEL_CHARS = 10;
/** Characters an orchestrator's name may use: the side margin the hubs sit in (about 180 px). */
export const ORCH_LABEL_CHARS = 26;

/**
 * Split a label's character budget between a session's external ref and
 * its title, so the label stays inside its node's column. The ref takes
 * at most `REF_LABEL_CHARS` and the space after it; the title takes the
 * rest. Returns the shortened parts; `ref` is null when there is none.
 */
export function sessionLabel(ref: string | null, title: string, budget: number): { ref: string | null; title: string } {
  if (ref === null) return { ref: null, title: truncate(title, budget) };
  const shortRef = truncate(ref, REF_LABEL_CHARS);
  return { ref: shortRef, title: truncate(title, Math.max(1, budget - shortRef.length - 1)) };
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
  { key: "waiting", label: "your turn", colour: "var(--success)" },
  { key: "onOthers", label: "on others", colour: "var(--on-others)" },
  { key: "onHold", label: "on hold", colour: "var(--on-hold)" },
  { key: "paused", label: "paused", colour: "var(--paused)" },
  { key: "ended", label: "ended", colour: "var(--text-muted)" },
];

/** The one bucket a cluster member counts in. */
function bucketOf(s: MapSession): string {
  if (s.activity === "working" || s.activity === "ended" || s.activity === "onHold" || s.activity === "paused" || s.activity === "onOthers") return s.activity;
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
    case "onOthers":
      return "var(--on-others)";
    case "onHold":
      return "var(--on-hold)";
    case "paused":
      return "var(--paused)";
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
