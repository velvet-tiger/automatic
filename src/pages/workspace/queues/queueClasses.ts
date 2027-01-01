import { UI2_BUTTON, UI2_PRIMARY_BUTTON } from "../../../lib/ui2Classes";

const FOCUS = "focus:outline-hidden focus-visible:ring-2 focus-visible:ring-brand/50";

/** The main action of a Queues view. */
export const QUEUE_PRIMARY_BUTTON = `shrink-0 rounded-md bg-brand px-3 py-1 text-[12px] font-medium text-white transition-colors hover:bg-brand-hover disabled:cursor-not-allowed disabled:opacity-50 ${FOCUS} ${UI2_PRIMARY_BUTTON}`;

/** Any other action of a Queues view. */
export const QUEUE_BUTTON = `shrink-0 rounded-md border border-border-strong/40 px-3 py-1 text-[12px] text-text-base transition-colors hover:bg-surface-hover disabled:cursor-not-allowed disabled:opacity-50 ${FOCUS} ${UI2_BUTTON}`;
