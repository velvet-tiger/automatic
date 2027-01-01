import { Sparkles } from "lucide-react";

/**
 * The sparkle before the label of every button that messages the agent, so
 * it does not look like a button that Automatic carries out itself. Hidden
 * from screen readers: the button's tooltip or label says what it does.
 */
export function AgentMark() {
  return <Sparkles size={11} className="mr-1 inline-block shrink-0 align-[-1px]" aria-hidden="true" data-agent-mark="" />;
}
