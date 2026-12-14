import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { FileDiff, PanelRight, PanelRightClose, Plus, SquareTerminal, type LucideIcon } from "lucide-react";
import ColumnResizeHandle from "../ColumnResizeHandle";
import { useTerminal } from "../terminal/TerminalContext";
import { useAgentSessions } from "../../pages/utilities/agent-sessions/AgentSessionsProvider";
import ChangesSection from "../../pages/utilities/agent-sessions/changes/ChangesSection";
import {
  clampRightPanelWidth,
  isRightPanelShortcut,
  maxRightPanelWidth,
  RIGHT_PANEL_SHORTCUT_LABEL,
  RIGHT_PANEL_SURFACES,
  surfaceForKey,
  type RightPanelSurface,
  type RightPanelSurfaceId,
} from "../../lib/rightPanel";
import { useRightPanel } from "./RightPanelContext";

const SURFACE_ICON: Record<RightPanelSurfaceId, LucideIcon> = {
  terminal: SquareTerminal,
  changes: FileDiff,
};

/**
 * Toggles the right panel. Sits in the top bar with the other app-wide
 * buttons. The panel's shortcut works on every screen.
 */
export function RightPanelToggleButton() {
  const { isOpen, toggle } = useRightPanel();
  const label = isOpen ? `Hide right panel (${RIGHT_PANEL_SHORTCUT_LABEL})` : `Show right panel (${RIGHT_PANEL_SHORTCUT_LABEL})`;
  return (
    <button
      onClick={toggle}
      className={`flex items-center justify-center w-[26px] h-[26px] rounded-md transition-colors ${
        isOpen ? "bg-bg-sidebar text-text-base" : "text-text-muted hover:bg-bg-sidebar hover:text-text-base"
      }`}
      aria-label={label}
      aria-pressed={isOpen}
      title={label}
    >
      <PanelRight size={14} />
    </button>
  );
}

/** Toggles the right panel on ⌥⌘B (Ctrl+Alt+B off macOS), even while a shell has keyboard focus. */
export function useRightPanelShortcut(toggle: () => void): void {
  useEffect(() => {
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (!isRightPanelShortcut(event)) return;
      event.preventDefault();
      toggle();
    };
    // Capture runs before the shell's own key handling.
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [toggle]);
}

