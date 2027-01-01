/**
 * The Git area's view logic: the wording of its header and rows, the
 * History filter, and which history rows are on screen. Pure, so it is
 * tested without rendering.
 */

import type { Branches, EntryKind, GitStatus, LocalBranch, Operation, RefKind, RefLabel, RemoteBranch, TagInfo } from "./gitTypes";

/** Characters of a commit hash the area shows. */
export const SHORT_HASH = 7;
/** Height of a one-line History row, in pixels. Every row has it unless text wraps, when it is the least a row takes. */
export const HISTORY_ROW_HEIGHT = 28;
/** Commits each History page asks for. */
export const HISTORY_PAGE = 200;
/**
 * How often the area reads the repository again while it shows, in
 * milliseconds. Focus and each visit read at once, so the interval only
 * catches changes made while the user watches.
 */
export const REFRESH_INTERVAL_MS = 30_000;

/** The area's tabs, in their usual order. */
export type GitTab = "changes" | "branches" | "remotes" | "history" | "stashes" | "tags" | "tools";
export const GIT_TABS: readonly { id: GitTab; label: string }[] = [
  { id: "changes", label: "Changes" },
  { id: "history", label: "History" },
  { id: "branches", label: "Branches" },
  { id: "remotes", label: "Remotes" },
  { id: "stashes", label: "Stashes" },
  { id: "tags", label: "Tags" },
  { id: "tools", label: "Tools" },
];

/**
 * The tabs in the order the tab bar shows them. With nothing to commit,
 * History comes first, since Changes has nothing in it.
 */
/** The tab the area opens on: Changes when there is something to commit, else History. */
export function openingGitTab(changes: number): GitTab {
  return changes > 0 ? "changes" : "history";
}

export function orderedGitTabs(changes: number): readonly { id: GitTab; label: string }[] {
  if (changes > 0) return GIT_TABS;
  const history = GIT_TABS.filter((t) => t.id === "history");
  const changesTab = GIT_TABS.filter((t) => t.id === "changes");
  return [...history, ...changesTab, ...GIT_TABS.filter((t) => t.id !== "history" && t.id !== "changes")];
}

export function shortHash(hash: string): string {
  return hash.slice(0, SHORT_HASH);
}

/** One letter for a change kind, as `git status` shows it. */
export const KIND_LETTER: Record<EntryKind, string> = {
  added: "A",
  modified: "M",
  deleted: "D",
  renamed: "R",
  copied: "C",
  typeChanged: "T",
  untracked: "?",
  conflicted: "!",
};

export const KIND_LABEL: Record<EntryKind, string> = {
  added: "Added",
  modified: "Modified",
  deleted: "Deleted",
  renamed: "Renamed",
  copied: "Copied",
  typeChanged: "Type changed",
  untracked: "New, not added to git",
  conflicted: "Conflicted",
};

export const KIND_CLASS: Record<EntryKind, string> = {
  added: "text-success",
  untracked: "text-success",
  copied: "text-success",
  modified: "text-warning",
  renamed: "text-warning",
  typeChanged: "text-warning",
  deleted: "text-danger",
  conflicted: "text-danger",
};

/** The files the Changes tab counts: every entry, a file staged and changed again counted once. */
export function changeCount(status: GitStatus): number {
  const paths = new Set<string>();
  for (const list of [status.conflicted, status.staged, status.unstaged, status.untracked]) {
    for (const entry of list) paths.add(entry.path);
  }
  return paths.size;
}

/** `seconds` ago as plain words, such as "just now", "4 minutes ago" or "3 days ago". */
export function agoText(seconds: number): string {
  if (seconds < 60) return "just now";
  const units: [number, string][] = [
    [60 * 60 * 24 * 365, "year"],
    [60 * 60 * 24 * 30, "month"],
    [60 * 60 * 24 * 7, "week"],
    [60 * 60 * 24, "day"],
    [60 * 60, "hour"],
    [60, "minute"],
  ];
  for (const [size, unit] of units) {
    const n = Math.floor(seconds / size);
    if (n >= 1) return `${n} ${unit}${n === 1 ? "" : "s"} ago`;
  }
  return "just now";
}

/** How long ago `iso` was, as plain words. Empty for a date that cannot be read. */
export function isoAgo(iso: string, nowMs: number): string {
  const then = new Date(iso).getTime();
  if (Number.isNaN(then)) return "";
  return agoText(Math.max(0, Math.floor((nowMs - then) / 1000)));
}

