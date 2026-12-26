import type { ReactNode } from "react";

/**
 * Render backend problem text, where `backtick-wrapped` spans are commands or
 * paths, with those spans as inline code.
 */
export function renderInlineCode(text: string): ReactNode[] {
  return text.split(/(`[^`]+`)/).map((part, i) =>
    part.length > 2 && part.startsWith("`") && part.endsWith("`") ? (
      <code key={i} className="font-mono text-[10px] bg-bg-sidebar border border-border-strong/50 rounded px-1 py-px select-all">
        {part.slice(1, -1)}
      </code>
    ) : (
      part
    ),
  );
}
