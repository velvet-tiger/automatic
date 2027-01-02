import { useState } from "react";
import { AlertCircle, CircleCheck, ListChecks, Loader2, X } from "lucide-react";
import { answerMove, retryMove, undoMove } from "../../../../plugins/tasks/api";
import { failedWords, moveResult, reasonWords } from "../../../../plugins/tasks/moveWords";
import { ICON_BUTTON, SMALL_BUTTON } from "../../../../plugins/tasks/parts";
import type { ShownMove } from "../../../../plugins/tasks/types";
import { useOptionalTaskMoves, type TaskMoves } from "./useTaskMoves";

const CARD = "rounded-md border border-border-strong/40 ui2:border-line bg-bg-input px-3 py-2 text-[12px] text-text-muted";

/** One step of one change, so a message closed for it comes back with the next step. */
const keyOf = (move: ShownMove) => `${move.id} ${move.step} ${move.atMs}`;

/**
 * What came of the last change of the session's task, and the question about
 * one that waits for the user. It shows above the Next Step bar.
 */
export function TaskMoveResults() {
  const found = useOptionalTaskMoves();
  const [closed, setClosed] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [refusal, setRefusal] = useState<{ about: string; text: string } | null>(null);
  if (found === null || found.moves.length === 0) return null;
  const questions = found.moves.filter((move) => move.canAnswer);
  const last = found.moves
    .filter((move) => moveResult(move) !== null)
    .reduce<ShownMove | null>((newest, move) => (newest === null || move.atMs >= newest.atMs ? move : newest), null);

  /** Run what the user pressed on `move`. What came of it is the change's next step. A refusal with no step says why here. */
  const act = async (move: ShownMove, call: () => Promise<void>, words: (why: string) => string) => {
    if (busy) return;
    setBusy(true);
    setRefusal(null);
    try {
      await call();
    } catch (code: unknown) {
      setRefusal({ about: keyOf(move), text: words(reasonWords(code)) });
    }
    await found.reload();
    setBusy(false);
  };
  const refused = (move: ShownMove) => (refusal?.about === keyOf(move) ? refusal.text : null);

  return (
    <div className="space-y-2">
      {last !== null && closed !== keyOf(last) && (
        <Result move={last} found={found} busy={busy} refusal={refused(last)} act={act} onClose={() => setClosed(keyOf(last))} />
      )}
      {questions.map((move) => (
        <Question key={move.id} move={move} found={found} busy={busy} refusal={refused(move)} act={act} />
      ))}
    </div>
  );
}

interface Shown {
  move: ShownMove;
  found: TaskMoves;
  busy: boolean;
  refusal: string | null;
  act: (move: ShownMove, call: () => Promise<void>, words: (why: string) => string) => Promise<void>;
}

function Result({ move, found: { sessionId }, busy, refusal, act, onClose }: Shown & { onClose: () => void }) {
  const result = moveResult(move);
  if (result === null) return null;
  const { key } = move.link;
  const Icon = result.tone === "done" ? CircleCheck : result.tone === "problem" ? AlertCircle : ListChecks;
  const tone = result.tone === "done" ? "text-success" : result.tone === "problem" ? "text-warning" : "text-text-muted";
  return (
    <section aria-label={`Status of ${key}`} className={`${CARD} flex items-start gap-2`}>
      {result.tone === "busy" ? (
        <Loader2 size={13} className="mt-[2px] shrink-0 animate-spin" aria-hidden="true" />
      ) : (
        <Icon size={13} className={`mt-[2px] shrink-0 ${tone}`} aria-hidden="true" />
      )}
      <div className="min-w-0 flex-1">
        <p role={result.tone === "problem" ? "alert" : "status"} className="break-words text-text-base">
          {result.text}
        </p>
        {refusal !== null && <p role="alert" className="break-words text-[11px]">{refusal}</p>}
      </div>
      {move.canUndo && (
        <button type="button" className={SMALL_BUTTON} disabled={busy} onClick={() => void act(move, () => undoMove(sessionId, move.id), (why) => `${key} was not moved back: ${why}.`)}>
          Undo
        </button>
      )}
      {move.canRetry && (
        <button type="button" className={SMALL_BUTTON} disabled={busy} onClick={() => void act(move, () => retryMove(sessionId, move.id), (why) => failedWords("hand", key, why))}>
          Try again
        </button>
      )}
      <button type="button" aria-label="Dismiss" title="Dismiss" className={`-mr-1 shrink-0 ${ICON_BUTTON} !p-1`} onClick={onClose}>
        <X size={11} />
      </button>
    </section>
  );
}

/** What happened before the question, by what it is about. Trying a failed change again can ask it for each of them. */
const BEFORE: Readonly<Record<ShownMove["trigger"], string>> = {
  pullRequest: "This session's pull request is open.",
  merge: "The merge did not change the task so far.",
  start: "The start of the session did not change the task so far.",
  unknown: "",
};

/** Asks whether the task should move, after a pull request opened or when something held a change back. */
function Question({ move, found: { sessionId }, busy, refusal, act }: Shown) {
  const { key } = move.link;
  const to = move.to?.name ?? "the next status";
  const answer = (accept: boolean) => void act(move, () => answerMove(sessionId, move.id, accept), (why) => failedWords(move.trigger, key, why));
  return (
    <section aria-label={`Move ${key}?`} className={`${CARD} space-y-2`}>
      <div>
        <p className="break-words font-medium text-text-base">Move {key} to {to}?</p>
        <p className="break-words">
          {BEFORE[move.trigger]}{move.from !== undefined && ` Linear says ${move.from.name}.`}
          {move.reason != null && ` Check this first: ${reasonWords(move.reason)}.`}
        </p>
      </div>
      <div className="flex flex-wrap gap-2">
        <button type="button" className={SMALL_BUTTON} disabled={busy} onClick={() => answer(true)}>
          <span className="max-w-60 truncate">Move to {to}</span>
        </button>
        <button type="button" className={SMALL_BUTTON} disabled={busy} onClick={() => answer(false)}>
          Not now
        </button>
      </div>
      {refusal !== null && <p role="alert" className="break-words text-[11px]">{refusal}</p>}
    </section>
  );
}
