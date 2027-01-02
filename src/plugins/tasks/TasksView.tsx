import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ListChecks, Loader2, SquareKanban, PanelLeft, RefreshCw, Search, Settings2, Table2, TriangleAlert, X, type LucideIcon } from "lucide-react";
import { FooterSelect } from "../../components/FooterSelect";
import { loadTaskLayout, saveTaskLayout, type TaskLayout } from "./layoutSetting";
import { age, boardTasks, matchesSearch, moreTasksNotices, newestTask, TASK_VIEWS, taskGroups, type NextStep, type TaskView } from "./logic";
import { BUTTON, ICON_BUTTON, SMALL_BUTTON } from "./parts";
import { ReadNotice } from "./ReadNotice";
import { TaskBoard } from "./TaskBoard";
import { TaskDetailPane } from "./TaskDetailPane";
import { outOfStepNow, sessionTitle, sessionsWithoutTask } from "./sessionLogic";
import type { TaskWork } from "./SessionRows";
import { useTaskRequestedToShow } from "./showTask";
import type { AreaSessions } from "./TasksArea";
import { LooseRows, TaskRows } from "./TaskRows";
import { TaskTable } from "./TaskTable";
import { compareSessions, openTask, readStatuses, refreshTasks, retryOpenTask, useProjectTasks, type Comparison, type KnownStatuses } from "./tasksStore";
import type { TaskTracker } from "./types";
import { useLinearAccounts } from "./useLinearAccounts";
import { useComparison, useSlow, useStatuses, useTasksRefresh, useTick } from "./useTasksRefresh";

const LAYOUTS: { id: TaskLayout; label: string; icon: LucideIcon }[] = [
  { id: "list", label: "List", icon: PanelLeft },
  { id: "table", label: "Table", icon: Table2 },
  { id: "board", label: "Board", icon: SquareKanban },
];

/** How often the ages on screen are worked out again. */
const AGE_TICK_MS = 30 * 1000;

/** Without `other` the screen shows no task at all. With it, some are under Out of step. */
function emptyText(view: TaskView, other: boolean): string {
  const no = other ? "no other" : "no";
  switch (view) {
    case "mine":
      return `N${no.slice(1)} open tasks are assigned to you.`;
    case "cycle":
      return `The current cycle has ${no} open tasks.`;
    case "open":
      return `This project has ${no} open tasks.`;
  }
}

