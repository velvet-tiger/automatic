import { ArrowUpRight, Play, TriangleAlert } from "lucide-react";
import { isWebUrl, openExternalUrl } from "../../lib/externalLinks";
import { age, commentThreads, cycleLabel, isFinished, PRIORITY_LABEL, type NextStep } from "./logic";
import { BOX, BUTTON, Fact, PRIMARY_BUTTON, PriorityIcon, SECTION_LABEL } from "./parts";
import { ReadNotice } from "./ReadNotice";
import { isTaskKey, linkTo, outOfStepWords, sessionsOfTask } from "./sessionLogic";
import { FixButton, TaskSessionList, type TaskWork } from "./SessionRows";
import { LastStatusChange, StatusPicker } from "./StatusPicker";
import { TaskText } from "./TaskText";
import type { OpenTask } from "./tasksStore";
import type { Task, TaskComment } from "./types";

/**
 * One task: its facts, description and comments. `task` holds what the list
 * already knows, so the facts show before the rest is read.
 */
export function TaskDetailPane({
  projectKey,
  task,
  open,
  narrow = false,
  otherAccount,
  onStep,
  work = null,
}: {
  projectKey: string;
  task: Task | null;
  open: OpenTask;
  /** Drawn in the drawer, beside its Close button. */
  narrow?: boolean;
  otherAccount: boolean;
  onStep: (step: NextStep) => void;
  /** The project's sessions, or null while they are not known. */
  work?: TaskWork | null;
}) {
  const { detail, loading, error } = open;
  return (
    <div className="flex flex-1 min-w-0 flex-col">
      {error !== null && (
        <div className={narrow ? "pr-10" : ""}>
          <ReadNotice
            error={error}
            keptFrom={detail?.fetched_at ?? null}
            what="this task"
            otherAccount={otherAccount}
            busy={loading}
            onStep={onStep}
          />
        </div>
      )}
      <div className="flex-1 min-h-0 overflow-y-auto custom-scrollbar">
        <div className={`max-w-[760px] space-y-6 ${narrow ? "px-6 py-5" : "px-8 py-6"}`}>
          {task !== null && <Facts projectKey={projectKey} task={task} narrow={narrow} work={work} />}
          {task !== null && work !== null && <TaskSessionList task={task} work={work} />}
          {detail !== null && (
            <>
              <section className="space-y-2">
                <h3 className={SECTION_LABEL}>Description</h3>
                {detail.description.trim() === "" ? (
                  <p className="text-[12px] text-text-muted">No description.</p>
                ) : (
                  <TaskText text={detail.description} />
                )}
              </section>
              <section className="space-y-2 pb-10">
                <h3 className={SECTION_LABEL}>Comments</h3>
                {detail.more_comments && (
                  <p className="text-[12px] text-text-muted">This task has older comments. Open it in Linear to read them.</p>
                )}
                {detail.comments.length === 0 && <p className="text-[12px] text-text-muted">No comments.</p>}
                {commentThreads(detail.comments).map(({ comment, replies }) => (
                  <div key={comment.id} className={`${BOX} px-4 py-2.5 space-y-3`}>
                    <Comment comment={comment} sharedBy={detail.comments.length} />
                    {replies.map((reply) => (
                      <div key={reply.id} className="ml-3 border-l border-border-strong/40 ui2:border-line pl-3">
                        <Comment comment={reply} sharedBy={detail.comments.length} />
                      </div>
                    ))}
                  </div>
                ))}
              </section>
            </>
          )}
          {detail === null && loading && <p className="text-[12px] text-text-muted">Loading the description and comments…</p>}
        </div>
      </div>
    </div>
  );
}

function Facts({ projectKey, task, narrow, work }: { projectKey: string; task: Task; narrow: boolean; work: TaskWork | null }) {
  const found = work?.outOfStep.get(task.id);
  const live = work === null ? undefined : sessionsOfTask(task.id, work.sessions, work.tracker).find((s) => s.archived !== true);
  const { openSession, startSession } = work ?? {};
  return (
    <>
      <header className={`space-y-3 ${narrow ? "pr-8" : ""}`}>
        <p className="text-[12px] text-text-muted">{task.key}</p>
        <h2 className="text-[18px] font-semibold text-text-base leading-snug break-words">{task.title}</h2>
        <div className="flex flex-wrap gap-2">
          {live !== undefined && openSession && (
            <button type="button" className={PRIMARY_BUTTON} onClick={() => openSession(live.id)}>
              Open session
            </button>
          )}
          {live === undefined && !isFinished(task) && isTaskKey(task.key) && work !== null && startSession && (
            <button
              type="button"
              className={found?.reason === "merged" ? BUTTON : PRIMARY_BUTTON}
              onClick={() => startSession(linkTo(task, work.tracker))}
            >
              <Play size={12} aria-hidden="true" />
              Start session
            </button>
          )}
          {isWebUrl(task.url) && (
            <button type="button" className={BUTTON} onClick={() => void openExternalUrl(task.url)}>
              <ArrowUpRight size={13} aria-hidden="true" />
              Open in Linear
            </button>
          )}
        </div>
      </header>
      {work !== null && found !== undefined && (
        <div className="flex items-center gap-3 rounded-lg border border-warning/40 bg-warning/10 px-4 py-2.5 text-[12px] text-text-base">
          <TriangleAlert size={14} className="shrink-0 text-warning" aria-hidden="true" />
          <p className="min-w-0 flex-1 break-words">{outOfStepWords(found, task).long}</p>
          <FixButton task={task} found={found} work={work} />
        </div>
      )}
      <dl className={`${BOX} px-4 py-2`}>
        <Fact name="Status">
          <div className="min-w-0 space-y-1">
            <StatusPicker projectKey={projectKey} task={task} explain />
            <LastStatusChange task={task} />
          </div>
        </Fact>
        <Fact name="Priority">
          <PriorityIcon priority={task.priority} />
          {PRIORITY_LABEL[task.priority]}
        </Fact>
        <Fact name="Assignee">{task.assignee?.name ?? "No one"}</Fact>
        <Fact name="Cycle">{cycleLabel(task) ?? "None"}</Fact>
        <Fact name="Labels">{task.labels.length === 0 ? "None" : task.labels.join(", ")}</Fact>
      </dl>
    </>
  );
}

/** @param sharedBy how many comments share the size limit */
function Comment({ comment, sharedBy }: { comment: TaskComment; sharedBy: number }) {
  return (
    <article className="text-[12px]">
      <p className="text-[11px] text-text-muted">
        <b className="text-text-base">{comment.author ?? "Unknown author"}</b>
        {" · "}
        <time dateTime={comment.created_at} title={new Date(comment.created_at).toLocaleString()}>
          {age(comment.created_at)}
        </time>
      </p>
      <TaskText text={comment.body} sharedBy={sharedBy} />
    </article>
  );
}
