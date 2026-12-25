import {
  UI2_BOX,
  UI2_BUTTON,
  UI2_HEADING,
  UI2_PRIMARY_BUTTON,
} from "../../lib/ui2Classes";

/** Classes the Integrations screens share, matching the MCP server drawer. */
export const SECTION_LABEL = `block text-[11px] font-semibold text-text-muted tracking-wider uppercase mb-2 ${UI2_HEADING}`;
export const LIST_BOX = `rounded-lg border border-border-strong/40 bg-bg-input divide-y divide-border-strong/20 ${UI2_BOX} ui2:divide-line`;
export const ROW_BUTTON = `px-3 py-1.5 text-[12px] font-medium text-text-muted hover:text-text-base border border-border-strong/50 rounded whitespace-nowrap transition-colors disabled:opacity-50 ${UI2_BUTTON}`;
export const REMOVE_BUTTON =
  "flex items-center gap-1 px-2 py-1 text-[11px] font-medium text-text-muted hover:text-danger rounded transition-colors disabled:opacity-50";
export const PRIMARY_BUTTON = `flex items-center gap-1.5 px-3 py-1.5 bg-brand hover:bg-brand-hover text-white rounded text-[12px] font-medium transition-colors disabled:opacity-50 disabled:cursor-not-allowed shadow-sm ${UI2_PRIMARY_BUTTON}`;
export const QUIET_BUTTON =
  "px-2 py-1.5 text-[12px] text-text-muted hover:text-text-base transition-colors disabled:opacity-50";
