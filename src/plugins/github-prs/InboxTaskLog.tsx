/**
 * Shows pull request list refreshes in the Task Log.
 *
 * A refresh the user asked for (opening a Pull Requests page, or Refresh)
 * gets a running entry that becomes its result. A timed background refresh
 * shows only when it fails, so the panel does not open every few minutes.
 * The same background failure shows once, until a refresh works again, so
 * a Mac with no network does not open the panel at each rate.
 */

import { useEffect, useRef } from "react";
import { useTaskLog, type TaskLogStatus } from "../../contexts/TaskLogContext";
import { useInboxState, type InboxState } from "./inboxStore";

export const REFRESH_RUNNING_MESSAGE = "Refreshing pull requests…";

/** One Task Log line. */
export interface RefreshLogLine {
  message: string;
  status: TaskLogStatus;
}

/**
 * The line for a refresh that ended, given the state after it and the
 * `refreshedAt` from when it started. A new `refreshedAt` means it worked.
 * No error and no new list means [`clearInbox`] dropped it, such as when
 * GitHub was signed out.
 */
export function refreshEndLine(after: InboxState, refreshedAtBefore: number | null): RefreshLogLine {
  if (after.error !== null) return { message: `Could not refresh pull requests: ${after.error}`, status: "error" };
  if (after.inbox !== null && after.refreshedAt !== refreshedAtBefore) {
    const count = after.inbox.pulls.length;
    const noun = count === 1 ? "open pull request" : "open pull requests";
    return { message: `Pull requests refreshed: ${count} ${noun}`, status: "success" };
  }
  return { message: "Pull request refresh stopped", status: "interrupted" };
}

/** Bridges the inbox store to the Task Log. Mount once, with the poller. Renders nothing. */
export function InboxTaskLog(): null {
  const { log, update } = useTaskLog();
  const state = useInboxState();
  // The running refresh: its Task Log entry when it is logged, and the
  // `refreshedAt` it started from.
  const running = useRef<{ entry: string | null; refreshedAt: number | null } | null>(null);
  // The background failure already shown, so it is not shown again.
  const shownFailure = useRef<string | null>(null);

  useEffect(() => {
    const current = running.current;
    if (state.loading) {
      if (current === null) {
        running.current = {
          entry: state.logged ? log(REFRESH_RUNNING_MESSAGE, "running") : null,
          refreshedAt: state.refreshedAt,
        };
      } else if (state.logged && current.entry === null) {
        // A page opened, or Refresh was chosen, while a background refresh ran.
        current.entry = log(REFRESH_RUNNING_MESSAGE, "running");
      }
      return;
    }
    if (current === null) return;
    running.current = null;
    const line = refreshEndLine(state, current.refreshedAt);
    if (line.status !== "error") shownFailure.current = null;
    if (current.entry !== null) {
      update(current.entry, line.message, line.status);
    } else if (line.status === "error" && shownFailure.current !== line.message) {
      shownFailure.current = line.message;
      log(line.message, line.status);
    }
  }, [state, log, update]);

  return null;
}
