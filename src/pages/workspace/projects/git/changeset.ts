import type { GitStatus, GitTrustState } from "./gitTypes";
import { changeCount } from "./logic";

/** What is known about one repository of a changeset. Null until read. */
export interface RepositoryState {
  status: GitStatus | null;
  trust: GitTrustState | null;
}

/** What happened to one repository in an action over several. */
export type RepositoryResult = { repository: string; ok: true; text: string } | { repository: string; ok: false; text: string };

/** Why a commit leaves `state`'s repository out. Null when it can take part. Pure. */
export function commitBlocked(state: RepositoryState | undefined): string | null {
  if (state === undefined || state.status === null) return "Not read yet";
  if (state.trust?.trusted !== true) return "Not trusted for git actions";
  if (state.status.conflicted.length > 0) return "Has conflicts";
  if (state.status.staged.length === 0) return "Nothing staged";
  return null;
}

/** The repositories a commit goes to: the `included` ones that can take part, in the order of `names`. Pure. */
export function commitTargets(names: readonly string[], states: ReadonlyMap<string, RepositoryState>, excluded: ReadonlySet<string>): string[] {
  return names.filter((name) => !excluded.has(name) && commitBlocked(states.get(name)) === null);
}

/** The commit button's text for `count` repositories. Pure. */
export function commitAcrossLabel(count: number): string {
  if (count === 0) return "Commit";
  return count === 1 ? "Commit to 1 repository" : `Commit to ${count} repositories`;
}

/** A repository's changes in a few words. Pure. */
export function changesText(status: GitStatus): string {
  const changes = changeCount(status);
  if (changes === 0) return "No changes";
  return `${changes} ${changes === 1 ? "change" : "changes"}, ${status.staged.length} staged`;
}
