import { useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { FooterSelect } from "../../components/FooterSelect";
import { isSetAside, mostUrgentState, sessionState } from "../../lib/agentSessions";
import { dialogName } from "../../lib/dialogName";
import {
  deleteQueue,
  deleteQueueText,
  freeQueueSlot,
  isQueueInUse,
  removeQueueRequest,
  setHeavyLimit,
  setQueuePaused,
  type QueueRequest,
  type QueueView,
} from "../../lib/queues";
import { UI2_PAGE_INTRO, UI2_PAGE_TITLE } from "../../lib/ui2Classes";
import { useClock } from "../../lib/useClock";
import { useAgentSessions } from "../utilities/agent-sessions/AgentSessionsProvider";
import AreaSwitcher, { type SwitcherArea } from "./projects/AreaSwitcher";
import { COUNT_OPTIONS } from "./queues/countOptions";
import DeletedQueueRuns from "./queues/DeletedQueueRuns";
import { QUEUE_BUTTON, QUEUE_PRIMARY_BUTTON } from "./queues/queueClasses";
import QueueForm from "./queues/QueueForm";
import QueueSection from "./queues/QueueSection";
import { useQueues } from "./queues/useQueues";

/** How often the rows read the clock, so "5 min ago" stays true. */
const CLOCK_TICK_MS = 30_000;

/** The form that shows: for a new queue (`queue` null), or for one being edited, as it was when it opened. */
interface OpenForm {
  queue: QueueView | null;
}

/**
 * The Queues area of the Workspace's All page: every queue with the sessions
 * that have a turn or wait for one, and the limit that heavy queues share on
 * this computer. Runs whose queue was deleted show last. With no queue it
 * says what one is for. New queue and Edit show the form in place of the
 * list. Automatic decides whose turn it is. This page shows that, and lets
 * the user step in.
 *
 * The area switcher sits in the top bar, as on All sessions.
 * `onShowScopeSessions` is its Sessions, and is also where a row's title
 * goes after it opens the session. `onShowScopeProjects` is its Projects.
 * Map and Pull Requests show only while their callbacks are set.
 */
export default function AllQueues({ onShowScopeSessions, onShowScopeProjects, onShowScopeMap, onShowScopePulls }: {
  onShowScopeSessions: () => void;
  onShowScopeProjects: () => void;
  onShowScopeMap?: () => void;
  onShowScopePulls?: () => void;
}) {
  const { sessions, open } = useAgentSessions();
  const { overview, readError, listenError, reload } = useQueues();
  const [form, setForm] = useState<OpenForm | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const now = useClock(CLOCK_TICK_MS);

  /** Run one action, show its failure as "Could not `what`", and read the queues again. */
  const act = async (what: string, action: () => Promise<void>) => {
    setActionError(null);
    setBusy(true);
    try {
      await action();
    } catch (e: unknown) {
      setActionError(`Could not ${what}: ${String(e)}`);
    }
    await reload();
    setBusy(false);
  };

  /** Ask the user a question. A dialog that cannot open is an error, not a no. */
  const confirmed = async (title: string, message: string, okLabel: string): Promise<boolean> => {
    setActionError(null);
    try {
      return await ask(message, { title, kind: "warning", okLabel, cancelLabel: "Cancel" });
    } catch (e: unknown) {
      setActionError(`Could not show the confirmation: ${String(e)}`);
      return false;
    }
  };

  const freeSlot = async (request: QueueRequest) => {
    const yes = await confirmed(
      "Free this slot?",
      `The next session can start. This does not stop the command that "${dialogName(request.sessionTitle)}" runs.`,
      "Free slot",
    );
    if (yes) await act("free the slot", () => freeQueueSlot(request.sessionId));
  };

  const remove = async (queue: QueueView) => {
    const name = dialogName(queue.settings.name);
    if (isQueueInUse(queue) && !(await confirmed(`Delete "${name}"?`, deleteQueueText(queue), "Delete queue"))) return;
    await act("delete the queue", () => deleteQueue(queue.id));
  };

  const openSession = (sessionId: string) => {
    void open(sessionId);
    onShowScopeSessions();
  };

  const closeForm = () => {
    setForm(null);
    void reload();
  };

  const queues = overview?.queues ?? [];
  const orphans = overview?.orphans ?? [];

  const limitPicker = (limit: number) => (
    <div className="flex items-center gap-2 text-[12px] text-text-base">
      <span aria-hidden="true">Heavy runs at once on this computer</span>
      <FooterSelect
        size="field"
        label="Heavy runs at once on this computer"
        value={String(limit)}
        options={COUNT_OPTIONS}
        disabled={busy}
        align="end"
        onChange={(next) => void act("change the limit", () => setHeavyLimit(Number(next)))}
        className="w-16"
      />
    </div>
  );
  const areas: SwitcherArea[] = [
    "sessions",
    ...(onShowScopeMap ? (["map"] as const) : []),
    "projects",
    "queues",
    ...(onShowScopePulls ? (["pulls"] as const) : []),
  ];
  const errors = [actionError, readError, listenError].filter((message) => message !== null);
  return (
    <div className="flex h-full flex-col bg-bg-base">
      <div className="h-11 px-4 border-b border-border-strong/40 flex items-center flex-shrink-0 ui2:border-line ui2:px-2">
        <AreaSwitcher
          label="Workspace area"
          area="queues"
          areas={areas}
          sessionState={mostUrgentState(sessions.filter((s) => !isSetAside(s)).map(sessionState))}
          onChange={(next) => {
            if (next === "sessions") onShowScopeSessions();
            else if (next === "map") onShowScopeMap?.();
            else if (next === "projects") onShowScopeProjects();
            else if (next === "pulls") onShowScopePulls?.();
          }}
        />
      </div>
      <div className="flex-1 min-h-0 overflow-y-auto custom-scrollbar px-6 py-5">
        <div className="max-w-4xl space-y-5">
          {errors.map((message) => (
            <div key={message} role="alert" className="flex items-start gap-3 text-[12px] text-danger ui2:text-danger-text">
              <span className="min-w-0 flex-1 break-words">{message}</span>
              {message === readError && (
                <button type="button" onClick={() => void reload()} className={QUEUE_BUTTON}>
                  Try again
                </button>
              )}
            </div>
          ))}
          {form !== null ? (
            <QueueForm
              initial={form.queue}
              otherNames={queues.filter((q) => q.id !== form.queue?.id).map((q) => q.settings.name)}
              onSaved={closeForm}
              onCancel={closeForm}
            />
          ) : overview === null ? (
            readError === null && <p className="text-[13px] text-text-muted">Loading the queues…</p>
          ) : queues.length === 0 ? (
            <>
              <FirstQueue onCreate={() => setForm({ queue: null })} />
              {orphans.length > 0 && limitPicker(overview.heavyLimit)}
            </>
          ) : (
            <>
              <h1 className="sr-only">Queues</h1>
              <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
                <p className={`min-w-52 flex-1 text-[12px] text-text-muted ${UI2_PAGE_INTRO}`}>
                  Work that waits its turn. Each queue sets how many go at once.
                </p>
                {limitPicker(overview.heavyLimit)}
                <button type="button" onClick={() => setForm({ queue: null })} className={QUEUE_PRIMARY_BUTTON}>
                  New queue
                </button>
              </div>
              {queues.map((queue) => (
                <QueueSection
                  key={queue.id}
                  queue={queue}
                  now={now}
                  busy={busy}
                  actions={{
                    onOpenSession: openSession,
                    onFreeSlot: (request) => void freeSlot(request),
                    onRemove: (request) => void act("remove the session from the queue", () => removeQueueRequest(request.sessionId)),
                    onSetPaused: (paused) =>
                      void act(paused ? "pause the queue" : "resume the queue", () => setQueuePaused(queue.id, paused)),
                    onEdit: () => setForm({ queue }),
                    onDelete: () => void remove(queue),
                  }}
                />
              ))}
            </>
          )}
          {form === null && orphans.length > 0 && (
            <DeletedQueueRuns
              runs={orphans}
              now={now}
              busy={busy}
              onOpenSession={openSession}
              onFreeSlot={(request) => void freeSlot(request)}
            />
          )}
        </div>
      </div>
    </div>
  );
}

/** What the page shows before the first queue exists. */
function FirstQueue({ onCreate }: { onCreate: () => void }) {
  return (
    <div className="max-w-xl space-y-3">
      <h1 className={`text-[15px] font-semibold text-text-base ${UI2_PAGE_TITLE}`}>Queues</h1>
      <p className={`text-[13px] text-text-muted ${UI2_PAGE_INTRO}`}>
        In a queue, agent sessions take turns. Use one for test runs, builds, timing runs or deploys, so they do not slow
        each other down. You choose how many go at once, and Automatic tells each session when its turn comes.
      </p>
      <button type="button" onClick={onCreate} className={QUEUE_PRIMARY_BUTTON}>
        New queue
      </button>
    </div>
  );
}
