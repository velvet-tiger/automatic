import { ArrowUpRight } from "lucide-react";
import { isWebUrl, openExternalUrl } from "../../lib/externalLinks";
import { age, commentThreads, cycleLabel, PRIORITY_LABEL, type NextStep } from "./logic";
import { BOX, BUTTON, Fact, PriorityIcon, SECTION_LABEL, StatusIcon } from "./parts";
import { ReadNotice } from "./ReadNotice";
import { TaskText } from "./TaskText";
import type { OpenTask } from "./tasksStore";
import type { Task, TaskComment } from "./types";

/**
 * One task: its facts, description and comments. `task` holds what the list
 * already knows, so the facts show before the rest is read.
 */
export function TaskDetailPane({
  task,
  open,
  narrow = false,
  otherAccount,
  onStep,
}: {
  task: Task | null;
  open: OpenTask;
  /** Drawn in the drawer, beside its Close button. */
  narrow?: boolean;
  otherAccount: boolean;
  onStep: (step: NextStep) => void;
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
          {task !== null && <Facts task={task} narrow={narrow} />}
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

function Facts({ task, narrow }: { task: Task; narrow: boolean }) {
  return (
    <>
      <header className={`space-y-3 ${narrow ? "pr-8" : ""}`}>
        <p className="text-[12px] text-text-muted">{task.key}</p>
        <h2 className="text-[18px] font-semibold text-text-base leading-snug break-words">{task.title}</h2>
        {isWebUrl(task.url) && (
          <button type="button" className={BUTTON} onClick={() => void openExternalUrl(task.url)}>
            <ArrowUpRight size={13} aria-hidden="true" />
            Open in Linear
          </button>
        )}
      </header>
      <dl className={`${BOX} px-4 py-2`}>
        <Fact name="Status">
          <StatusIcon status={task.status} />
          {task.status.name}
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
