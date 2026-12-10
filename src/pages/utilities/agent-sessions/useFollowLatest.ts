import { useCallback, useRef, useState, type RefObject } from "react";

/** How close to the bottom, in pixels, still counts as at the bottom. */
export const FOLLOW_THRESHOLD = 48;

/** The scroll position of a scrolling element. */
export interface ScrollMetrics {
  scrollTop: number;
  scrollHeight: number;
  clientHeight: number;
}

/** Whether `metrics` is at the bottom, or within `threshold` pixels of it. */
export function isNearBottom(metrics: ScrollMetrics, threshold: number = FOLLOW_THRESHOLD): boolean {
  return metrics.scrollHeight - metrics.scrollTop - metrics.clientHeight <= threshold;
}

/**
 * Whether the view follows new content after a scroll event. Reaching the
 * bottom turns following on. Only an upward scroll turns it off, so the
 * smooth scroll that follows new content, which only moves down, never
 * stops the following part way.
 */
export function nextFollowing(following: boolean, previousTop: number, metrics: ScrollMetrics): boolean {
  if (isNearBottom(metrics)) return true;
  if (metrics.scrollTop < previousTop) return false;
  return following;
}

/**
 * Keeps a scrolling conversation at its newest content until the user
 * scrolls up to read, and lets them return to it.
 *
 * Returns `following`, false while the user reads earlier content;
 * `onScroll`, for the element's scroll event; `follow`, which scrolls to the
 * bottom only while following, for when content changes; and `jumpToLatest`,
 * which scrolls to the bottom and follows again.
 */
export function useFollowLatest(ref: RefObject<HTMLElement | null>) {
  const [following, setFollowing] = useState(true);
  // The scroll handler and `follow` read the latest value between renders.
  const followingRef = useRef(true);
  const lastTop = useRef(0);

  const update = useCallback((next: boolean) => {
    if (followingRef.current === next) return;
    followingRef.current = next;
    setFollowing(next);
  }, []);

  const onScroll = useCallback(() => {
    const el = ref.current;
    if (!el) return;
    const next = nextFollowing(followingRef.current, lastTop.current, el);
    lastTop.current = el.scrollTop;
    update(next);
  }, [ref, update]);

  // Scroll the conversation itself. scrollIntoView would also scroll every
  // ancestor that overflows, including the overflow-hidden app root, and
  // move the whole window.
  const scrollToBottom = useCallback(() => {
    const el = ref.current;
    el?.scrollTo({ top: el.scrollHeight, behavior: "smooth" });
  }, [ref]);

  const follow = useCallback(() => {
    if (followingRef.current) scrollToBottom();
  }, [scrollToBottom]);

  const jumpToLatest = useCallback(() => {
    update(true);
    scrollToBottom();
  }, [update, scrollToBottom]);

  return { following, onScroll, follow, jumpToLatest };
}
