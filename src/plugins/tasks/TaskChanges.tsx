import { useEffect, useRef, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { AGENT_SESSION_EVENT, type SessionEventPayload, type SessionSummary } from "../../lib/agentSessions";
import { readSessionMoves, undoMove } from "./api";
import { age } from "./logic";
import { moveResult, reasonWords } from "./moveWords";
import { BOX, SECTION_LABEL, SMALL_BUTTON } from "./parts";
import { sessionTitle } from "./sessionLogic";
import { refreshTasks } from "./tasksStore";
import type { ShownMove } from "./types";

interface Change {
  session: SessionSummary;
  move: ShownMove;
}

/** How many changes show before "Show all". */
const SHOWN = 10;

/** The steps of a change that reached the tracker. */
const CHANGED: ReadonlySet<ShownMove["step"]> = new Set(["done", "undoing", "undone", "undoFailed"]);

/**
 * The statuses Automatic changed, newest first. They come from the
 * transcripts of the sessions that are linked to a task now, so a deleted or
 * unlinked session takes its changes with it.
 */
export function TaskChanges({ projectKey, sessions }: { projectKey: string; sessions: readonly SessionSummary[] }) {
  const linked = sessions.filter((session) => session.taskLink);
  // Sorted, because the sessions change places each time one of them works.
  const ids = linked.map((session) => session.id).sort().join(" ");
  const [found, setFound] = useState<ReadonlyMap<string, readonly ShownMove[]>>(new Map());
  const [failed, setFailed] = useState<ReadonlySet<string>>(new Set());
  const [loading, setLoading] = useState(true);
  const [all, setAll] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refusal, setRefusal] = useState<string | null>(null);

  /** The sessions that were read, so a new one does not make all the others be read again. */
  const done = useRef(new Set<string>());
  /** The newest read of each session, so an answer that comes late never replaces a newer one. */
  const newest = useRef(new Map<string, number>());
  const read = useRef(async (id: string) => {
    const run = (newest.current.get(id) ?? 0) + 1;
    newest.current.set(id, run);
    try {
      const moves = await readSessionMoves(id);
      if (newest.current.get(id) !== run) return;
      done.current.add(id);
      setFound((before) => new Map(before).set(id, moves));
      setFailed((before) => (before.has(id) ? new Set([...before].filter((other) => other !== id)) : before));
    } catch (error: unknown) {
      if (newest.current.get(id) !== run) return;
      setFailed((before) => new Set(before).add(id));
      console.warn("[tasks] could not read a session's task changes", error);
    }
  }).current;

  useEffect(() => {
    let current = true;
    void (async () => {
      setLoading(true);
      // One after another: each one opens a file, and there can be hundreds.
      for (const id of ids === "" ? [] : ids.split(" ")) {
        if (!done.current.has(id)) await read(id);
        if (!current) return;
      }
      setLoading(false);
    })();
    return () => {
      current = false;
    };
  }, [ids, read]);

  const shownIds = useRef(ids);
  useEffect(() => {
    shownIds.current = ids;
  }, [ids]);
  useEffect(() => {
    let unlisten: UnlistenFn | null = null;
    let subscribed = true;
    listen<SessionEventPayload>(AGENT_SESSION_EVENT, ({ payload }) => {
      if (payload.event.type === "taskStatusUpdated" && shownIds.current.split(" ").includes(payload.sessionId)) void read(payload.sessionId);
    }).then(
      (stop) => {
        if (subscribed) unlisten = stop;
        else stop();
      },
      (error: unknown) => console.warn("[tasks] could not listen for task changes", error),
    );
    return () => {
      subscribed = false;
      unlisten?.();
    };
  }, [read]);

  const unread = linked.filter((session) => failed.has(session.id)).length;
  const changes: Change[] = linked
    .flatMap((session) => (found.get(session.id) ?? []).filter((move) => CHANGED.has(move.step)).map((move) => ({ session, move })))
    .sort((a, b) => b.move.atMs - a.move.atMs);
  const undo = async ({ session, move }: Change) => {
    setBusy(true);
    setRefusal(null);
    try {
      await undoMove(session.id, move.id);
    } catch (code: unknown) {
      setRefusal(`${move.link.key} was not moved back: ${reasonWords(code)}.`);
    }
    await read(session.id);
    setBusy(false);
    void refreshTasks(projectKey, { asked: false });
  };

  return (
    <section aria-label="Changes Automatic made" className="space-y-2">
      <h3 className={SECTION_LABEL}>Changes Automatic made</h3>
      {loading && <p className="text-[12px] text-text-muted">Reading the changes…</p>}
      {!loading && changes.length === 0 && <p className="text-[12px] text-text-muted">Automatic has not changed a task for a session that is linked now.</p>}
      {changes.length > 0 && (
        <ul className={BOX}>
          {(all ? changes : changes.slice(0, SHOWN)).map((change) => (
            <li key={`${change.session.id} ${change.move.id}`} className="flex items-center gap-3 border-b border-border-strong/40 ui2:border-line px-4 py-2 text-[12px] last:border-b-0">
              <span className="min-w-0 flex-1">
                <span className="block break-words text-text-base">{moveResult(change.move)?.text}</span>
                <span className="block truncate text-[11px] text-text-muted">
                  {sessionTitle(change.session)} · {age(new Date(change.move.atMs).toISOString())}
                </span>
              </span>
              {change.move.canUndo && (
                <button type="button" className={SMALL_BUTTON} aria-label={`Undo the change of ${change.move.link.key}`} disabled={busy} onClick={() => void undo(change)}>
                  Undo
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
      {!all && changes.length > SHOWN && (
        <button type="button" className={SMALL_BUTTON} onClick={() => setAll(true)}>
          Show all {changes.length}
        </button>
      )}
      {refusal !== null && <p role="alert" className="text-[12px] text-danger ui2:text-danger-text">{refusal}</p>}
      {unread > 0 && <p className="text-[11px] text-text-muted">{unread === 1 ? "One session" : `${unread} sessions`} could not be read, so some changes may be missing.</p>}
    </section>
  );
}