/** The list of surfaces the panel can show. Each row's letter opens it while focus is in the list. */
function Picker({ onPick, focusNonce }: { onPick: (surface: RightPanelSurface) => void; focusNonce: number }) {
  const first = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (focusNonce > 0) first.current?.focus();
  }, [focusNonce]);

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const surface = surfaceForKey(event);
    if (!surface) return;
    event.preventDefault();
    onPick(surface);
  };

  return (
    <div onKeyDown={onKeyDown} className="flex flex-1 flex-col items-center justify-center gap-3 p-4">
      <h2 id="right-panel-picker" className="text-[13px] font-medium text-text-base">
        Open a surface
      </h2>
      <ul aria-labelledby="right-panel-picker" className="flex w-full max-w-[240px] flex-col gap-0.5">
        {RIGHT_PANEL_SURFACES.map((surface, index) => {
          const Icon = SURFACE_ICON[surface.id];
          return (
            <li key={surface.id}>
              <button
                ref={index === 0 ? first : undefined}
                onClick={() => onPick(surface)}
                aria-keyshortcuts={surface.letter.toUpperCase()}
                className="flex w-full items-center gap-2 h-8 px-2.5 rounded-md text-[12px] text-text-muted hover:bg-bg-sidebar hover:text-text-base focus-visible:bg-bg-sidebar focus-visible:text-text-base outline-none"
              >
                <Icon size={14} className="shrink-0" />
                <span className="flex-1 text-left">{surface.label}</span>
                <kbd aria-hidden="true" className="shrink-0 rounded bg-bg-sidebar px-1.5 py-0.5 font-sans text-[10px] text-text-muted">
                  {surface.letter.toUpperCase()}
                </kbd>
              </button>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

/** The open agent session's changed files, or a note when no session is open. */
function ChangesSurface() {
  const { feed, sessions } = useAgentSessions();
  if (!feed) {
    return <p className="p-4 text-[12px] text-text-muted">Open an agent session to see its changes.</p>;
  }
  const session = sessions.find((s) => s.id === feed.sessionId);
  // The same rule as the session's own Changes section: a turn runs only while the session does.
  const turnActive = session !== undefined && session.running && !feed.view.exited && feed.view.turnActive;
  return (
    <div className="flex-1 min-h-0 overflow-y-auto custom-scrollbar">
      <ChangesSection key={feed.sessionId} sessionId={feed.sessionId} turnActive={turnActive} />
    </div>
  );
}

/**
 * The right panel, docked on the right of every screen. It opens on a
 * picker of surfaces, and its left edge sets its width. A closed panel
 * keeps its surface, so it shows again where the user left it.
 */
export default function RightPanel() {
  const { isOpen, width, surface, hide, setWidth, saveWidth, openSurface, closeSurface } = useRightPanel();
  const terminal = useTerminal();
  const [dragging, setDragging] = useState(false);
  const draggingRef = useRef(false);
  const [focusNonce, setFocusNonce] = useState(0);
  // Starts as the saved state, so a panel open at launch does not take focus.
  const wasOpen = useRef(isOpen);

  // Opening the panel on the picker moves focus there, so a letter key works at once.
  useEffect(() => {
    if (isOpen && !wasOpen.current && surface === null) setFocusNonce((n) => n + 1);
    wasOpen.current = isOpen;
  }, [isOpen, surface]);

  const pick = (picked: RightPanelSurface) => {
    if (picked.id === "terminal") {
      // The terminal stays in the bottom panel. A shell can feed only one
      // view, so a second view here would take the screen from the first.
      // `show` focuses the active tab, or opens one when there is none.
      terminal.show();
      return;
    }
    openSurface(picked.id);
  };

  const backToPicker = () => {
    closeSurface();
    setFocusNonce((n) => n + 1);
  };

  const current = RIGHT_PANEL_SURFACES.find((s) => s.id === surface) ?? null;

  return (
    <>
      {isOpen && (
        <ColumnResizeHandle
          label="Resize the right panel"
          width={width}
          grows="left"
          clamp={(next) => clampRightPanelWidth(next, maxRightPanelWidth(window.innerWidth))}
          onChange={(next) => {
            setWidth(next);
            // A drag saves once, when it ends. A key press saves at once.
            if (!draggingRef.current) saveWidth();
          }}
          onDragChange={(next) => {
            draggingRef.current = next;
            setDragging(next);
            if (!next) saveWidth();
          }}
        />
      )}
      <aside
        aria-label="Right panel"
        aria-hidden={!isOpen}
        // A closed panel's buttons must leave the tab order too.
        inert={!isOpen}
        className={`relative flex-shrink-0 flex flex-col bg-bg-input overflow-hidden ${
          isOpen ? "border-l border-border-strong/40" : ""
        } ${dragging ? "" : "transition-[width] duration-200 ease-out"}`}
        style={{ width: isOpen ? width : 0 }}
      >
        {/* A fixed width keeps the content from reflowing while the panel slides. */}
        <div className="flex flex-1 min-h-0 flex-col" style={{ width }}>
          <div className="flex items-center gap-1 h-9 px-2 border-b border-border-strong/40 select-none">
            <button
              onClick={backToPicker}
              className="flex items-center justify-center w-[26px] h-[26px] rounded-md text-text-muted hover:bg-bg-sidebar hover:text-text-base shrink-0"
              aria-label="Open a surface"
              title="Open a surface"
            >
              <Plus size={14} />
            </button>
            {current && <span className="truncate text-[12px] text-text-base">{current.label}</span>}
            <button
              onClick={hide}
              className="ml-auto flex items-center justify-center w-[26px] h-[26px] rounded-md text-text-muted hover:bg-bg-sidebar hover:text-text-base shrink-0"
              aria-label="Hide right panel"
              title={`Hide right panel (${RIGHT_PANEL_SHORTCUT_LABEL})`}
            >
              <PanelRightClose size={14} />
            </button>
          </div>
          <div className="flex flex-1 min-h-0 flex-col">
            {surface === null && <Picker onPick={pick} focusNonce={focusNonce} />}
            {surface === "changes" && <ChangesSurface />}
          </div>
        </div>
      </aside>
    </>
  );
}
