import { useEffect, useState } from "react";

/** A pull request to show, as its `owner/name` repository and number. */
export interface PullRef {
  repo: string;
  number: number;
}

/**
 * Asks to open one pull request in the Workspace's Pull Requests area,
 * from screens that do not hold it, such as a session's chat. App listens
 * and shows the area. The page takes the request when it mounts, or at once
 * when it is already showing. A request stays until a page takes it, and a
 * newer request replaces an older one.
 */
let pending: PullRef | null = null;
const listeners = new Set<(pull: PullRef) => void>();

/** Ask for `pull` to open on the Pull Requests page. */
export function requestOpenPull(pull: PullRef): void {
  pending = pull;
  for (const listener of listeners) listener(pull);
}

/**
 * Call `listener` for each later request. Returns the unsubscribe
 * function. App uses it to show the page.
 */
export function onOpenPullRequested(listener: (pull: PullRef) => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/**
 * Take the waiting request, if any, and forget it, so it opens once only.
 */
export function takePendingPull(): PullRef | null {
  const pull = pending;
  pending = null;
  return pull;
}

/**
 * The latest request for a page that takes requests (`active`), or null.
 * Each request is a new object, so a repeat request for the same pull
 * request still changes the value.
 */
export function usePullRequestedToOpen(active: boolean): PullRef | null {
  const [requested, setRequested] = useState<PullRef | null>(null);
  useEffect(() => {
    if (!active) return;
    // A request made before the page mounted. Taking it here, not while
    // rendering, keeps rendering free of side effects.
    const waiting = takePendingPull();
    if (waiting !== null) setRequested(waiting);
    return onOpenPullRequested(() => {
      const pull = takePendingPull();
      if (pull !== null) setRequested({ ...pull });
    });
  }, [active]);
  return requested;
}

/** Test hook: forget any waiting request and every listener. */
export function resetOpenPullForTests(): void {
  pending = null;
  listeners.clear();
}
