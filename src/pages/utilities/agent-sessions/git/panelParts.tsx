/** The button styles and the "Ask the agent instead" link the session's git panels share. */

import { AgentMark } from "../AgentMark";

export const LINK = "text-[11px] text-text-muted underline decoration-dotted underline-offset-[3px] hover:text-text-base disabled:opacity-40";
export const PLAIN = "h-6 px-2 rounded-md border border-border-strong/50 text-[11px] text-text-base hover:bg-surface-hover disabled:opacity-40";
export const PRIMARY = "h-6 px-2 rounded-md bg-brand hover:bg-brand-hover text-[11px] text-white disabled:opacity-40 disabled:cursor-not-allowed";

/**
 * "Ask the agent instead": sends the message the button sent before. A
 * small link, or a full button when `prominent`, for a step Automatic
 * cannot finish on its own.
 */
export function AskInstead({ onAsk, prominent = false }: { onAsk?: () => void; prominent?: boolean }) {
  if (onAsk === undefined) return null;
  return (
    <button type="button" onClick={() => onAsk()} className={prominent ? PLAIN : LINK}>
      <AgentMark />
      Ask the agent instead
    </button>
  );
}
