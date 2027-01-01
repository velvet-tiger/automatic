import type { SessionState } from "../../../lib/agentSessions";

/** UI 2.0 draws the dot as a 7px disc, the same size wherever it sits, and hides the "●" character. */
const UI2_DOT =
  "ui2:inline-block ui2:size-[7px] ui2:rounded-full ui2:bg-current ui2:align-middle ui2:text-[0px] ui2:leading-none";

/**
 * The dot for a running session's state: amber when it needs the user, a
 * pulsing brand dot while a turn runs, green while it waits for the
 * user's next message, and grey or violet while it waits on others. A held session gets the On hold colour, and a
 * paused one its own. The session
 * list and the project column both draw it, so their colours match. It is
 * decorative: the text beside it says the state for screen readers.
 */
export default function SessionDot({ state }: { state: SessionState | "onHold" | "paused" }) {
  if (state === "onHold") {
    return (
      <span className={`text-on-hold ${UI2_DOT}`} aria-hidden="true" data-session-state={state}>
        ●
      </span>
    );
  }
  if (state === "paused") {
    return (
      <span className={`text-paused ${UI2_DOT}`} aria-hidden="true" data-session-state={state}>
        ●
      </span>
    );
  }
  if (state === "needsYou") {
    return (
      <span className={`text-warning ${UI2_DOT}`} aria-hidden="true" data-session-state={state}>
        ●
      </span>
    );
  }
  if (state === "working") {
    return (
      <span className={`text-brand animate-pulse ${UI2_DOT}`} aria-hidden="true" data-session-state={state}>
        ●
      </span>
    );
  }
  if (state === "onOthers") {
    return (
      <span className={`text-on-others ${UI2_DOT}`} aria-hidden="true" data-session-state={state}>
        ●
      </span>
    );
  }
  return (
    <span className={`text-success ${UI2_DOT}`} aria-hidden="true" data-session-state={state}>
      ●
    </span>
  );
}
