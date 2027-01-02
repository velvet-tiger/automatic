import { useCallback, useEffect, useMemo, useState } from "react";
import type { MoveTask, TaskLink } from "../../lib/agentSessions";
import { readMoveOffer, toTaskError } from "./api";
import { readInTurn, readLinkedTask, rememberUntick, useProjectTasks, wasUnticked } from "./tasksStore";
import type { MoveOffer, TaskError } from "./types";
import { useAfterLimit } from "./useTasksRefresh";

/** The tick box beside a button that can change a task's status. */
export interface MoveBox {
  /** What the engine offers. Null while it is not known, or when the button changes nothing. */
  offer: MoveOffer | null;
  /** Why the offer could not be read. */
  error: TaskError | null;
  loading: boolean;
  ticked: boolean;
  setTicked: (ticked: boolean) => void;
  retry: () => void;
  /** What to send with the button: the offer on screen, when its box is ticked. */
  moveTask: MoveTask | undefined;
}

interface Read {
  /** What the offer is for, so one for another task never shows. */
  about: string | null;
  offer: MoveOffer | null;
  error: TaskError | null;
  loading: boolean;
}

const NOTHING: Read = { about: null, offer: null, error: null, loading: false };

/**
 * Reads the box for a button. It reads again when `version` changes, and
 * keeps the offer on screen until the next one arrives. The user's own tick
 * stays as long as the offer is the same. An untick stays whatever the next
 * offer is, until the user ticks the box again. In an open session it also
 * stays when the user leaves the session and comes back. `paused` keeps everything as it is,
 * for a form that is being sent.
 */
export function useMoveOffer({ project, sessionId, link, trigger, enabled, paused = false, version = "" }: {
  project: string;
  /** Null for a session that is about to start. */
  sessionId: string | null;
  link: TaskLink | null;
  trigger: "start" | "merge";
  /** False reads nothing and shows nothing. */
  enabled: boolean;
  paused?: boolean;
  version?: string;
}): MoveBox {
  const { epoch, hold } = useProjectTasks(project);
  const held = hold?.kind ?? null;
  const about = enabled && link !== null ? JSON.stringify([project, sessionId, link, trigger]) : null;
  const [read, setRead] = useState<Read>(NOTHING);
  const [attempt, setAttempt] = useState(0);
  const [choice, setChoice] = useState<{ about: string | null; offer: MoveOffer; ticked: boolean } | null>(null);

  useEffect(() => {
    if (about === null) return setRead(NOTHING);
    if (paused) return;
    let current = true;
    const [, , aboutLink] = JSON.parse(about) as [string, string | null, TaskLink, string];
    setRead((last) => (last.about === about ? { ...last, loading: true } : { ...NOTHING, about, loading: true }));
    readInTurn(project, () => readMoveOffer(project, sessionId, aboutLink, trigger), () => current).then(
      (offer) => {
        if (!current) return;
        // The same offer stays the same object, so the user's tick stays with it.
        setRead((last) => ({ about, offer: JSON.stringify(last.offer) === JSON.stringify(offer) ? last.offer : offer, error: null, loading: false }));
      },
      // An offer that cannot be checked any more is not one to press.
      (raised: unknown) => current && setRead({ about, offer: null, error: toTaskError(raised), loading: false }),
    );
    return () => {
      current = false;
      setRead((last) => (last.loading ? { ...last, loading: false } : last));
    };
  }, [about, project, sessionId, trigger, paused, version, attempt, epoch, held]);

  const { offer, error, loading } = read.about === about ? read : NOTHING;
  const refused = about !== null && (choice?.about === about ? !choice.ticked : wasUnticked(about));
  const ticked = offer !== null && offer.show && !refused && (choice?.offer === offer || offer.ticked);
  const setTicked = useCallback(
    (next: boolean) => {
      if (offer === null || about === null) return;
      // The next session that starts from a task is another one, with its own box.
      if (sessionId !== null) rememberUntick(about, !next);
      setChoice({ about, offer, ticked: next });
    },
    [about, offer, sessionId],
  );
  const taskId = link?.taskId ?? null;
  const retry = useCallback(() => {
    // Only a read of the user's own ends a keychain hold. The offer is read again once it has.
    if (held === "keychain" && taskId !== null) void readLinkedTask(project, taskId, { asked: true });
    else setAttempt((count) => count + 1);
  }, [held, project, taskId]);
  useAfterLimit(about !== null && error !== null && hold?.kind === "rate" ? hold.until : null, retry);
  const moveTask = ticked ? (offer.moveTask ?? undefined) : undefined;
  return useMemo(() => ({ offer, error, loading, ticked, setTicked, retry, moveTask }), [offer, error, loading, ticked, setTicked, retry, moveTask]);
}
