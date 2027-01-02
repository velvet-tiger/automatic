import type { PointerEvent } from "react";
import type { SessionSummary } from "../../lib/agentSessions";
import { boardRows, dropTarget, type BoardColumn, type BoardRow } from "./boardLogic";
import { PriorityIcon, SECTION_LABEL } from "./parts";
import { hasWork, LinkToTask, LooseTitle, RowWork, useLooseSessions, type TaskWork } from "./SessionRows";
import { changeStatus, sayChangedMeanwhile } from "./statusChanges";
import { isChanging, type KnownStatuses } from "./tasksStore";
import type { Task, TaskList } from "./types";
import { useCardDrag } from "./useCardDrag";

const COLUMN = "flex w-[250px] shrink-0 flex-col rounded-lg p-1.5";
const CARD = "rounded-md border border-border-strong/40 ui2:border-line bg-bg-input ui2:bg-bg-base px-2.5 py-2 text-[12px] text-text-base";

/**
 * The Board layout: a column for each status of a team, in the team's own
 * order. A card moves to another status of its team by dragging it, or with
 * the status list in the task's detail, which the keyboard can reach.
 */
export function TaskBoard({
  projectKey,
  tasks,
  statuses,
  opened,
  onOpen,
  onDragStart,
  work,
  loose,
  list,
}: {
  projectKey: string;
  /** What to show, in the order the cards get. */
  tasks: readonly Task[];
  statuses: KnownStatuses;
  opened: string | null;
  onOpen: (id: string) => void;
  onDragStart: () => void;
  work: TaskWork | null;
  /** The sessions with no task. */
  loose: readonly SessionSummary[];
  list: TaskList;
}) {
  const rows = boardRows(tasks, statuses);
  const drop = (task: Task, columnId: string) => {
    const now = list.tasks.find((found) => found.id === task.id);
    if (now === undefined) return;
    // A read during the drag brought another status than the one the user took the card from.
    if (now.status.id !== task.status.id) return sayChangedMeanwhile(now);
    const to = dropTarget(rows, now, columnId);
    if (to !== null) void changeStatus(projectKey, now, to);
  };
  const { drag, press, columnRef, onClickCapture } = useCardDrag({ onStart: onDragStart, onDrop: drop });
  const canDrop = (id: string) => drag !== null && dropTarget(rows, drag.task, id) !== null;

  const column = (row: BoardRow, { id, title, tasks: cards }: BoardColumn) => {
    const target = canDrop(id);
    const own = drag !== null && cards.some((card) => card.id === drag.task.id);
    const look = target && drag?.over === id ? "bg-brand/10 ring-1 ring-brand" : "bg-bg-sidebar/50 ui2:bg-hovered";
    return (
      <section key={id} ref={columnRef(id)} aria-label={row.title === null ? title : `${row.title}, ${title}`} className={`${COLUMN} ${look} ${drag !== null && !target && !own ? "opacity-40" : ""}`}>
        <h3 className={`${SECTION_LABEL} flex gap-1.5 px-1 pb-1.5`}>
          <span className="truncate" title={title}>{title}</span>
          <span className="font-normal">{cards.length}</span>
        </h3>
        <div className="flex min-h-10 flex-1 flex-col gap-1.5">
          {cards.map((task) => (
            <Card
              key={task.id}
              task={task}
              work={work}
              opened={task.id === opened}
              dragged={drag?.task.id === task.id}
              onOpen={() => onOpen(task.id)}
              onPress={row.why === null && !isChanging(task.id) ? press(task) : undefined}
            />
          ))}
        </div>
      </section>
    );
  };

  return (
    <div className="flex w-max min-w-full items-start gap-3 p-3" onClickCapture={onClickCapture}>
      <div className="space-y-5">
        {rows.map((row) => (
          <div key={row.id} className="space-y-1.5">
            {row.title !== null && <h2 className="px-1 text-[12px] font-medium text-text-base">{row.title}</h2>}
            {row.why !== null && <p className="px-1 text-[11px] text-text-muted">These cards cannot be moved. {row.why}</p>}
            <div className="flex items-stretch gap-3">{row.columns.map((found) => column(row, found))}</div>
          </div>
        ))}
      </div>
      {work !== null && loose.length > 0 && <LooseColumn loose={loose} work={work} list={list} />}
      {drag !== null && (
        <div aria-hidden="true" style={{ left: drag.x + 8, top: drag.y + 8 }} className={`${CARD} pointer-events-none fixed z-[950] w-[230px] shadow-xl`}>
          <span className="text-[11px] text-text-muted">{drag.task.key}</span>
          <span className="line-clamp-2">{drag.task.title}</span>
        </div>
      )}
    </div>
  );
}

function Card({ task, work, opened, dragged, onOpen, onPress }: {
  task: Task;
  work: TaskWork | null;
  opened: boolean;
  dragged: boolean;
  onOpen: () => void;
  /** Missing while the card cannot be moved. */
  onPress?: (event: PointerEvent) => void;
}) {
  return (
    <article
      aria-label={task.key}
      onPointerDown={onPress}
      className={`${CARD} select-none space-y-1 ${onPress === undefined ? "" : "cursor-grab"} ${opened ? "!border-brand" : ""} ${dragged ? "opacity-40" : ""}`}
    >
      <div className="flex items-center gap-2 text-[11px] text-text-muted">
        <span className="tabular-nums">{task.key}</span>
        <span className="min-w-0 flex-1 truncate text-right">{task.assignee?.name}</span>
        <PriorityIcon priority={task.priority} named />
      </div>
      <button type="button" data-task={task.id} title={task.title} onClick={onOpen} className="block w-full text-left">
        <span className="line-clamp-3 break-words">{task.title}</span>
      </button>
      {work !== null && hasWork(task, work) && <RowWork task={task} work={work} />}
    </article>
  );
}

/** The sessions with no task, each with a way to link it. */
function LooseColumn({ loose, work, list }: { loose: readonly SessionSummary[]; work: TaskWork; list: TaskList }) {
  const { shown, more } = useLooseSessions(loose);
  return (
    <section aria-label="No task yet" className={`${COLUMN} border border-dashed border-border-strong/40 ui2:border-line`}>
      <h3 className={`${SECTION_LABEL} flex gap-1.5 px-1 pb-1.5`}>
        No task yet
        <span className="font-normal">{loose.length}</span>
      </h3>
      <div className="flex flex-col gap-1.5">
        {shown.map((session) => (
          <article key={session.id} className={`${CARD} space-y-1`}>
            <LooseTitle session={session} work={work} dot />
            <LinkToTask session={session} work={work} list={list} />
          </article>
        ))}
        {more}
      </div>
    </section>
  );
}
