import { useCallback, useEffect, useMemo, useRef, useState, type Dispatch, type MutableRefObject, type SetStateAction } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Check, Copy, PanelLeft, Search, X } from "lucide-react";
import DiffBodyView from "../../../utilities/agent-sessions/changes/DiffBodyView";
import { layoutLanes, type LaneRow, type LaneSegment } from "./lanes";
import {
  parseBranches,
  parseCommitDetail,
  parseGitFileDiff,
  parseLogPage,
  parseTags,
  type Branches,
  type CommitDetail,
  type GitStatus,
  type LocalBranch,
  type LogCommit,
  type RefLabel,
} from "./gitTypes";
import {
  filterArgs,
  filterLabel,
  HISTORY_PAGE,
  isoAgo,
  isSessionBranch,
  isTagFilter,
  KIND_CLASS,
  KIND_LETTER,
  LANE_GAP,
  LANE_PAD,
  mergeableBranches,
  nearEnd,
  refsSignature,
  refText,
  shortHash,
  tagRef,
  type HistoryFilter,
} from "./logic";
import { Box, EmptyLine, ErrorLine, LoadingLine, Pill, SectionHead } from "./parts";
import { repositoryArgs, useRepository } from "./repository";
import { errorText, readValue, useGitRead } from "./useGitRead";
import { NewBranchForm, NewTagForm } from "./RefTabs";
import { useGitWrite } from "./useGitWrite";
import { ActionButton } from "./writeParts";
import { IntegratePanel, PickPanel } from "./OperationViews";
import { BranchPanel, focusLost, type BranchRows } from "./BranchPanel";
import { BranchFormView, type BranchForm } from "./branchActions";
import type { GitLinks } from "./links";
import { PaneDivider, usePaneWidth, type PaneLimits } from "./paneWidth";
import { useTextWrap } from "./textWrap";
import { useCommitRows } from "./useCommitRows";

/** The most commits one read asks for, as the engine caps a page. */
const MAX_READ = 500;
/** Lane colours, as theme colours, picked by a lane's colour index. */
const LANE_COLORS = ["var(--brand)", "var(--success)", "var(--warning)", "var(--icon-skill)", "var(--icon-mcp)", "var(--icon-rule)", "var(--danger)", "var(--icon-agent)"];
/** Wait after the last key press before the find text applies, in milliseconds. */
const FIND_DELAY_MS = 300;
/**
 * The detail pane. Its first width fits a 72-column commit body at 12px with
 * the pane's padding and scrollbar, so git's hard line breaks are the only
 * breaks.
 */
export const DETAIL_PANE: PaneLimits = { storageKey: "automatic.git.historyDetailWidth", initial: 520, min: 280, maxShare: 0.6, side: "right" };
const BRANCH_PANE: PaneLimits = { storageKey: "automatic.git.historyBranchesWidth", initial: 230, min: 170, maxShare: 0.35, side: "left" };
/** Holds "false" while the branch panel is hidden. */
const BRANCHES_SHOWN_KEY = "automatic.git.historyBranchesShown";

type ViewMode = "tree" | "list";

/** The form open under a commit's actions in the detail pane. */
type DetailForm = { kind: "branch" | "tag" | "cherryPick" | "revert" } | { kind: "merge"; branch: string } | null;

function sameForm(a: DetailForm, b: DetailForm): boolean {
  if (a === null || b === null) return a === b;
  if (a.kind === "merge" || b.kind === "merge") return a.kind === "merge" && b.kind === "merge" && a.branch === b.branch;
  return a.kind === b.kind;
}

/** The form open above the history: the New branch form, or one for the local branch `ref`, a full ref. */
type TopForm = { kind: "new" } | { kind: "branch"; ref: string; form: BranchForm } | null;

/** The loaded history: every page so far. */
interface History {
  commits: LogCommit[];
  hasMore: boolean;
  capped: boolean;
  loading: boolean;
  error: string | null;
}

const EMPTY_HISTORY: History = { commits: [], hasMore: false, capped: false, loading: true, error: null };

export function laneColor(index: number): string {
  return LANE_COLORS[index % LANE_COLORS.length]!;
}

/**
 * The History tab: the branches and tags, a List or Tree of the chosen one's
 * commits, a find box and, once a commit is chosen, its detail. Only the rows on screen draw, and the
 * next page loads as the list nears its end. The loaded pages read again
 * when a branch or HEAD moves.
 */