/** The header's last fetch line. */
export function fetchedText(lastFetchSecs: number | null, nowMs: number): string {
  if (lastFetchSecs === null) return "Never fetched";
  return `Fetched ${agoText(Math.max(0, Math.floor(nowMs / 1000) - lastFetchSecs))}`;
}

/** The header's branch text: the branch, a detached commit, or no commits yet. */
export function branchText(status: GitStatus): string {
  if (status.branch !== null) return status.branch;
  if (status.head !== null) return `Detached at ${shortHash(status.head)}`;
  return "No commits yet";
}

/** A branch's tracking state as one line, such as "origin/main · 2 to push · 3 to pull". */
export function trackText(track: Pick<LocalBranch, "upstream" | "upstreamGone" | "ahead" | "behind">): string {
  if (track.upstream === null) return "No upstream";
  if (track.upstreamGone) return `${track.upstream} · upstream gone`;
  const parts = [track.upstream];
  if ((track.ahead ?? 0) > 0) parts.push(`${track.ahead} to push`);
  if ((track.behind ?? 0) > 0) parts.push(`${track.behind} to pull`);
  if (parts.length === 1) parts.push("up to date");
  return parts.join(" · ");
}

/** The notice for an operation that stopped part way. */
export function operationText(operation: Operation): string {
  const name: Record<Operation, string> = { merge: "A merge", rebase: "A rebase", cherryPick: "A cherry-pick", revert: "A revert" };
  return `${name[operation]} is in progress.`;
}

// ── History filter ─────────────────────────────────────────────────────────────

/** The History filter's value: all branches, the current branch, or a full branch or tag ref. */
export type HistoryFilter = "all" | "current" | `refs/${string}`;

/** A branch or tag the filter can pick. `label` is what its row shows; `name` is the full name. */
export interface FilterChoice {
  value: HistoryFilter;
  label: string;
  name: string;
}

/** One row of the filter list: a choice, or a folder of branches that share a prefix, or of every tag. */
export type FilterEntry =
  | { kind: "choice"; choice: FilterChoice }
  | { kind: "folder"; id: string; label: string; holds: "branches" | "tags"; choices: FilterChoice[] };

/** A titled run of filter rows. The first section has no title. */
export interface FilterSection {
  title: string | null;
  entries: FilterEntry[];
}

/**
 * The filter's choices: all branches and the current branch, then local
 * branches, then each remote's branches, then the tags. Branches that share a
 * prefix sit in a folder, as in the Branches list, with the same folder ids.
 * The tags share one folder, as a repository can have thousands.
 */
export function filterSections(branches: Branches | null, tags: readonly TagInfo[] | null): FilterSection[] {
  const fixed: FilterEntry[] = [
    { kind: "choice", choice: { value: "all", label: "All branches", name: "All branches" } },
    { kind: "choice", choice: { value: "current", label: "Current branch", name: "Current branch" } },
  ];
  const sections: FilterSection[] = [{ title: null, entries: fixed }];
  const local = branches?.local ?? [];
  if (local.length > 0) {
    sections.push({ title: "Local branches", entries: filterEntries(groupByPrefix(local, (b) => b.name), (prefix) => `local:${prefix}`) });
  }
  for (const [remote, list] of byRemote(branches?.remote ?? [])) {
    sections.push({
      title: `Remote branches on ${remote}`,
      entries: filterEntries(groupByPrefix(list, withoutRemote), (prefix) => `remote:${remote}:${prefix}`),
    });
  }
  if (tags !== null && tags.length > 0) {
    const choices = tags.map((tag): FilterChoice => ({ value: tagRef(tag), label: tag.name, name: tag.name }));
    sections.push({ title: "Tags", entries: [{ kind: "folder", id: "tags", label: "All tags", holds: "tags", choices }] });
  }
  return sections;
}

function filterEntries<T extends { name: string; fullRef: string }>(entries: BranchListEntry<T>[], folderId: (prefix: string) => string): FilterEntry[] {
  const choice = (b: T, label: string): FilterChoice => ({ value: asRef(b.fullRef), label, name: b.name });
  return entries.map((entry) =>
    entry.kind === "branch"
      ? { kind: "choice", choice: choice(entry.item.branch, entry.item.branch.name) }
      : { kind: "folder", id: folderId(entry.prefix), label: `${entry.prefix}/`, holds: "branches", choices: entry.items.map((i) => choice(i.branch, i.label)) },
  );
}

