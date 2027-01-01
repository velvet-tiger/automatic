import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { ListChecks, Loader2, PanelLeft, RefreshCw, Search, Settings2, Table2, X, type LucideIcon } from "lucide-react";
import { FooterSelect } from "../../components/FooterSelect";
import { loadTaskLayout, saveTaskLayout, type TaskLayout } from "./layoutSetting";
import { age, moreTasksNotices, newestTask, TASK_VIEWS, taskGroups, type NextStep, type TaskView } from "./logic";
import { BUTTON, ICON_BUTTON } from "./parts";
import { ReadNotice } from "./ReadNotice";
import { TaskDetailPane } from "./TaskDetailPane";
import { TaskRows } from "./TaskRows";
import { TaskTable } from "./TaskTable";
import { openTask, refreshTasks, retryOpenTask, useProjectTasks } from "./tasksStore";
import type { TaskTracker } from "./types";
import { useLinearAccounts } from "./useLinearAccounts";
import { useTasksRefresh, useTick } from "./useTasksRefresh";

const LAYOUTS: { id: TaskLayout; label: string; icon: LucideIcon }[] = [
  { id: "list", label: "List", icon: PanelLeft },
  { id: "table", label: "Table", icon: Table2 },
];

/** How often the ages on screen are worked out again. */
const AGE_TICK_MS = 30 * 1000;

const EMPTY_TEXT: Readonly<Record<TaskView, string>> = {
  mine: "No open tasks are assigned to you.",
  cycle: "The current cycle has no open tasks.",
  open: "This project has no open tasks.",
};

/** A project's tasks as a list or a table, read again while they show. */
export function TasksView({
  projectKey,
  tracker,
  onOpenSettings,
  onOpenIntegrations,
}: {
  projectKey: string;
  tracker: TaskTracker;
  onOpenSettings: () => void;
  onOpenIntegrations: () => void;
}) {
  useTasksRefresh(projectKey);
  useTick(AGE_TICK_MS);
  const { list, loading, error: listError, trackerError, hold, open } = useProjectTasks(projectKey);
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
  /** The task in the drawer over the table. */
  const [drawer, setDrawer] = useState<string | null>(null);

  const groups = list === null ? [] : taskGroups(list.tasks, view, search);
  const first = groups[0]?.tasks[0]?.id ?? null;
  // List opens on its first task. It then stays on that one, so typing in
  // the search does not read another task for each letter.
  useEffect(() => {
    if (layout === "list" && selected === null && first !== null) setSelected(first);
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
  const refresh = () => void refreshTasks(projectKey, { asked: true });
  const otherAccount = (accounts?.accounts ?? []).some((account) => account.id !== tracker.account);
  const shownTask = open !== null && open.id === shownId ? open : null;
  const row = list?.tasks.find((task) => task.id === shownId) ?? null;
  const detail = shownTask !== null && (
    <TaskDetailPane
      key={shownTask.id}
      task={newestTask(row, list, shownTask.detail)}
      open={shownTask}
      narrow={layout === "table"}
      otherAccount={otherAccount}
      onStep={step(() => retryOpenTask(projectKey))}
    />
  );

  const content =
    list === null ? (
      <p className="p-6 text-[13px] text-text-muted">{loading ? "Loading tasks…" : error === null ? "" : "No tasks were read yet."}</p>
    ) : groups.length === 0 ? (
      <NoTasks view={view} search={search} onShowAll={() => setView("open")} />
    ) : layout === "list" ? (
      <TaskRows groups={groups} selected={selected} onSelect={setSelected} />
    ) : (
      <TaskTable groups={groups} opened={drawer} onOpen={setDrawer} />
    );
  const notices = list === null ? [] : moreTasksNotices(list, search);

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
      <div className="relative flex min-h-0 flex-1">
        <div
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
        {layout === "table" && detail && (
          <Drawer key={shownId} taskId={drawer} title={row?.title ?? "Task"} onClose={closeDrawer}>
            {detail}
          </Drawer>
        )}
      </div>
    </div>
  );
}

function NoTasks({ view, search, onShowAll }: { view: TaskView; search: string; onShowAll: () => void }) {
  const filtered = view !== "open";
  const label = TASK_VIEWS.find((option) => option.value === view)?.label;
  return (
    <div className="space-y-3 p-6 text-[13px] text-text-muted">
      <p>{search.trim() === "" ? EMPTY_TEXT[view] : filtered ? `No task in ${label} matches.` : "No task matches."}</p>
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
