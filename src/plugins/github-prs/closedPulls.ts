/**
 * Pull requests known to be merged or closed, so a list that still holds
 * one as open leaves it out.
 *
 * GitHub's search lags a merge by seconds to minutes, and a request that
 * started before the merge answers after it. The inbox and each project's
 * list load apart from each other, so each is a source of its own: once a
 * source no longer lists a closed pull request it has caught up, and what
 * it says from then on is believed. Another source that has not caught up
 * still has its row left out. A pull request that changed after it closed,
 * such as a reopened one, shows again everywhere.
 *
 * Entries are filed under the login that saw the pull request close. Not
 * stored: the stored inbox is already saved without these rows.
 */

import { samePull } from "./logic";
import type { PullSummary } from "./types";

/** The source name of the inbox. */
export const INBOX_SOURCE = "inbox";

interface ClosedPull {
  login: string;
  repo: string;
  number: number;
  /** When it closed, in ms since the epoch. Infinity until GitHub says. */
  closedAt: number;
  /** The sources that stopped listing it. */
  caughtUp: Set<string>;
}

const closed = new Map<string, ClosedPull>();

function closedKey(login: string, repo: string, number: number): string {
  return `${login}\n${repo.toLowerCase()}#${number}`;
}

/** Record that a pull request closed at `closedAt`. The same time again changes nothing. */
export function recordClosed(login: string, repo: string, number: number, closedAt: number): void {
  const key = closedKey(login, repo, number);
  if (closed.get(key)?.closedAt === closedAt) return;
  closed.set(key, { login, repo, number, closedAt, caughtUp: new Set() });
}

/** When a pull request closed, or undefined when it is not known to be closed. */
export function closedTime(login: string, repo: string, number: number): number | undefined {
  return closed.get(closedKey(login, repo, number))?.closedAt;
}

/** Forget that a pull request closed, such as when it was reopened. */
export function forgetClosed(login: string, repo: string, number: number): void {
  closed.delete(closedKey(login, repo, number));
}

/** Forget every closed pull request. */
export function clearClosed(): void {
  closed.clear();
}

/**
 * `pulls`, a list `source` just loaded as `login`, without the pull
 * requests known to be closed. Marks `source` as caught up with each one
 * it no longer lists, unless `complete` says the list may lack open pull
 * requests of that repository. Forgets each one that changed since it closed.
 */
export function withoutClosed(
  login: string,
  source: string,
  pulls: PullSummary[],
  complete: (repo: string) => boolean,
): PullSummary[] {
  const hidden = new Set<PullSummary>();
  for (const [key, entry] of [...closed]) {
    if (entry.login !== login) continue;
    const row = pulls.find((pull) => samePull(pull, entry));
    if (row === undefined) {
      if (complete(entry.repo)) entry.caughtUp.add(source);
    } else if (Date.parse(row.updatedAt) > entry.closedAt) {
      closed.delete(key);
    } else if (!entry.caughtUp.has(source)) {
      hidden.add(row);
    }
  }
  return hidden.size === 0 ? pulls : pulls.filter((pull) => !hidden.has(pull));
}