/** The id of the folder that holds `filter`, a filter value or a full ref, or null when it is not in a folder. */
export function folderOf(sections: readonly FilterSection[], filter: string): string | null {
  for (const section of sections) {
    for (const entry of section.entries) {
      if (entry.kind === "folder" && entry.choices.some((c) => c.value === filter)) return entry.id;
    }
  }
  return null;
}

/** Remote branches grouped by remote, in the order the remotes first appear. */
export function byRemote(branches: readonly RemoteBranch[]): [string, RemoteBranch[]][] {
  const groups = new Map<string, RemoteBranch[]>();
  for (const branch of branches) groups.set(branch.remote, [...(groups.get(branch.remote) ?? []), branch]);
  return [...groups.entries()];
}

/** A remote branch's name without its remote, so `origin/claude/x` groups under `claude`. */
export function withoutRemote(branch: RemoteBranch): string {
  const lead = `${branch.remote}/`;
  return branch.name.startsWith(lead) ? branch.name.slice(lead.length) : branch.name;
}

function asRef(fullRef: string): HistoryFilter {
  return fullRef.startsWith("refs/") ? (`refs/${fullRef.slice(5)}` as const) : "all";
}

/** A tag's full ref, which is its filter value. */
export function tagRef(tag: Pick<TagInfo, "name">): `refs/tags/${string}` {
  return `refs/tags/${tag.name}`;
}

/** Whether `filter` is a tag. */
export function isTagFilter(filter: HistoryFilter): boolean {
  return filter.startsWith("refs/tags/");
}

/** What the filter button shows: a branch filter names the main branch it adds. */
export function filterLabel(filter: HistoryFilter, branches: Branches | null): string {
  if (filter === "all") return "All branches";
  if (filter === "current") return "Current branch";
  if (isTagFilter(filter)) return `Tag ${filter.slice("refs/tags/".length)}`;
  const branch = [...(branches?.local ?? []), ...(branches?.remote ?? [])].find((b) => b.fullRef === filter);
  const name = branch?.name ?? filter.replace(/^refs\/(heads|remotes)\//, "");
  const main = branches?.mainBranch ?? null;
  return main === null || filter === `refs/heads/${main}` ? name : `${name} and ${main}`;
}

/** The `git_log` arguments for `filter`. `branch` holds the full ref, also for a tag. */
export function filterArgs(filter: HistoryFilter): { scope: "all" | "current" | "branch" | "tag"; branch: string | null } {
  if (filter === "all" || filter === "current") return { scope: filter, branch: null };
  return { scope: isTagFilter(filter) ? "tag" : "branch", branch: filter };
}

/**
 * A signature of the repository's refs. When it changes, the loaded history
 * is out of date.
 */
export function refsSignature(status: GitStatus | null, branches: Branches | null): string {
  const heads = [...(branches?.local ?? []), ...(branches?.remote ?? [])].map((b) => `${b.fullRef}=${b.head}`).sort();
  return [status?.head ?? "", ...heads].join("\n");
}

// ── Windowing ─────────────────────────────────────────────────────────────────

/**
 * The rows to draw for a list of `count` rows of `rowHeight` pixels, seen
 * through a box `viewport` pixels high scrolled `scrollTop` pixels down.
 * `overscan` extra rows draw on each side so a fast scroll shows no gap.
 *
 * @returns the first row to draw and the row after the last one
 */
export function visibleRange(scrollTop: number, viewport: number, rowHeight: number, count: number, overscan = 8): { start: number; end: number } {
  if (count <= 0 || rowHeight <= 0) return { start: 0, end: 0 };
  const first = Math.floor(Math.max(0, scrollTop) / rowHeight);
  const shown = Math.ceil(Math.max(0, viewport) / rowHeight) + 1;
  const start = Math.max(0, Math.min(count, first - overscan));
  const end = Math.min(count, first + shown + overscan);
  return { start, end: Math.max(start, end) };
}

/** Whether the rows on screen come within `margin` rows of the end, so the next page should load. */
export function nearEnd(end: number, count: number, margin = 20): boolean {
  return count > 0 && end >= count - margin;
}

/** The top edge of each row and, last, the bottom of the list. A row not measured yet counts as one line. */
export function rowOffsets(rows: readonly { hash: string }[], heights: ReadonlyMap<string, number>): number[] {
  const offsets = [0];
  for (const [i, row] of rows.entries()) offsets.push(offsets[i]! + (heights.get(row.hash) ?? HISTORY_ROW_HEIGHT));
  return offsets;
}

/**
 * The index of the row that covers `y` pixels down the list, found by binary
 * search in `offsets`. Outside the list it is the first or last row, and -1
 * when the list is empty.
 */
export function rowAt(offsets: readonly number[], y: number): number {
  let low = 0;
  let high = offsets.length - 2;
  if (high < 0) return -1;
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    if (offsets[middle]! <= y) low = middle;
    else high = middle - 1;
  }
  return low;
}

