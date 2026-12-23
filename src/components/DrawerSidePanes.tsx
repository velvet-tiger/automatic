import type { ReactNode } from "react";

interface DrawerSidePanesProps {
  /** The drawer's main content. Takes the remaining width and height and scrolls itself. */
  children: ReactNode;
  /**
   * The "Used in" panes. Pass null when there is nothing to show, so no column renders.
   * An empty fragment is not null and would still draw an empty column.
   */
  panes: ReactNode | null;
}

/**
 * Lays out a drawer body as the main content plus a column of "Used in" panes.
 *
 * At 1024px of body width the column sits on the right, with each pane below the one before it.
 * Below that width the panes sit pinned under the content, full width.
 *
 * The switch is a container query on the body, not a window query. The drawer is a share of the
 * window (80vw, capped), so the width that decides whether there is room is the body's own width.
 */
export function DrawerSidePanes({ children, panes }: DrawerSidePanesProps) {
  return (
    <div className="@container flex-1 min-h-0 flex flex-col">
      <div className="flex-1 min-h-0 flex flex-col @[1024px]:flex-row">
        <div className="flex-1 min-h-0 min-w-0 flex flex-col">{children}</div>
        {panes && (
          <aside className="flex-shrink-0 border-t @[1024px]:border-t-0 @[1024px]:border-l border-border-strong/40 bg-bg-input/30 divide-y divide-border-strong/40 @[1024px]:w-72 @[1024px]:overflow-y-auto custom-scrollbar ui2:divide-line ui2:border-line ui2:bg-transparent">
            {panes}
          </aside>
        )}
      </div>
    </div>
  );
}