/** A project's tasks as a list, a table or a board, read again while they show. */
export function TasksView({
  projectKey,
  tracker,
  sessions,
  onOpenSettings,
  onOpenIntegrations,
}: {
  projectKey: string;
  tracker: TaskTracker;
  sessions: AreaSessions;
  onOpenSettings: () => void;
  onOpenIntegrations: () => void;
}) {
  useTasksRefresh(projectKey);
  useTick(AGE_TICK_MS);
  useComparison(projectKey, sessions.list);
  const { list, loading, error: listError, trackerError, hold, open, comparison, statuses } = useProjectTasks(projectKey);
  useStatuses(projectKey, list?.fetched_at ?? null);
  const limited = hold?.kind === "rate" && hold.until > Date.now();
  // A hold that the open task met stops the list too, so its reason shows here.
  const held = limited || hold?.kind === "keychain" ? (hold?.error ?? null) : null;
  const error = listError ?? held ?? trackerError;
  const { accounts } = useLinearAccounts();
  const [layout, setLayout] = useState(loadTaskLayout);
  const [view, setView] = useState<TaskView>("mine");
  const [search, setSearch] = useState("");
  /** The task beside the list. */
  const [selected, setSelected] = useState<string | null>(null);
  /** The task in the drawer over the table or the board. */
  const [drawer, setDrawer] = useState<string | null>(null);

  const show = useCallback((id: string) => {
    setSelected(id);
    setDrawer(id);
  }, []);
  useTaskRequestedToShow(projectKey, show);

  const { list: known, agentsOn } = sessions;
  const outOfStep = useMemo(
    () => outOfStepNow(comparison, list?.tasks ?? [], known ?? [], tracker, agentsOn),
    [comparison, list, known, tracker, agentsOn],
  );
  const work: TaskWork | null =
    known === null ? null : { projectKey, tracker, sessions: known, comparison, outOfStep, openSession: sessions.open, startSession: sessions.start };
  // The search applies to both of these groups, and the view to neither.
  const loose = known === null ? [] : sessionsWithoutTask(comparison, known).filter((s) => matchesSearch(sessionTitle(s), search));
  const groups = list === null ? [] : taskGroups(list.tasks, view, search, outOfStep);
  const cards = list === null || layout !== "board" ? [] : boardTasks(list.tasks, view, search, outOfStep);
  const noneInView = layout === "board" ? cards.length === 0 : groups.every((group) => group.kind === "out_of_step");
  const first = groups[0]?.tasks[0]?.id ?? null;
  // List opens on its first task. It then stays on that one, so typing in
  // the search does not read another task for each letter.
  useEffect(() => {
    if (layout === "list" && selected === null && first !== null) setSelected((current) => current ?? first);
  }, [layout, selected, first]);

  const shownId = layout === "list" ? selected : drawer;
  useEffect(() => openTask(projectKey, shownId), [projectKey, shownId]);

  const chooseLayout = (next: TaskLayout) => {
    setLayout(next);
    setDrawer(null);
    saveTaskLayout(next);
  };
  const closeDrawer = useCallback(() => setDrawer(null), []);

  const step = (retry: () => void) => (next: NextStep) => {
    if (next === "retry") retry();
    else if (next === "settings") onOpenSettings();
    else onOpenIntegrations();
  };
  // The list goes first: a keychain that refuses it then holds the second read back.
  const refresh = () => void refreshTasks(projectKey, { asked: true }).then(() => readStatuses(projectKey, { again: true }));
  const otherAccount = (accounts?.accounts ?? []).some((account) => account.id !== tracker.account);
  const shownTask = open !== null && open.id === shownId ? open : null;
  const row = list?.tasks.find((task) => task.id === shownId) ?? null;
  const detail = shownTask !== null && (
    <TaskDetailPane
      key={shownTask.id}
      projectKey={projectKey}
      task={newestTask(row, list, shownTask.detail)}
      open={shownTask}
      narrow={layout !== "list"}
      otherAccount={otherAccount}
      onStep={step(() => retryOpenTask(projectKey))}
      work={work}
    />
  );

  const content =
    list === null ? (
      <p className="p-6 text-[13px] text-text-muted">{loading ? "Loading tasks…" : error === null ? "" : "No tasks were read yet."}</p>
    ) : (
      <>
        {layout === "list" && <TaskRows groups={groups} selected={selected} onSelect={setSelected} work={work} />}
        {layout === "list" && work !== null && <LooseRows loose={loose} work={work} list={list} />}
        {layout === "table" && (groups.length > 0 || loose.length > 0) && (
          <TaskTable projectKey={projectKey} groups={groups} opened={drawer} onOpen={setDrawer} work={work} loose={loose} list={list} />
        )}
        {layout === "board" && (cards.length > 0 || loose.length > 0) && (
          <TaskBoard
            projectKey={projectKey}
            tasks={cards}
            statuses={statuses}
            opened={drawer}
            onOpen={setDrawer}
            onDragStart={closeDrawer}
            work={work}
            loose={loose}
            list={list}
          />
        )}
        {noneInView && <NoTasks view={view} other={layout !== "board" && groups.length > 0} search={search} onShowAll={() => setView("open")} />}
      </>
    );
  const notices = list === null ? [] : moreTasksNotices(list, search, layout === "board");

  return (
    <div className="flex h-full w-full flex-col overflow-hidden bg-bg-base">
      <div className="flex h-10 shrink-0 items-center gap-2 border-b border-border-strong/40 ui2:border-line px-3 text-[12px] text-text-muted">
        <div role="group" aria-label="Layout" className="flex shrink-0 gap-0.5">
          {LAYOUTS.map(({ id, label, icon: Icon }) => (
            <button
              key={id}
              type="button"
              aria-pressed={layout === id}
              onClick={() => chooseLayout(id)}
              className={`flex items-center gap-1.5 rounded-md px-2 py-1 ${
                layout === id ? "bg-bg-sidebar text-text-base ui2:bg-selected" : "hover:text-text-base"
              }`}
            >
              <Icon size={13} aria-hidden="true" />
              {label}
            </button>
          ))}
        </div>
        <span className="h-4 w-px shrink-0 bg-border-strong/40 ui2:bg-line" />
        <FooterSelect label="Show" icon={<ListChecks size={12} />} value={view} options={TASK_VIEWS} onChange={setView} className="shrink-0" />
        <label className="flex min-w-0 items-center gap-1.5">
          <Search size={12} className="shrink-0" aria-hidden="true" />
          <input
            type="search"
            aria-label="Find a task"
            placeholder="Find a task"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            className="w-40 min-w-0 bg-transparent text-text-base outline-hidden placeholder:text-text-muted"
          />
        </label>
        <span className="ml-auto min-w-0 truncate text-[11px]">
          Linear, {tracker.project.name}
          {list !== null && ` · ${age(list.fetched_at)}`}
        </span>
        <button type="button" className={ICON_BUTTON} title="Refresh" aria-label="Refresh" disabled={loading || limited} onClick={refresh}>
          {loading ? <Loader2 size={13} className="animate-spin" /> : <RefreshCw size={13} />}
        </button>
        <button type="button" className={ICON_BUTTON} title="Task settings" aria-label="Task settings" onClick={onOpenSettings}>
          <Settings2 size={13} />
        </button>
      </div>
      {error !== null && (
        <ReadNotice
          error={error}
          keptFrom={list?.fetched_at ?? null}
          what="tasks"
          otherAccount={otherAccount}
          busy={loading}
          onStep={step(refresh)}
        />
      )}
      {list !== null && <StatusesNotice statuses={statuses} limited={limited} onRetry={() => void readStatuses(projectKey, { asked: true })} />}
      {list !== null && known !== null && (
        <ComparisonNotice comparison={comparison} onRetry={() => void compareSessions(projectKey)} />
      )}
      {list !== null && known === null && (
        <p role="status" className="px-3 pt-2 text-[11px] text-text-muted">
          {sessions.error ? `${sessions.error}.` : "Your sessions are not read yet."} Tasks that are out of step are not known.
        </p>
      )}
      <div className="relative flex min-h-0 flex-1">
        <div
          data-drop-area
          className={`overflow-auto custom-scrollbar pb-6 ${
            layout === "list" ? "w-[380px] shrink-0 border-r border-border-strong/40 ui2:border-line" : "min-w-0 flex-1"
          }`}
        >
          {content}
          {notices.map((notice) => (
            <p key={notice} className="px-3 pt-4 text-[11px] text-text-muted">
              {notice}
            </p>
          ))}
        </div>
        {layout === "list" && detail}
        {layout !== "list" && shownTask !== null && (
          <Drawer key={shownId} taskId={drawer} title={row?.title ?? shownTask.detail?.task.title ?? "Task"} onClose={closeDrawer}>
            {detail}
          </Drawer>
        )}
      </div>
    </div>
  );
}

