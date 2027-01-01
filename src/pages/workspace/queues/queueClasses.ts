import { UI2_BUTTON, UI2_PRIMARY_BUTTON, UI2_ROW_BUTTON } from "../../../lib/ui2Classes";

const FOCUS = "focus:outline-hidden focus-visible:ring-2 focus-visible:ring-brand/50";

/** The main action of a Queues view. */
export const QUEUE_PRIMARY_BUTTON = `shrink-0 rounded-md bg-brand px-3 py-1 text-[12px] font-medium text-white transition-colors hover:bg-brand-hover disabled:cursor-not-allowed disabled:opacity-50 ${FOCUS} ${UI2_PRIMARY_BUTTON}`;

/** Any other action of a Queues view. */
export const QUEUE_BUTTON = `shrink-0 rounded-md border border-border-strong/40 px-3 py-1 text-[12px] text-text-base transition-colors hover:bg-surface-hover disabled:cursor-not-allowed disabled:opacity-50 ${FOCUS} ${UI2_BUTTON}`;

/** An action of one queue or one row. */
export const QUEUE_ROW_BUTTON = `shrink-0 rounded-md border border-border-strong/40 px-2 py-0.5 text-[12px] text-text-muted transition-colors hover:bg-surface-hover hover:text-text-base ${FOCUS} disabled:cursor-not-allowed disabled:opacity-40 ${UI2_ROW_BUTTON}`;
