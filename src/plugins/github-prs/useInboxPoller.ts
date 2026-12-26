/**
 * The background refresh of the pull request inbox.
 *
 * Once a minute it picks a rate from Settings: the open rate while any
 * Pull Requests page is open, the closed rate while none is. When the
 * stored list is at least that old it loads a new one. Checking each
 * minute, rather than waiting a whole rate, means a rate change applies at
 * the next check, and a Mac that slept refreshes soon after it wakes.
 *
 * Each project whose Pull Requests area is open has its own list refreshed
 * at the open rate too. Its first load is the area's own job. A project
 * whose area is closed costs nothing.
 *
 * The rate counts from the last attempt, not only the last success, so a
 * refresh that fails, or finds GitHub signed out, is not retried each
 * minute. It waits a whole rate.
 *
 * The first check after start-up also tries once to preload the pull
 * request pages of the stored list, when no refresh is due. It needs the
 * sign-in confirmed as the list's account.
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
  type RefreshOptions,
} from "./inboxStore";
import { markPreloadTried, preloadPulls, pullsPreloaded } from "./pullPageStore";
import { markProjectAttempt, openProjectKeys, projectPullsState, refreshProjectPulls } from "./projectPullsStore";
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
 * The open projects whose list is due a refresh at `now`. One that never
 * tried to load is left to its area, which loads it as it opens.
 */
function dueProjects(rateMinutes: number | null, now: number): string[] {
  return openProjectKeys().filter((key) => {
    const { loading, attemptedAt } = projectPullsState(key);
    return !loading && attemptedAt !== null && refreshDue(rateMinutes, attemptedAt, now);
  });
}

/**
 * Refresh the inbox, and the lists of the projects whose area is open,
 * when each is due under `rates`. Does nothing until the
 * rates are read, or while a refresh runs. When no refresh is due and the
 * pages of the stored list have not preloaded since start-up, preloads
 * them for the account that is signed in. When the sign-in cannot be
 * confirmed it waits a whole rate before asking again. It forgets the
 * stored list only when the sign-in is gone, not when GitHub could not
 * be reached. `logged` shows the refresh in the Task Log.
 */
export async function checkInbox(rates: PullRequestRefreshRates | null, { logged = false }: RefreshOptions = {}): Promise<void> {
  if (rates === null) return;
  const rate = openViewCount() > 0 ? rates.open : rates.closed;
  const current = inboxState();
  const lastAttempt = latest(current.refreshedAt, current.attemptedAt);
  const now = Date.now();
  const due = !current.loading && refreshDue(rate, lastAttempt, now);
  const projects = dueProjects(rates.open, now);
  const preloadDue = !due && !current.loading && !pullsPreloaded() && current.inbox !== null;
  if (!due && !preloadDue && projects.length === 0) return;
  const markAttempts = () => {
    // A start-up preload that could not run does not push back the next refresh.
    if (due) markInboxAttempt();
    projects.forEach(markProjectAttempt);
  };
  // A refresh preloads too, so this check counts as the one start-up
  // preload try. A sign-in that cannot be read, or belongs to another
  // account, is then not asked about again each minute.
  if (due || preloadDue) markPreloadTried();
  let status: GitHubStatus;
  try {
    status = await getStatus();
  } catch (e: unknown) {
    // The check after a whole rate tries again. The page shows its own
    // sign-in error.
    console.warn("[inboxPoller] could not check the GitHub sign-in, so the refresh waits:", e);
    markAttempts();
    return;
  }
  if (status.login === null) {
    // The stored list belongs to an account that is no longer signed in.
    if (signInGone(status)) clearInbox();
    markAttempts();
    return;
  }
  // An area may have closed, or its list refreshed, while the sign-in was read.
  const refreshes = dueProjects(rates.open, Date.now()).map(refreshProjectPulls);
  if (due) {
    refreshes.push(refreshInbox({ logged }));
  } else if (preloadDue) {
    // The list may have been cleared or replaced while the sign-in was
    // read. Preload only the list that is still current, for its account.
    const list = inboxState().inbox;
    if (list !== null && list === current.inbox && list.login === status.login) preloadPulls(list);
  }
  await Promise.all(refreshes);
}

/**
 * Keep the inbox fresh while mounted. Mount it once, while the Pull
 * Requests plugin is on. Also checks at once when the first Pull Requests
 * page opens, and shows that refresh in the Task Log.
 */
export function useInboxPoller(): void {
  useEffect(() => {
    let checking = false;
    const check = (options: RefreshOptions = {}) => {
      if (checking) return;
      checking = true;
      void checkInbox(pullRequestRefreshRates(), options).finally(() => {
        checking = false;
      });
    };
    const timer = setInterval(() => check(), CHECK_INTERVAL_MS);
    // A refresh the user caused by opening the page shows in the Task Log.
    const stopListening = onFirstViewOpened(() => check({ logged: true }));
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