/** As `visibleRange`, for rows of mixed heights whose edges are `offsets`. */
export function visibleRows(scrollTop: number, viewport: number, offsets: readonly number[], overscan = 8): { start: number; end: number } {
  const count = offsets.length - 1;
  if (count <= 0) return { start: 0, end: 0 };
  const start = Math.max(0, rowAt(offsets, scrollTop) - overscan);
  const end = Math.min(count, rowAt(offsets, scrollTop + Math.max(0, viewport)) + 1 + overscan);
  return { start, end };
}

/** One drawn row's natural sizes in pixels. 0 means the size is not known. */
export interface RowReading {
  hash: string;
  height: number;
  width: number;
  /** The width of the time and hash. They never shrink, so it does not depend on the layout chosen from it. */
  detailsWidth: number;
}

/** What each part of `MeasuredRows` was measured under. A part starts again when its key changes. */
export interface MeasureKeys {
  details: string;
  width: string;
  heights: string;
}

/** What the drawn rows have measured so far. */
export interface MeasuredRows {
  keys: MeasureKeys;
  heights: ReadonlyMap<string, number>;
  /** The widest row so far, without the tree. */
  width: number;
  /** The widest time and hash so far. */
  detailsWidth: number;
}

export const NOTHING_MEASURED: MeasuredRows = { keys: { details: "", width: "", heights: "" }, heights: new Map(), width: 0, detailsWidth: 0 };

/**
 * Adds readings to what is measured. Widths only grow and heights are kept
 * until their key changes. Returns `measured` itself when nothing changed,
 * so measuring again settles.
 */
export function addReadings(measured: MeasuredRows, keys: MeasureKeys, readings: readonly RowReading[]): MeasuredRows {
  const width = Math.max(measured.keys.width === keys.width ? measured.width : 0, ...readings.map((r) => r.width));
  const detailsWidth = Math.max(measured.keys.details === keys.details ? measured.detailsWidth : 0, ...readings.map((r) => r.detailsWidth));
  const known = measured.keys.heights === keys.heights ? measured.heights : NOTHING_MEASURED.heights;
  const changed = readings
    .filter((r) => r.height > 0)
    .map((r) => [r.hash, Math.max(HISTORY_ROW_HEIGHT, r.height)] as const)
    .filter(([hash, height]) => known.get(hash) !== height);
  const sameKeys = measured.keys.details === keys.details && measured.keys.width === keys.width && measured.keys.heights === keys.heights;
  if (sameKeys && width === measured.width && detailsWidth === measured.detailsWidth && changed.length === 0) return measured;
  return { keys, heights: changed.length === 0 ? known : new Map([...known, ...changed]), width, detailsWidth };
}

/** The widest the author may be in a History row, in pixels, with the dot after the name. */
const AUTHOR_MAX = 170;
/** An author narrower than this reads as a few letters, so it is hidden instead. */
const AUTHOR_MIN = 40;
/** Room kept for the message before the author starts to shrink. */
const MESSAGE_BESIDE_AUTHOR = 120;
/** The least room for the message that is still of use. */
const MESSAGE_MIN = 80;

/** Where a History row puts its author, time and hash. */
export interface MetaLayout {
  /** Whether they stay at the right of the row, beside the message. */
  beside: boolean;
  /** The widest the author may be. 0 hides it. */
  authorMax: number;
}

/**
 * Fits the author, time and hash in a list `boxWidth` pixels wide beside a
 * tree `tree` pixels wide. The author shrinks first and then hides, so the
 * time and hash, `detailsWidth` pixels with their padding, stay at the
 * right. They leave it only when even they would leave the message under
 * `MESSAGE_MIN` pixels. With three lanes and "2 weeks ago" that is a list
 * under about 270 pixels wide. An unmeasured list counts as wide.
 */
