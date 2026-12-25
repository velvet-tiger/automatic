import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { Loader2 } from "lucide-react";
import { ErrorNote } from "../../../../components/integrations/ErrorNote";
import { isLocked, retryIntegrationRead, type IntegrationChange } from "../../../../lib/projectIntegrationChanges";

/** How long the command, or the read after it, runs before the message says that it is slow. */
const SLOW_AFTER_MS = 30_000;

/** Whether the command, or the read after it, has run for longer than usual. */
function useSlow(change: IntegrationChange): boolean {
  const { startedAt } = change;
  const [slowStart, setSlowStart] = useState<number | null>(null);
  const running = isLocked(change);
  useEffect(() => {
    if (!running) return;
    const timer = window.setTimeout(() => setSlowStart(startedAt), Math.max(0, startedAt + SLOW_AFTER_MS - Date.now()));
    return () => window.clearTimeout(timer);
  }, [running, startedAt]);
  return running && slowStart === startedAt;
}

/**
 * Says why the project takes no edits while its integrations change. The
 * status element is always there, because screen readers announce only what
 * changes inside one they already know.
 */
export function ProjectLockNotice({ projectKey, change }: { projectKey: string; change: IntegrationChange }) {
  const slow = useSlow(change);
  const locked = isLocked(change);
  const working = locked && change.readError === null;
  return (
    <div className="flex-shrink-0">
      <div
        className={
          working
            ? "flex items-center justify-between gap-3 border-b border-border-strong/35 bg-bg-input px-6 py-2 text-[12px] text-text-base ui2:border-line"
            : undefined
        }
      >
        <div role="status" className="min-w-0">
          {working && (
            <p className="flex items-center gap-2">
              <Loader2 size={12} className="flex-shrink-0 animate-spin text-text-muted" aria-hidden="true" />
              <span className="min-w-0 break-words">
                Updating {change.name}…{" "}
                <span className="text-text-muted">
                  {slow
                    ? "This is taking longer than usual. You can edit this project again when it is done."
                    : "You can edit this project again in a moment."}
                </span>
              </span>
            </p>
          )}
        </div>
        {/* While the command runs there is nothing to try again: it may still write. */}
        {working && slow && change.phase === "reading" && (
          <button
            type="button"
            onClick={() => retryIntegrationRead(projectKey)}
            className="flex-shrink-0 font-medium underline underline-offset-2"
          >
            Try again
          </button>
        )}
      </div>
      {locked && change.readError !== null && (
        <div className="border-b border-border-strong/35 px-6 py-2 ui2:border-line">
          <ErrorNote
            message={`The project could not be read again after the change to ${change.name}: ${change.readError}. You can edit it once it has been read.`}
            onRetry={() => retryIntegrationRead(projectKey)}
          />
        </div>
      )}
    </div>
  );
}

/**
 * Gives focus back when the open project unlocks, because a locked area cannot
 * keep it: to the element that had it, or to `fallback` when that is gone.
 * Focus the user has moved somewhere else meanwhile stays there.
 */
export function useFocusAfterLock(projectKey: string | null, locked: boolean, fallback: RefObject<HTMLElement | null>): void {
  /** `focused` is undefined unless the project locked while it was open. */
  const before = useRef<{ key: string | null; locked: boolean; focused?: Element | null }>({ key: null, locked: false });
  useLayoutEffect(() => {
    const last = before.current;
    if (last.key !== projectKey) {
      before.current = { key: projectKey, locked };
      return;
    }
    if (last.locked === locked) return;
    before.current = { key: projectKey, locked, focused: locked ? document.activeElement : undefined };
    if (locked || last.focused === undefined) return;
    const now = document.activeElement;
    if (now !== null && now !== document.body && now !== last.focused) return;
    if (last.focused instanceof HTMLElement && last.focused !== document.body && last.focused.isConnected) last.focused.focus();
    if (document.activeElement === null || document.activeElement === document.body) fallback.current?.focus();
  });
}
