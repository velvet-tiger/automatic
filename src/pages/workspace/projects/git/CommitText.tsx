import { useLayoutEffect, useRef, useState } from "react";
import { useTextWrap } from "./textWrap";

/**
 * A commit's or stash's text in a flex row, taking the room the row has
 * left. It wraps while "Wrap text" is on. Otherwise long text scrolls
 * sideways in place, and joins the tab order only while it is cut off, so
 * the arrow keys can scroll it.
 */
export function CommitText({ text, className = "" }: { text: string; className?: string }) {
  const wrap = useTextWrap();
  const ref = useRef<HTMLSpanElement>(null);
  const [cutOff, setCutOff] = useState(false);

  useLayoutEffect(() => {
    const el = ref.current;
    if (el === null) return;
    const measure = () => setCutOff(!wrap && el.scrollWidth > el.clientWidth);
    measure();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    observer?.observe(el);
    return () => observer?.disconnect();
  }, [text, wrap]);

  return (
    <span
      ref={ref}
      {...(cutOff ? { tabIndex: 0, role: "group", "aria-label": text } : {})}
      className={`min-w-24 flex-1 ${
        wrap ? "wrap-anywhere" : "overflow-x-auto whitespace-nowrap custom-scrollbar focus:outline-none focus-visible:ring-1 focus-visible:ring-brand/50"
      } ${className}`}
    >
      {text}
    </span>
  );
}
