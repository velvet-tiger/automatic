import { createContext, useContext, useLayoutEffect, useMemo, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import TerminalPanel from "./TerminalPanel";

/**
 * Where a dock sits. `main` is the fallback under the main content area.
 * `pane` sits under one screen's working pane, such as the chat beside the
 * session list, and wins over `main` while it is on screen.
 */
export type TerminalDockKind = "main" | "pane";

interface Dock {
  kind: TerminalDockKind;
  element: HTMLElement;
}

type RegisterDock = (dock: Dock) => () => void;

const DockContext = createContext<RegisterDock | null>(null);

/** The dock the panel shows in: the newest `pane` dock, else the newest `main` dock. */
export function activeDock(docks: readonly Dock[]): Dock | null {
  for (let i = docks.length - 1; i >= 0; i--) {
    if (docks[i].kind === "pane") return docks[i];
  }
  return docks.length > 0 ? docks[docks.length - 1] : null;
}

/**
 * Renders the terminal panel once and moves it into the active
 * {@link TerminalDock}. The panel's element moves between docks rather than
 * remounting, so every shell keeps its screen when the user changes screen.
 * With no dock on screen, the panel waits off the page.
 */
export function TerminalDockProvider({ children }: { children: ReactNode }) {
  const [docks, setDocks] = useState<Dock[]>([]);
  const host = useMemo(() => {
    const el = document.createElement("div");
    el.className = "flex flex-col flex-shrink-0";
    return el;
  }, []);

  const register = useMemo<RegisterDock>(
    () => (dock) => {
      setDocks((prev) => [...prev, dock]);
      return () => setDocks((prev) => prev.filter((d) => d !== dock));
    },
    [],
  );

  const target = activeDock(docks)?.element ?? null;
  useLayoutEffect(() => {
    if (target === null) {
      host.remove();
    } else if (host.parentElement !== target) {
      target.appendChild(host);
    }
  }, [host, target]);

  return (
    <DockContext.Provider value={register}>
      {children}
      {createPortal(<TerminalPanel />, host)}
    </DockContext.Provider>
  );
}

/**
 * A place the terminal panel can show, at the bottom of a flex column.
 * Renders nothing visible unless it is the active dock.
 */
export function TerminalDock({ kind }: { kind: TerminalDockKind }) {
  const register = useContext(DockContext);
  const [element, setElement] = useState<HTMLDivElement | null>(null);
  useLayoutEffect(() => {
    if (register === null || element === null) return;
    return register({ kind, element });
  }, [register, element, kind]);
  return <div ref={setElement} data-terminal-dock={kind} className="flex flex-col flex-shrink-0" />;
}
