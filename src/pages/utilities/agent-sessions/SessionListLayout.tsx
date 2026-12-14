import type { ReactNode } from "react";
import { TerminalDock } from "../../../components/terminal/TerminalDock";
import ColumnResizeHandle from "../../../components/ColumnResizeHandle";
import { clampSessionListWidth } from "../../../lib/sessionColumns";
import { useSessionColumnWidths } from "../../../lib/useSessionColumnWidths";
import SessionList from "./SessionList";

/**
 * The session list column, with a divider, to the left of `children` (the
 * chat pane). A project's Sessions area and All sessions put it under their
 * top bar, so the bar spans the list as well and the area switcher stays put
 * when the user changes area. The list shows the provider's project filter.
 * The terminal panel docks under the chat pane, beside the list.
 */
export default function SessionListLayout({ children }: { children: ReactNode }) {
  const [widths, setWidths] = useSessionColumnWidths();
  return (
    <div className="flex h-full min-h-0">
      <div
        data-testid="session-list-column"
        className="shrink-0 overflow-y-auto custom-scrollbar border-r border-border-strong/40 bg-bg-input py-3 px-3"
        style={{ width: widths.sessions }}
      >
        <SessionList />
      </div>
      <ColumnResizeHandle
        label="Resize the session list"
        width={widths.sessions}
        clamp={(width) => clampSessionListWidth(width, widths.projects, window.innerWidth)}
        onChange={(sessions) => setWidths((prev) => ({ ...prev, sessions }))}
      />
      <div className="flex min-w-0 flex-1 flex-col">
        {children}
        <TerminalDock kind="pane" />
      </div>
    </div>
  );
}