export function metaLayout(boxWidth: number, tree: number, detailsWidth: number): MetaLayout {
  const room = boxWidth - tree - detailsWidth;
  if (boxWidth <= 0) return { beside: true, authorMax: AUTHOR_MAX };
  if (room < MESSAGE_MIN) return { beside: false, authorMax: AUTHOR_MAX };
  const author = Math.min(AUTHOR_MAX, Math.floor(room - MESSAGE_BESIDE_AUTHOR));
  return { beside: true, authorMax: author < AUTHOR_MIN ? 0 : author };
}

/** Pixels between the tree's lanes, and from its edge to the first lane. */
export const LANE_GAP = 14;
export const LANE_PAD = 10;
/** The most of the list's width the tree may take. */
const TREE_MAX_SHARE = 0.4;

/** The width of a tree of `lanes` lanes. */
export function treeWidth(lanes: number, gap: number): number {
  return LANE_PAD * 2 + Math.max(0, lanes - 1) * gap;
}

/**
 * Pixels between lanes in a list `boxWidth` pixels wide. The tree stays in
 * view at the left, so a history with many lanes would cover the messages.
 * Its lanes move closer together instead, so every lane still shows.
 */
export function laneGap(lanes: number, boxWidth: number): number {
  if (lanes <= 1 || boxWidth <= 0) return LANE_GAP;
  return Math.min(LANE_GAP, Math.max(1, (boxWidth * TREE_MAX_SHARE - LANE_PAD * 2) / (lanes - 1)));
}

// ── Ref labels ────────────────────────────────────────────────────────────────

/** The text of a ref label in a History row. */
export function refText(kind: RefKind, name: string, head: boolean): string {
  if (head && kind === "branch") return `HEAD → ${name}`;
  return name;
}

/**
 * The local branches at a commit that can be merged into the current
 * branch `current`. None when HEAD is detached, since a merge needs a
 * branch to land on. Remote branches are left out: the engine merges
 * local branches only.
 */
export function mergeableBranches(refs: readonly RefLabel[], current: string | null): string[] {
  if (current === null) return [];
  return refs.filter((r) => r.kind === "branch" && r.name !== current).map((r) => r.name);
}

/** Whether a branch name is one an Automatic session made. */
export function isSessionBranch(name: string, branches: Branches | null): boolean {
  return branches?.local.some((b) => b.name === name && b.sessionWorktree) ?? false;
}

// ── Branch groups ─────────────────────────────────────────────────────────────

/** A branch in a list, with the name its row shows. Inside a group the prefix is left off. */
export interface ListedBranch<T> {
  branch: T;
  label: string;
}

/** One entry of a branch list: a branch on its own, or the branches that share a prefix. */
export type BranchListEntry<T> = { kind: "branch"; item: ListedBranch<T> } | { kind: "group"; prefix: string; items: ListedBranch<T>[] };

/**
 * Groups branches by the part of the name before the first "/". Branches
 * without a "/", and any prefix only one branch uses, stay on their own,
 * first and in the order given. Groups follow, sorted by prefix, with their
 * branches in the order given. `nameOf` gives the name to group by, so a
 * remote branch can be grouped without its remote.
 */
export function groupByPrefix<T>(branches: readonly T[], nameOf: (branch: T) => string): BranchListEntry<T>[] {
  const groups = new Map<string, ListedBranch<T>[]>();
  const single: T[] = [];
  for (const branch of branches) {
    const name = nameOf(branch);
    const slash = name.indexOf("/");
    if (slash <= 0 || slash === name.length - 1) {
      single.push(branch);
      continue;
    }
    const prefix = name.slice(0, slash);
    groups.set(prefix, [...(groups.get(prefix) ?? []), { branch, label: name.slice(slash + 1) }]);
  }
  const lone = new Set(single);
  for (const items of groups.values()) if (items.length === 1) lone.add(items[0]!.branch);
  const entries: BranchListEntry<T>[] = branches.filter((b) => lone.has(b)).map((branch) => ({ kind: "branch", item: { branch, label: nameOf(branch) } }));
  const shared = [...groups.entries()].filter(([, items]) => items.length > 1).sort(([a], [b]) => a.localeCompare(b));
  for (const [prefix, items] of shared) entries.push({ kind: "group", prefix, items });
  return entries;
}

/** The stored list of open branch groups. Anything but a list of strings means none are open. */
export function parseOpenGroups(raw: string | null): string[] {
  if (raw === null) return [];
  try {
    const value: unknown = JSON.parse(raw);
    return Array.isArray(value) ? value.filter((v): v is string => typeof v === "string") : [];
  } catch (err) {
    if (!(err instanceof SyntaxError)) throw err;
    // A damaged value only loses which groups were open.
    return [];
  }
}
