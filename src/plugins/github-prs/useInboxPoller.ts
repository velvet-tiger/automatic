/**
 * The background refresh of the pull request inbox.
 *
 * Once a minute it picks a rate from Settings: the open rate while any
 * Pull Requests page is open, the closed rate while none is. When the
 * stored list is at least that old it loads a new one. Checking each
 * minute, rather than waiting a whole rate, means a rate change applies at
 * the next check, and a Mac that slept refreshes soon after it wakes.
 *
 * The rate counts from the last attempt, not only the last success, so a
 * refresh that fails, or finds GitHub signed out, is not retried each
 * minute. It waits a whole rate.
 */

import { useEffect } from "react";
import { pullRequestRefreshRates, type PullRequestRefreshRates } from "../../lib/pullRequestRefreshSetting";
import {
  clearInbox,
  inboxState,
  markInboxAttempt,
  onFirstViewOpened,
  openViewCount,
  refreshInbox,
} from "./inboxStore";
import { getStatus, signInGone, type GitHubStatus } from "./types";

/** How often the poller checks whether the list is due. */
export const CHECK_INTERVAL_MS = 60 * 1000;

/**
 * Whether a refresh is due at `now`, when the last attempt (successful or
 * not) ended at `lastAttempt`. `rateMinutes` null means never. With no
 * attempt yet it is due.
 */
export function refreshDue(rateMinutes: number | null, lastAttempt: number | null, now: number): boolean {
  if (rateMinutes === null) return false;
  if (lastAttempt === null) return true;
  return now - lastAttempt >= rateMinutes * 60 * 1000;
}

/** The later of two times, either of which may be missing. */
function latest(a: number | null, b: number | null): number | null {
  if (a === null) return b;
  if (b === null) return a;
  return Math.max(a, b);
}

/**
 * Refresh the inbox when it is due under `rates`. Does nothing until the
 * rates are read, or while a refresh runs. When the sign-in cannot be
 * confirmed it waits a whole rate before asking again. It forgets the
 * stored list only when the sign-in is gone, not when GitHub could not
 * be reached.
 */
export async function checkInbox(rates: PullRequestRefreshRates | null): Promise<void> {
  if (rates === null) return;
  const rate = openViewCount() > 0 ? rates.open : rates.closed;
  const current = inboxState();
  const lastAttempt = latest(current.refreshedAt, current.attemptedAt);
  if (current.loading || !refreshDue(rate, lastAttempt, Date.now())) return;
  let status: GitHubStatus;
  try {
    status = await getStatus();
  } catch (e: unknown) {
    // The check after a whole rate tries again. The page shows its own
    // sign-in error.
    console.warn("[inboxPoller] could not check the GitHub sign-in, so the refresh waits:", e);
    markInboxAttempt();
    return;
  }
  if (status.login === null) {
    // The stored list belongs to an account that is no longer signed in.
    if (signInGone(status)) clearInbox();
    markInboxAttempt();
    return;
  }
  await refreshInbox();
}

/**
 * Keep the inbox fresh while mounted. Mount it once, while the Pull
 * Requests plugin is on. Also checks at once when the first Pull Requests
 * page opens.
 */
export function useInboxPoller(): void {
  useEffect(() => {
    let checking = false;
    const check = () => {
      if (checking) return;
      checking = true;
      void checkInbox(pullRequestRefreshRates()).finally(() => {
        checking = false;
      });
    };
    const timer = setInterval(check, CHECK_INTERVAL_MS);
    const stopListening = onFirstViewOpened(check);
    return () => {
      clearInterval(timer);
      stopListening();
    };
  }, []);
}

/** Runs [`useInboxPoller`]. Renders nothing. */
export function InboxPoller(): null {
  useInboxPoller();
  return null;
}
