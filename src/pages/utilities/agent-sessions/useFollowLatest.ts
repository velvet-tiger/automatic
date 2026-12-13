import {
  useCallback,
  useRef,
  useState,
  type KeyboardEvent,
  type RefObject,
  type WheelEvent,
} from "react";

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
 * Whether the view follows new content after a scroll event.
 *
 * Any upward scroll turns following off, even within the threshold, so the
 * first small step of a trackpad scroll is enough to stop new text pulling
 * the view back down. The one exception is a view sitting exactly at the
 * bottom: when content shrinks the browser clamps `scrollTop` down, which
 * looks like an upward scroll but is not the user's. A downward scroll that
 * reaches the threshold turns following back on. The smooth scroll that
 * follows new content only moves down, so it never stops the following.
 */
export function nextFollowing(following: boolean, previousTop: number, metrics: ScrollMetrics): boolean {
  if (isNearBottom(metrics, 1)) return true;
  if (metrics.scrollTop < previousTop) return false;
  if (isNearBottom(metrics)) return true;
  return following;
}

/** Keys that scroll a focused conversation toward earlier content. */
const UPWARD_KEYS = new Set(["ArrowUp", "PageUp", "Home"]);

/**
 * Keeps a scrolling conversation at its newest content until the user
 * scrolls up to read, and lets them return to it.
 *
 * Returns `following`, false while the user reads earlier content;
 * `onScroll`, for the element's scroll event; `onWheel` and `onKeyDown`,
 * which stop following as soon as the user asks to move up, before the next
 * content update can start another scroll down; `follow`, which scrolls to the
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

  // Stop on the user's intent, not only on the scroll it causes: a scroll
  // down to new content can start between the input and its scroll event.
  // A view that cannot move up (content shorter than the view, or already at
  // the top) has nothing to read above, so it keeps following.
  const stopIfCanMoveUp = useCallback(() => {
    const el = ref.current;
    if (el && el.scrollTop > 0) update(false);
  }, [ref, update]);

  const onWheel = useCallback(
    (event: WheelEvent<HTMLElement>) => {
      if (event.deltaY < 0) stopIfCanMoveUp();
    },
    [stopIfCanMoveUp],
  );

  const onKeyDown = useCallback(
    (event: KeyboardEvent<HTMLElement>) => {
      if (UPWARD_KEYS.has(event.key)) stopIfCanMoveUp();
    },
    [stopIfCanMoveUp],
  );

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

  return { following, onScroll, onWheel, onKeyDown, follow, jumpToLatest };
}
