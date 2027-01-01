import { useEffect, useState } from "react";
import { CircleCheck, TriangleAlert, X } from "lucide-react";
import { ICON_BUTTON } from "./parts";
import { forgetLastLink, undoLastLink, useLastLink, useLostRefusal, type LinkChange } from "./taskLinks";

/** How long Undo stays on screen. */
export const UNDO_MS = 10 * 1000;

function words({ title, from, to }: LinkChange): string {
  if (to !== null) return `“${title}” linked to ${to.key}`;
  return from === null ? `“${title}” unlinked` : `“${title}” unlinked from ${from.key}`;
}

/** The last link or unlink, with Undo. It stays while the pointer or the focus is on it, and after an Undo that was refused. Also a refusal whose own screen has closed. */
export function TaskLinkToast() {
  const change = useLastLink();
  const refusal = useLostRefusal();
  const [held, setHeld] = useState(false);
  const waiting = refusal === null && change !== null && !change.undoing && change.error === null && !held;
  useEffect(() => {
    if (!waiting) return;
    const timer = setTimeout(forgetLastLink, UNDO_MS);
    return () => clearTimeout(timer);
  }, [waiting, change]);
  useEffect(() => {
    // The toast goes without a mouse or focus event of its own.
    if (change === null && refusal === null) setHeld(false);
  }, [change, refusal]);
  if (change === null && refusal === null) return null;
  const failed = refusal !== null || change?.error != null;
  const text =
    refusal !== null
      ? `Could not change the task of “${refusal.title}”: ${refusal.error}`
      : change!.error !== null
        ? `Could not undo: ${change!.error}`
        : words(change!);
  const Icon = failed ? TriangleAlert : CircleCheck;
  return (
    <div
      onMouseEnter={() => setHeld(true)}
      onMouseLeave={() => setHeld(false)}
      onFocus={() => setHeld(true)}
      onBlur={() => setHeld(false)}
      className="fixed right-5 top-[100px] z-[900] flex max-w-[420px] items-center gap-3 rounded-lg border border-border-strong/40 ui2:border-line bg-bg-sidebar px-4 py-2.5 text-[12px] text-text-base shadow-lg"
    >
      <Icon size={13} className={`shrink-0 ${failed ? "text-warning" : "text-success"}`} aria-hidden="true" />
      <p role={failed ? "alert" : "status"} className="min-w-0 break-words">
        {text}
      </p>
      {refusal === null && (
        <button type="button" disabled={change!.undoing} onClick={() => void undoLastLink()} className="shrink-0 text-brand hover:underline disabled:opacity-40 ui2:text-text-base ui2:underline">
          {failed ? "Try again" : "Undo"}
        </button>
      )}
      <button type="button" aria-label="Dismiss" title="Dismiss" onClick={forgetLastLink} className={`-mr-2 shrink-0 ${ICON_BUTTON}`}>
        <X size={12} />
      </button>
    </div>
  );
}
