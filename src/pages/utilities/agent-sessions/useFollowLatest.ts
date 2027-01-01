import {
  useCallback,
  useEffect,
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
 * Any upward scroll by the user turns following off, even within the
 * threshold, so the first small step is enough to stop new text pulling the
 * view back down. An upward move the user did not make (`byUser` false)
 * changes nothing: when content shrinks the browser clamps `scrollTop`, and
 * if it grows again before the scroll event, the view is left above the
 * bottom. A downward scroll that reaches the threshold turns following back
 * on. The scroll that follows new content only moves down, so it never stops
 * the following.
 */
export function nextFollowing(
  following: boolean,
  previousTop: number,
  metrics: ScrollMetrics,
  byUser: boolean,
): boolean {
  if (isNearBottom(metrics, 1)) return true;
  if (metrics.scrollTop < previousTop) return following && !byUser;
  if (isNearBottom(metrics)) return true;
  return following;
}

/** Keys that scroll a focused conversation toward earlier content. */
const UPWARD_KEYS = new Set(["ArrowUp", "PageUp", "Home"]);

/** Whether a key press scrolls toward earlier content. */
function isUpwardKey(event: { key: string; shiftKey: boolean }): boolean {
  return UPWARD_KEYS.has(event.key) || (event.key === " " && event.shiftKey);
}

/** How long after an upward key press, in ms, an upward scroll counts as caused by it. */
const KEY_SCROLL_MS = 500;

/**
 * Keeps a scrolling conversation at its newest content until the user
 * scrolls up to read, and lets them return to it.
 *
 * Returns `following`, false while the user reads earlier content;
 * `onScroll`, for the element's scroll event; `onWheel` and `onKeyDown`,
 * which stop following as soon as the user asks to move up, before the next
 * content update can start another scroll down; `follow`, which scrolls to the
 * bottom only while following, for when content changes; `jumpToLatest`,
 * which scrolls to the bottom and follows again; and `stopFollowing`, for
 * when the app itself takes the user to earlier content.
 *
 * It also follows when the view changes size, and when the content does
 * until the user first presses in it. After that a size change can be a block
 * they expanded, which must not pull the view down.
 */
export function useFollowLatest(ref: RefObject<HTMLElement | null>) {
  const [following, setFollowing] = useState(true);
  // The scroll handler and `follow` read the latest value between renders.
  const followingRef = useRef(true);
  const lastTop = useRef(0);
  // What the user is doing, to tell their scroll from a layout change.
  const pointerHeld = useRef(false);
  const upwardKeyAt = useRef(-Infinity);

  const update = useCallback((next: boolean) => {
    if (followingRef.current === next) return;
    followingRef.current = next;
    setFollowing(next);
  }, []);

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
      if (isUpwardKey(event)) stopIfCanMoveUp();
    },
    [stopIfCanMoveUp],
  );

  // Scroll the conversation itself. scrollIntoView would also scroll every
  // ancestor that overflows, including the overflow-hidden app root, and
  // move the whole window.
  const scrollToBottom = useCallback(() => {
    const el = ref.current;
    if (!el) return;
    // A long way down, as when a session opens, goes there at once.
    const far = !isNearBottom(el, el.clientHeight * 2);
    el.scrollTo({ top: el.scrollHeight, behavior: far ? "auto" : "smooth" });
  }, [ref]);

  const follow = useCallback(() => {
    if (followingRef.current) scrollToBottom();
  }, [scrollToBottom]);

  const onScroll = useCallback(() => {
    const el = ref.current;
    if (!el) return;
    const movedUp = el.scrollTop < lastTop.current;
    const byUser = pointerHeld.current || performance.now() - upwardKeyAt.current < KEY_SCROLL_MS;
    const next = nextFollowing(followingRef.current, lastTop.current, el, byUser);
    lastTop.current = el.scrollTop;
    update(next);
    // A layout change moved the view off the bottom, so go back to it.
    if (movedUp && next && !isNearBottom(el, 1)) scrollToBottom();
  }, [ref, update, scrollToBottom]);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const content = el.firstElementChild;
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => follow());
    observer?.observe(el);
    if (content) observer?.observe(content);

    // A press on the scrollbar targets the scroller itself.
    const press = () => {
      pointerHeld.current = true;
      if (content) observer?.unobserve(content);
    };
    const release = () => {
      pointerHeld.current = false;
    };
    // The release of a scrollbar drag may not be reported; a later move is.
    const move = (event: PointerEvent) => {
      if (event.buttons === 0) release();
    };
    // On the window: after a click in the text the page, not the
    // conversation, has the focus, but the keys still scroll it.
    const key = (event: globalThis.KeyboardEvent) => {
      if (isUpwardKey(event)) upwardKeyAt.current = performance.now();
      if (content && event.target instanceof Node && el.contains(event.target)) observer?.unobserve(content);
    };
    el.addEventListener("pointerdown", press, true);
    window.addEventListener("pointerup", release, true);
    window.addEventListener("pointercancel", release, true);
    window.addEventListener("pointermove", move, true);
    window.addEventListener("keydown", key, true);
    return () => {
      observer?.disconnect();
      el.removeEventListener("pointerdown", press, true);
      window.removeEventListener("pointerup", release, true);
      window.removeEventListener("pointercancel", release, true);
      window.removeEventListener("pointermove", move, true);
      window.removeEventListener("keydown", key, true);
    };
  }, [ref, follow]);

  const jumpToLatest = useCallback(() => {
    update(true);
    scrollToBottom();
  }, [update, scrollToBottom]);

  return { following, onScroll, onWheel, onKeyDown, follow, jumpToLatest, stopFollowing: stopIfCanMoveUp };
}
