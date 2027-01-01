import type { ReactNode } from "react";
import { TerminalDock } from "../../../components/terminal/TerminalDock";
import ColumnResizeHandle from "../../../components/ColumnResizeHandle";
import { clampSessionListWidth } from "../../../lib/sessionColumns";
import { useSessionColumnWidths } from "../../../lib/useSessionColumnWidths";
import { useOptionalRightPanel } from "../../../components/rightPanel/RightPanelContext";
import SessionList from "./SessionList";

/**
 * The session list column, with a divider, to the left of `children` (the
 * chat pane). A project's Sessions area and All sessions put it under their
 * top bar, so the bar spans the list as well and the area switcher stays put
 * when the user changes area. The list shows the provider's project filter.
 * The terminal panel docks under the chat pane, beside the list.
 * While the right panel is open, the list narrows to keep the chat pane at
 * its minimum. The saved width is kept, so it comes back when the panel
 * closes. The scrollbar's space is always reserved, so rows are as wide in a
 * short list as in one that scrolls.
 */
export default function SessionListLayout({ children }: { children: ReactNode }) {
  const [widths, setWidths] = useSessionColumnWidths();
  const rightPanel = useOptionalRightPanel();
  const panelWidth = rightPanel?.isOpen ? rightPanel.shownWidth : 0;
  const clampList = (width: number) => clampSessionListWidth(width, widths.projects, window.innerWidth - panelWidth);
  const listWidth = panelWidth > 0 ? clampList(widths.sessions) : widths.sessions;
  return (
    <div className="flex h-full min-h-0">
      <div
        data-testid="session-list-column"
        className="shrink-0 overflow-y-auto [scrollbar-gutter:stable] custom-scrollbar border-r border-border-strong/40 bg-bg-input py-3 px-3 ui2:border-line ui2:bg-transparent ui2:px-2 ui2:pt-2.5"
        style={{ width: listWidth }}
      >
        <SessionList />
      </div>
      <ColumnResizeHandle
        label="Resize the session list"
        width={listWidth}
        clamp={clampList}
        onChange={(sessions) => setWidths((prev) => ({ ...prev, sessions }))}
      />
      <div className="flex min-w-0 flex-1 flex-col">
        {children}
        <TerminalDock kind="pane" />
      </div>
    </div>
  );
}