export default function HistoryTab({ projectKey, status, tick, links }: { projectKey: string; status: GitStatus; tick: number; links: GitLinks }) {
  const branchesRead = useGitRead("git_branches", { project: projectKey }, parseBranches, projectKey, tick);
  const branches = readValue(branchesRead);
  const tagsRead = useGitRead("git_tags", { project: projectKey }, parseTags, projectKey, tick);
  const [mode, setMode] = useState<ViewMode>("tree");
  const [filter, setFilter] = useState<HistoryFilter>("all");
  const [findInput, setFindInput] = useState("");
  const [find, setFind] = useState<string | null>(null);
  const [history, setHistory] = useState<History>(EMPTY_HISTORY);
  const repository = useRepository();
  const [selected, setSelected] = useState<string | null>(null);
  const topForm = useTopForm(branches, setFilter);
  const request = useRef(0);
  const loadedCount = useRef(0);
  loadedCount.current = history.commits.length;

  useEffect(() => {
    const timer = setTimeout(() => setFind(findInput.trim() === "" ? null : findInput.trim()), FIND_DELAY_MS);
    return () => clearTimeout(timer);
  }, [findInput]);

  const load = useCallback(
    (skip: number, limit: number, replace: boolean) => {
      const id = ++request.current;
      setHistory((h) => ({ ...h, loading: true, error: null }));
      const { scope, branch } = filterArgs(filter);
      invoke<unknown>("git_log", { project: projectKey, ...repositoryArgs(repository), scope, branch, find, skip, limit })
        .then((reply) => {
          if (id !== request.current) return;
          const page = parseLogPage(reply);
          if (page === null) {
            setHistory({ ...EMPTY_HISTORY, loading: false });
            return;
          }
          setHistory((h) => ({
            commits: replace ? page.commits : [...h.commits, ...page.commits],
            hasMore: page.hasMore,
            capped: page.capped,
            loading: false,
            error: null,
          }));
        })
        .catch((error: unknown) => {
          if (id === request.current) setHistory((h) => ({ ...h, loading: false, error: errorText(error) }));
        });
    },
    [projectKey, repository, filter, find],
  );

  // Read from the start when the filter, find text or refs change, keeping as many commits as were loaded.
  const signature = refsSignature(status, branches);
  const shownTag = isTagFilter(filter) ? readValue(tagsRead)?.find((t) => tagRef(t) === filter) : undefined;
  // A tag can move, or be deleted in the Tags tab or a terminal.
  const shownTagTarget = shownTag?.target ?? null;
  const tagGone = isTagFilter(filter) && tagsRead.status === "loaded" && shownTag === undefined;
  useEffect(() => {
    if (tagGone) setFilter("all");
  }, [tagGone]);
  const lastQuery = useRef("");
  const branchesReady = branchesRead.status !== "loading";
  useEffect(() => {
    // Wait for the branches, so the first read is not repeated when they arrive.
    if (!branchesReady) return;
    const query = `${projectKey}\n${filter}\n${find ?? ""}`;
    const sameQuery = query === lastQuery.current;
    lastQuery.current = query;
    const keep = sameQuery ? Math.min(MAX_READ, Math.max(HISTORY_PAGE, loadedCount.current)) : HISTORY_PAGE;
    if (!sameQuery) setHistory(EMPTY_HISTORY);
    load(0, keep, true);
  }, [load, projectKey, filter, find, signature, shownTagTarget, branchesReady]);

  const loadMore = useCallback(() => {
    if (history.loading || !history.hasMore) return;
    load(history.commits.length, HISTORY_PAGE, false);
  }, [history.loading, history.hasMore, history.commits.length, load]);

  const [branchesShown, toggleBranches] = useBranchesShown();
  const areaRef = useRef<HTMLDivElement | null>(null);
  const commitsRef = useRef<HTMLDivElement | null>(null);
  const branchPane = usePaneWidth(areaRef, BRANCH_PANE);
  const detailPane = usePaneWidth(commitsRef, DETAIL_PANE);
  const tree = mode === "tree" && find === null;
  const layout = useMemo(() => (tree ? layoutLanes(history.commits, status.head) : null), [tree, history.commits, status.head]);
  const byHash = useMemo(() => new Map(history.commits.map((c, i) => [c.hash, i])), [history.commits]);
  const scrollTo = useRef<((index: number) => void) | null>(null);
  const selectCommit = (hash: string) => {
    setSelected(hash);
    const index = byHash.get(hash);
    if (index !== undefined) scrollTo.current?.(index);
  };
  /** Hide the detail pane. Focus goes to the commit's row, when it is drawn, as the close button is about to go. */
  const closeDetail = () => {
    commitsRef.current?.querySelector<HTMLElement>('li[data-hash] button[aria-current="true"]')?.focus({ preventScroll: true });
    setSelected(null);
  };

  return (
    <div className="flex flex-col min-h-0 h-full gap-3">
      <div className="flex items-center gap-2 flex-wrap">
        <button
          type="button"
          aria-label="Branch list"
          aria-pressed={branchesShown}
          title={branchesShown ? "Hide the branches and tags" : "Show the branches and tags"}
          onClick={toggleBranches}
          className={`flex h-7 w-7 items-center justify-center rounded-md border border-border-strong/50 hover:bg-surface-hover hover:text-text-base ${branchesShown ? "bg-bg-input text-text-base" : "text-text-muted"}`}
        >
          <PanelLeft size={13} aria-hidden="true" />
        </button>
        <div role="group" aria-label="History view" className="flex h-7 items-stretch rounded-md border border-border-strong/50 bg-bg-input p-0.5">
          {(["list", "tree"] as const).map((m) => (
            <button
              key={m}
              type="button"
              aria-pressed={mode === m}
              onClick={() => setMode(m)}
              className={`rounded px-2.5 text-[11.5px] font-medium ${mode === m ? "bg-bg-sidebar text-text-base shadow-sm" : "text-text-muted hover:text-text-base"}`}
            >
              {m === "list" ? "List" : "Tree"}
            </button>
          ))}
        </div>
        <label className="flex items-center gap-1.5 h-7 px-2 min-w-[220px] flex-1 max-w-sm rounded-md border border-border-strong/50 bg-bg-input text-text-muted focus-within:border-brand/60">
          <Search size={12} aria-hidden="true" />
          <input
            type="search"
            value={findInput}
            onChange={(e) => setFindInput(e.target.value)}
            placeholder="Find a commit, author or file"
            aria-label="Find a commit, author or file"
            maxLength={200}
            className="flex-1 min-w-0 bg-transparent text-[12px] text-text-base placeholder:text-text-muted focus:outline-none"
          />
        </label>
        <span className="flex-1" />
        {filter !== "all" && <span className="min-w-0 truncate text-[11px] text-text-base">{filterLabel(filter, branches)}</span>}
        <span className="text-[11px] text-text-muted">{countText(history, mode === "tree" && find !== null)}</span>
      </div>
      {topForm.creating && <NewBranchForm branches={branches} start={null} onDone={topForm.closeNew} />}
      {topForm.open !== null && (
        <div
          key={`${topForm.open.branch.fullRef} ${topForm.open.form.kind === "integrate" ? topForm.open.form.action : topForm.open.form.kind}`}
          ref={topForm.box}
          data-branch={topForm.open.branch.fullRef}
          tabIndex={-1}
          onKeyDown={(e) => e.key === "Escape" && topForm.close()}
          // A preview can list any number of conflicts, so it scrolls and leaves the history half the height.
          className="max-h-1/2 shrink-0 overflow-y-auto custom-scrollbar focus:outline-none"
        >
          <BranchFormView
            projectKey={projectKey}
            branch={topForm.open.branch}
            form={topForm.open.form}
            onClose={topForm.close}
            onRenamed={topForm.renamed}
            onDeleted={topForm.deleted}
          />
        </div>
      )}
      {history.error !== null && <ErrorLine>Could not read the history: {history.error}</ErrorLine>}
      <div ref={areaRef} className="flex flex-1 min-h-0">
        {branchesShown && (
          <>
            <div className="min-h-0 flex shrink-0" style={{ width: branchPane.width }}>
              <BranchPanel
                projectKey={projectKey}
                read={branchesRead}
                tagsRead={tagsRead}
                tick={tick}
                current={status.branch}
                links={links}
                value={filter}
                onChange={setFilter}
                onNewBranch={topForm.toggleNew}
                onForm={topForm.openFor}
                onDeleted={topForm.deletedInMenu}
                rowsRef={topForm.rows}
              />
            </div>
            <PaneDivider label="Resize branches" pane={branchPane} />
          </>
        )}
        <div ref={commitsRef} className="flex flex-1 min-w-0 min-h-0">
          <Box className="min-h-0 min-w-0 flex-1 flex flex-col">
            {history.commits.length === 0 ? (
              history.loading ? (
                <LoadingLine>Reading the history</LoadingLine>
              ) : (
                <EmptyLine>{find === null ? "No commits yet." : "No commits match."}</EmptyLine>
              )
            ) : (
              <CommitRows
                commits={history.commits}
                layout={layout?.rows ?? null}
                laneWidth={layout?.width ?? 0}
                head={status.head}
                branches={branches}
                selected={selected}
                onSelect={setSelected}
                onJump={selectCommit}
                onNearEnd={loadMore}
                scrollToRef={scrollTo}
              />
            )}
          </Box>
          {selected !== null && (
            <>
              <PaneDivider label="Resize commit details" pane={detailPane} />
              <div className="min-h-0 flex shrink-0" style={{ width: detailPane.width }}>
                <Box className="min-h-0 flex-1 flex flex-col">
                  <div className="flex shrink-0 items-center justify-between gap-2 border-b border-border-strong/40 py-1.5 pl-3 pr-1.5">
                    <span className="text-[10.5px] font-semibold uppercase tracking-wider text-text-muted">Commit</span>
                    <button
                      type="button"
                      aria-label="Close commit details"
                      title="Close"
                      onClick={closeDetail}
                      className="flex h-6 w-6 items-center justify-center rounded-md text-text-muted hover:bg-surface-hover hover:text-text-base"
                    >
                      <X size={13} aria-hidden="true" />
                    </button>
                  </div>
                  <div className="min-h-0 flex-1 overflow-y-auto custom-scrollbar">
                    <CommitDetailPane projectKey={projectKey} hash={selected} commits={history.commits} status={status} onSelect={selectCommit} />
                  </div>
                </Box>
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
}

/**
 * The one form open above the history. A branch's form takes focus when it
 * opens and gives it back to the branch's row when it closes, unless the
 * user has moved focus elsewhere. It closes when its branch is gone, once
 * no action runs: a refresh can see a rename or delete before its reply
 * arrives, and the reply decides where the filter and focus go. A
 * rename or delete moves the history's filter off the old ref at once, so
 * the history is not read for a branch that no longer exists.
 */
function useTopForm(branches: Branches | null, setFilter: Dispatch<SetStateAction<HistoryFilter>>) {
  const { running } = useGitWrite();
  const [form, setForm] = useState<TopForm>(null);
  const box = useRef<HTMLDivElement>(null);
  const rows = useRef<BranchRows>(null);
  const ref = form?.kind === "branch" ? form.ref : null;
  const branch = ref === null ? undefined : branches?.local.find((b) => b.fullRef === ref);

  /** Whether focus is lost, on the row of the branch `of`, or in its form. Otherwise the user has put it elsewhere. */
  const focusIsOurs = (of: string): boolean => {
    const active = document.activeElement;
    return focusLost() || (active instanceof HTMLElement && active.dataset.row === of) || (box.current?.dataset.branch === of && box.current.contains(active));
  };
  /** Close the form of the branch `of`, if it is the one open. `next` moves focus when that is still ours. */
  const finish = (of: string, next: (rows: BranchRows) => void) => {
    const ours = focusIsOurs(of);
    setForm((f) => (f?.kind === "branch" && f.ref === of ? null : f));
    if (ours && rows.current !== null) next(rows.current);
  };
  const moved = (from: string, to: string, filter: HistoryFilter) => {
    setFilter((f) => (f === from ? filter : f));
    finish(from, (r) => r.follow(from, to));
  };

  /** Focus the form's name field, or the form itself when it has none. */
  const focusForm = () => (box.current?.querySelector<HTMLElement>('input[type="text"]') ?? box.current)?.focus();

  // Runs only when a form opens, is picked again or closes. A new rename form's name field has focus already.
  useEffect(() => {
    if (ref !== null && box.current?.contains(document.activeElement) === false && focusIsOurs(ref)) focusForm();
  }, [form]);
  // A button that git turned off while it ran can lose focus, and Escape with it.
  useEffect(() => {
    if (running === null && focusLost()) focusForm();
  }, [running]);
  const gone = ref !== null && branch === undefined && running === null;
  useEffect(() => {
    if (gone) finish(ref, (r) => r.focus(ref));
  }, [gone, ref]);

  return {
    box,
    rows,
    creating: form?.kind === "new",
    /** The branch form to draw, or null. */
    open: form?.kind === "branch" && branch !== undefined ? { branch, form: form.form } : null,
    toggleNew: () => setForm(form?.kind === "new" ? null : { kind: "new" }),
    closeNew: () => setForm((f) => (f?.kind === "new" ? null : f)),
    openFor: (of: LocalBranch, next: BranchForm) => setForm({ kind: "branch", ref: of.fullRef, form: next }),
    close: () => ref !== null && finish(ref, (r) => r.focus(ref)),
    renamed: (to: string) => ref !== null && moved(ref, `refs/heads/${to}`, `refs/heads/${to}`),
    deleted: () => ref !== null && moved(ref, ref, "all"),
    deletedInMenu: (of: LocalBranch) => moved(of.fullRef, of.fullRef, "all"),
  };
}

/** Whether the branch panel shows, saved on this machine. It shows until the user hides it. */
function useBranchesShown(): [boolean, () => void] {
  const [shown, setShown] = useState(() => {
    try {
      return localStorage.getItem(BRANCHES_SHOWN_KEY) !== "false";
    } catch {
      // Storage can be unavailable; the panel shows.
      return true;
    }
  });
  const toggle = () => {
    setShown(!shown);
    try {
      localStorage.setItem(BRANCHES_SHOWN_KEY, String(!shown));
    } catch {
      // Storage can be unavailable; the choice still applies for this visit.
    }
  };
  return [shown, toggle];
}

/** The line above the list: how many commits show, and why no more load. */
export function countText(history: Pick<History, "commits" | "hasMore" | "capped" | "loading">, treeOffForFind: boolean): string {
  const n = history.commits.length.toLocaleString();
  const parts = [`Showing ${n}`];
  if (history.hasMore) parts.push("loads more as you scroll");
  else if (history.capped) parts.push("older commits are not shown");
  if (treeOffForFind) parts.push("tree hidden while finding");
  return parts.join(" · ");
}

interface CommitRowsProps {
  commits: LogCommit[];
  layout: LaneRow[] | null;
  laneWidth: number;
  head: string | null;
  branches: Branches | null;
  selected: string | null;
  onSelect: (hash: string) => void;
  /** Choose a commit and scroll the list to it. */
  onJump: (hash: string) => void;
  onNearEnd: () => void;
  scrollToRef: MutableRefObject<((index: number) => void) | null>;
}

/**
 * The commit rows, drawn only where they are on screen. While text does not
 * wrap, the whole list scrolls sideways under the tree at the left and the
 * author, time and hash at the right. While it wraps, rows grow instead.
 */
function CommitRows({ commits, layout, laneWidth, head, branches, selected, onSelect, onJump, onNearEnd, scrollToRef }: CommitRowsProps) {
  const wrap = useTextWrap();
  const rows = useCommitRows({ commits, lanes: layout === null ? null : laneWidth, wrap, scrollToRef });
  const { start, end } = rows.range;
  useEffect(() => {
    if (nearEnd(end, commits.length)) onNearEnd();
  }, [end, commits.length, onNearEnd]);

  // In a list too narrow to keep even the time and hash beside the message,
  // they go under it when text wraps, and scroll with it when not.
  const metaPinned = !wrap && rows.metaBeside;
  const metaBelow = wrap && !rows.metaBeside;
  const now = Date.now();
  return (
    <div
      ref={rows.box}
      onScroll={rows.onScroll}
      // The list keeps its own place when rows change height, so the browser must not adjust it too.
      // The scrollbar always keeps its room. If it came and went with the rows' heights, it would change the
      // width those heights depend on.
      // No elastic bounce at the ends: a scroll position outside the list would move the rows against it.
      className={`isolate flex-1 min-h-0 overflow-y-scroll overscroll-y-none custom-scrollbar [&::-webkit-scrollbar-corner]:bg-transparent [overflow-anchor:none] ${wrap ? "overflow-x-hidden" : "overflow-x-auto"}`}
      // Focus moved by the keyboard stops clear of the pinned cells.
      style={wrap ? undefined : { scrollPaddingLeft: rows.tree, scrollPaddingRight: metaPinned ? rows.metaWidth : 0 }}
    >
      <ul aria-label="Commits" className="relative" style={{ height: rows.offsets[commits.length], minWidth: rows.contentWidth }}>
        {commits.slice(start, end).map((commit, offset) => {
          const index = start + offset;
          const top = rows.offsets[index]!;
          const height = rows.offsets[index + 1]! - top;
          const isSelected = commit.hash === selected;
          const lane = layout?.[index];
          const meta = (
            <span
              ref={rows.observe}
              data-cell="meta"
              title={`${commit.author}, ${new Date(commit.timestamp).toLocaleString()}`}
              className={`flex items-center text-[11px] text-text-muted whitespace-nowrap ${
                metaBelow ? "w-max max-w-full flex-wrap gap-y-0.5" : "shrink-0 self-stretch pl-2 pr-3"
              } ${metaPinned ? "sticky right-0 z-10 bg-inherit" : ""}`}
            >
              {rows.authorMax > 0 && (
                <span className="flex min-w-0" style={{ maxWidth: rows.authorMax }}>
                  <span className="truncate">{commit.author}</span>
                  <span className="whitespace-pre"> · </span>
                </span>
              )}
              <span data-cell="details" className="flex shrink-0 items-center gap-2">
                <span>{isoAgo(commit.timestamp, now)}</span>
                <span className="font-mono">{shortHash(commit.hash)}</span>
              </span>
            </span>
          );
          return (
            <li
              key={commit.hash}
              data-hash={commit.hash}
              onClick={() => onSelect(commit.hash)}
              // The pinned cells inherit this background to cover the text that scrolls under them, so it must be opaque.
              className={`absolute inset-x-0 flex items-center text-[12px] cursor-default ${isSelected ? "bg-bg-sidebar" : "bg-bg-input hover:bg-surface-hover"}`}
              style={{ top: top + rows.shift, height }}
            >
              {lane !== undefined && (
                <span className={`shrink-0 ${wrap ? "" : "sticky left-0 z-10 bg-inherit"}`}>
                  <TreeCell row={lane} width={rows.tree} height={height} gap={rows.gap} head={commit.hash === head} />
                </span>
              )}
              <span
                ref={rows.observe}
                data-cell="text"
                className={`flex items-center gap-x-2 ${layout === null ? "pl-3" : "pl-2"} ${wrap ? "min-w-0 flex-1 flex-wrap gap-y-0.5 py-[5px]" : "h-full shrink-0"} ${metaBelow ? "pr-3" : ""}`}
              >
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    onSelect(commit.hash);
                  }}
                  aria-current={isSelected ? "true" : undefined}
                  className={`text-left text-text-base focus:outline-none focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-brand/50 ${
                    wrap ? "min-w-0 wrap-anywhere" : "h-full whitespace-nowrap"
                  }`}
                >
                  {commit.subject}
                </button>
                {commit.refs.length > 0 && (
                  <span className={`flex items-center gap-1.5 ${wrap ? "min-w-0 flex-wrap" : ""}`}>
                    {commit.refs.map((ref) => (
                      <RefChip
                        key={ref.fullRef}
                        ref_={ref}
                        session={ref.kind === "branch" && isSessionBranch(ref.name, branches)}
                        wrap={wrap}
                        onJump={() => onJump(commit.hash)}
                      />
                    ))}
                  </span>
                )}
                {metaBelow && meta}
              </span>
              {!metaBelow && (
                <>
                  {!wrap && <span className="flex-1" />}
                  {meta}
                </>
              )}
            </li>
          );
        })}
      </ul>
    </div>
  );
}

const REF_CLASS: Record<RefLabel["kind"], string> = {
  head: "bg-brand/15 text-brand",
  branch: "bg-bg-sidebar text-text-base",
  remote: "border border-border-strong/60 text-text-muted",
  tag: "bg-warning/15 text-warning",
  other: "border border-border-strong/60 text-text-muted",
};

/** A ref label. Clicking it chooses its commit and scrolls the list to it. While text wraps it also stays inside a narrow row. */
function RefChip({ ref_, session, wrap, onJump }: { ref_: RefLabel; session: boolean; wrap: boolean; onJump: () => void }) {
  return (
    <>
      <button
        type="button"
        title={`${ref_.fullRef}. Show this commit.`}
        onClick={(e) => {
          e.stopPropagation();
          onJump();
        }}
        className={`shrink-0 ${wrap ? "max-w-[min(200px,100%)]" : "max-w-[200px]"} truncate px-1.5 py-px rounded font-mono text-[10.5px] hover:underline ${ref_.head ? REF_CLASS.head : REF_CLASS[ref_.kind]}`}
      >
        {refText(ref_.kind, ref_.name, ref_.head)}
      </button>
      {session && <Pill tone="info">session</Pill>}
    </>
  );
}

function laneX(lane: number, gap: number): number {
  return LANE_PAD + lane * gap;
}

/** The path of one half-row line. `top` runs from the row's top edge to its middle. */
export function segmentPath(segment: LaneSegment, half: "top" | "bottom", height: number, gap: number = LANE_GAP): string {
  const x1 = laneX(segment.from, gap);
  const x2 = laneX(segment.to, gap);
  const [y1, y2] = half === "top" ? [0, height / 2] : [height / 2, height];
  if (x1 === x2) return `M ${x1} ${y1} L ${x2} ${y2}`;
  return `M ${x1} ${y1} C ${x1} ${y2}, ${x2} ${y1}, ${x2} ${y2}`;
}

/** One row of the tree: its lines and the commit's dot. A merge is a hollow dot; HEAD has a ring. */
function TreeCell({ row, width, height: h, gap, head }: { row: LaneRow; width: number; height: number; gap: number; head: boolean }) {
  const cx = laneX(row.lane, gap);
  const color = laneColor(row.color);
  return (
    <svg width={width} height={h} viewBox={`0 0 ${width} ${h}`} aria-hidden="true" className="block">
      {row.top.map((s, i) => (
        <path key={`t${i}`} d={segmentPath(s, "top", h, gap)} stroke={laneColor(s.color)} strokeWidth={2} fill="none" />
      ))}
      {row.bottom.map((s, i) => (
        <path key={`b${i}`} d={segmentPath(s, "bottom", h, gap)} stroke={laneColor(s.color)} strokeWidth={2} fill="none" />
      ))}
      {row.merge ? (
        <circle cx={cx} cy={h / 2} r={4} fill="var(--bg-input)" stroke={color} strokeWidth={2} />
      ) : (
        <circle cx={cx} cy={h / 2} r={4} fill={color} />
      )}
      {head && <circle cx={cx} cy={h / 2} r={7} fill="none" stroke={color} strokeOpacity={0.5} strokeWidth={1.5} />}
    </svg>
  );
}

/** The chosen commit's detail: message, author, parents and files, and a file's diff. */
function CommitDetailPane({
  projectKey,
  hash,
  commits,
  status,
  onSelect,
}: {
  projectKey: string;
  hash: string;
  commits: LogCommit[];
  status: GitStatus;
  onSelect: (hash: string) => void;
}) {
  const read = useGitRead("git_commit_detail", { project: projectKey, hash }, parseCommitDetail, `${projectKey}\n${hash}`);
  const [file, setFile] = useState<string | null>(null);
  useEffect(() => setFile(null), [hash]);
  if (read.status === "loading") return <LoadingLine>Reading the commit</LoadingLine>;
  if (read.status === "failed") return <ErrorLine>Could not read the commit: {read.error}</ErrorLine>;
  if (read.value === null) return <EmptyLine>This folder is not in a git repository.</EmptyLine>;
  // Keyed by commit, so another commit starts with no form open.
  return <DetailBody key={read.value.hash} projectKey={projectKey} detail={read.value} commits={commits} status={status} file={file} onFile={setFile} onSelect={onSelect} />;
}

/** A parent's name for the detail pane: its short hash, with a branch that points at it when one does. */
export function parentLabel(hash: string, commits: readonly LogCommit[]): string {
  const branch = commits.find((c) => c.hash === hash)?.refs.find((r) => r.kind === "branch" || r.kind === "remote");
  return branch === undefined ? shortHash(hash) : `${shortHash(hash)} (${branch.name})`;
}

function DetailBody({
  projectKey,
  detail,
  commits,
  status,
  file,
  onFile,
  onSelect,
}: {
  projectKey: string;
  detail: CommitDetail;
  commits: LogCommit[];
  status: GitStatus;
  file: string | null;
  onFile: (path: string | null) => void;
  onSelect: (hash: string) => void;
}) {
  const [subject, ...rest] = detail.message.split("\n");
  const body = rest.join("\n").trim();
  const [copied, setCopied] = useState(false);
  const [form, setForm] = useState<DetailForm>(null);
  // A second click on the button that opened a form closes it.
  const toggle = (next: Exclude<DetailForm, null>) => setForm(sameForm(form, next) ? null : next);
  const merges = mergeableBranches(commits.find((c) => c.hash === detail.hash)?.refs ?? [], status.branch);
  const copy = () => {
    void navigator.clipboard?.writeText(detail.hash).then(() => setCopied(true));
  };
  return (
    <div className="p-3 text-[12px]">
      <h2 className="font-medium text-text-base break-words">{subject}</h2>
      <p className="mt-1 text-[11px] text-text-muted">
        <span className="font-mono">{shortHash(detail.hash)}</span> · {detail.author} · {new Date(detail.authorDate).toLocaleString()}
      </p>
      {detail.committer !== detail.author && <p className="text-[11px] text-text-muted">Committed by {detail.committer}</p>}
      {detail.parents.length > 0 && (
        <p className="mt-1 text-[11px] text-text-muted">
          {detail.parents.length === 1 ? "Parent " : "Parents "}
          {detail.parents.map((parent, i) => (
            <span key={parent}>
              {i > 0 && (i === detail.parents.length - 1 ? " and " : ", ")}
              <button type="button" onClick={() => onSelect(parent)} className="font-mono text-text-base hover:underline">
                {parentLabel(parent, commits)}
              </button>
            </span>
          ))}
        </p>
      )}
      {body !== "" && <p className="mt-2 whitespace-pre-wrap break-words text-text-muted">{body}</p>}
      <div className="mt-2 flex items-center gap-1.5 flex-wrap">
        <button
          type="button"
          onClick={copy}
          className="inline-flex items-center gap-1 h-6 px-2 rounded-md border border-border-strong/50 text-[11px] text-text-muted hover:text-text-base hover:bg-surface-hover"
        >
          {copied ? <Check size={11} aria-hidden="true" /> : <Copy size={11} aria-hidden="true" />}
          {copied ? "Copied" : "Copy hash"}
        </button>
        <ActionButton onClick={() => toggle({ kind: "branch" })}>New branch here</ActionButton>
        <ActionButton onClick={() => toggle({ kind: "tag" })}>Tag…</ActionButton>
        <ActionButton onClick={() => toggle({ kind: "cherryPick" })}>Cherry-pick</ActionButton>
        <ActionButton onClick={() => toggle({ kind: "revert" })}>Revert</ActionButton>
        {merges.map((branch) => (
          <ActionButton key={branch} onClick={() => toggle({ kind: "merge", branch })}>
            Merge {branch} into {status.branch}
          </ActionButton>
        ))}
      </div>
      {(form?.kind === "cherryPick" || form?.kind === "revert") && (
        <PickPanel
          action={form.kind}
          hash={detail.hash}
          subject={subject}
          parents={detail.parents}
          parentName={(parent) => parentLabel(parent, commits)}
          head={status.head}
          branch={status.branch}
          onDone={() => setForm(null)}
        />
      )}
      {form?.kind === "branch" && <NewBranchForm branches={null} start={detail.hash} onDone={() => setForm(null)} />}
      {form?.kind === "tag" && <NewTagForm target={detail.hash} onDone={() => setForm(null)} />}
      {form?.kind === "merge" && <IntegratePanel key={form.branch} projectKey={projectKey} action="merge" branch={form.branch} onDone={() => setForm(null)} />}
      <SectionHead label="Files" note={detail.files.length} />
      {detail.files.length === 0 ? (
        <EmptyLine>No files changed.</EmptyLine>
      ) : (
        <ul aria-label="Files in this commit" className="font-mono text-[11.5px]">
          {detail.files.map((f) => (
            <li key={f.path}>
              <button
                type="button"
                onClick={() => onFile(file === f.path ? null : f.path)}
                aria-expanded={file === f.path}
                className={`w-full flex items-center gap-2 px-1 py-0.5 rounded text-left ${file === f.path ? "bg-bg-sidebar" : "hover:bg-surface-hover"}`}
              >
                <span className={`w-3 shrink-0 font-semibold ${KIND_CLASS[f.kind]}`}>{KIND_LETTER[f.kind]}</span>
                <span className="truncate text-text-base">{f.path}</span>
              </button>
              {file === f.path && <CommitFileDiff projectKey={projectKey} hash={detail.hash} path={f.path} />}
            </li>
          ))}
        </ul>
      )}
      {detail.filesTruncated && <p className="mt-1 text-[11px] text-text-muted">Only the first 2,000 files show.</p>}
    </div>
  );
}

function CommitFileDiff({ projectKey, hash, path }: { projectKey: string; hash: string; path: string }) {
  const wrap = useTextWrap();
  const read = useGitRead("git_file_diff", { project: projectKey, path, source: "commit", hash }, parseGitFileDiff, `${projectKey}\n${hash}\n${path}`);
  if (read.status === "loading") return <LoadingLine>Reading the diff</LoadingLine>;
  if (read.status === "failed") return <ErrorLine>Could not read the diff: {read.error}</ErrorLine>;
  if (read.value === null) return null;
  return <DiffBodyView path={path} body={read.value.body} className="my-1 max-h-[50vh] font-mono" wrap={wrap} />;
}