/** Says why no status can be changed while the teams' statuses are not known. The tasks stay on screen. */
function StatusesNotice({ statuses: { result, loading, error }, limited, onRetry }: { statuses: KnownStatuses; limited: boolean; onRetry: () => void }) {
  if (result !== null || error === null) return null;
  return (
    <div role="status" className="flex items-center gap-3 px-3 pt-2 text-[11px] text-text-muted">
      <p className="min-w-0 break-words">The statuses of the team could not be read, so no status can be changed here. {error.message}</p>
      <button type="button" aria-label="Read the statuses again" className={`${SMALL_BUTTON} shrink-0`} disabled={loading || limited} onClick={onRetry}>
        Try again
      </button>
    </div>
  );
}

/** Says when the groups that compare tasks with sessions are still to come, or are not up to date. */
function ComparisonNotice({ comparison, onRetry }: { comparison: Comparison; onRetry: () => void }) {
  const { result, at, loading, error } = comparison;
  const slow = useSlow(loading);
  if (error !== null) {
    return (
      <div role="alert" className="flex items-center gap-3 border-b border-warning/40 bg-warning/10 px-4 py-2 text-[12px] text-text-base">
        <TriangleAlert size={14} className="shrink-0 text-warning" aria-hidden="true" />
        <p className="min-w-0 flex-1 break-words">
          Could not compare the tasks with your sessions. {error.message}{" "}
          {at === null ? "Tasks that are out of step are not known." : `What is out of step is from ${age(at)}.`}
        </p>
        <button type="button" className={`${BUTTON} shrink-0`} disabled={loading} onClick={onRetry}>
          Try again
        </button>
      </div>
    );
  }
  if (result !== null && !slow) return null;
  return (
    <p role="status" className="flex items-center gap-2 px-3 pt-2 text-[11px] text-text-muted">
      <Loader2 size={11} className="animate-spin" aria-hidden="true" />
      Comparing tasks with your sessions…{at !== null && ` What is out of step is from ${age(at)}.`}
    </p>
  );
}

function NoTasks({ view, other, search, onShowAll }: { view: TaskView; other: boolean; search: string; onShowAll: () => void }) {
  const filtered = view !== "open";
  const none = other ? "No other task" : "No task";
  const label = TASK_VIEWS.find((option) => option.value === view)?.label;
  return (
    <div className="space-y-3 p-6 text-[13px] text-text-muted">
      <p>{search.trim() === "" ? emptyText(view, other) : filtered ? `${none} in ${label} matches.` : `${none} matches.`}</p>
      {filtered && (
        <button type="button" className={BUTTON} onClick={onShowAll}>
          Show all open
        </button>
      )}
    </div>
  );
}

/** A task opened from the table, over its right side. Escape closes it, and the focus goes back to its row. */
function Drawer({ taskId, title, onClose, children }: { taskId: string | null; title: string; onClose: () => void; children: ReactNode }) {
  const closeButton = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    closeButton.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      // An open list, such as the filter's, takes Escape first.
      if (event.key === "Escape" && !event.defaultPrevented) onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      const row = [...document.querySelectorAll<HTMLElement>("[data-task]")].find((button) => button.dataset.task === taskId);
      row?.focus();
    };
  }, [onClose, taskId]);
  return (
    <aside
      aria-label={title}
      className="absolute inset-y-0 right-0 z-20 flex w-[540px] max-w-full border-l border-border-strong/40 ui2:border-line bg-bg-base shadow-xl"
    >
      {children}
      <button ref={closeButton} type="button" aria-label="Close" title="Close (Esc)" onClick={onClose} className={`absolute right-3 top-3 ${ICON_BUTTON}`}>
        <X size={14} />
      </button>
    </aside>
  );
}
