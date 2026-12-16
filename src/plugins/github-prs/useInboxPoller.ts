/**
 * The background refresh of the pull request inbox.
 *
 * Once a minute it picks a rate from Settings: the open rate while any
 * Pull Requests page is open, the closed rate while none is. When the
 * stored list is at least that old it loads a new one. Checking each
 * minute, rather than waiting a whole rate, means a rate change applies at
 * the next check, and a Mac that slept refreshes soon after it wakes.
 */

import { useEffect } from "react";
import { pullRequestRefreshRates, type PullRequestRefreshRates } from "../../lib/pullRequestRefreshSetting";
import { inboxState, onFirstViewOpened, openViewCount, refreshInbox } from "./inboxStore";
import { getStatus } from "./types";

/** How often the poller checks whether the list is due. */
export const CHECK_INTERVAL_MS = 60 * 1000;

/**
 * Whether a list that loaded at `refreshedAt` is due for a refresh at
 * `now`. `rateMinutes` null means never. A list that never loaded is due.
 */
export function refreshDue(rateMinutes: number | null, refreshedAt: number | null, now: number): boolean {
  if (rateMinutes === null) return false;
  if (refreshedAt === null) return true;
  return now - refreshedAt >= rateMinutes * 60 * 1000;
}

/**
 * Refresh the inbox when it is due under `rates`. Does nothing until the
 * rates are read, while a refresh runs, or while GitHub is not signed in.
 */
export async function checkInbox(rates: PullRequestRefreshRates | null): Promise<void> {
  if (rates === null) return;
  const rate = openViewCount() > 0 ? rates.open : rates.closed;
  const current = inboxState();
  if (current.loading || !refreshDue(rate, current.refreshedAt, Date.now())) return;
  let login: string | null;
  try {
    login = (await getStatus()).login;
  } catch (e: unknown) {
    // The next check tries again. The page shows its own sign-in error.
    console.warn("[inboxPoller] could not check the GitHub sign-in, so the refresh waits:", e);
    return;
  }
  if (login === null) return;
  await refreshInbox(login);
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
