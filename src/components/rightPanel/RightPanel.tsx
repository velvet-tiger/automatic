import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type RefObject } from "react";
import { FileDiff, PanelRight, PanelRightClose, Plus, SquareTerminal, X, type LucideIcon } from "lucide-react";
import ColumnResizeHandle from "../ColumnResizeHandle";
import { hasEnded, useTerminal } from "../terminal/TerminalContext";
import TerminalTabBody from "../terminal/TerminalTabBody";
import { useAgentSessions } from "../../pages/utilities/agent-sessions/AgentSessionsProvider";
import ChangesSection from "../../pages/utilities/agent-sessions/changes/ChangesSection";
import { useAgentSessionsEnabled } from "../../lib/agentSessionsSetting";
import {
  isRightPanelShortcut,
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
        isOpen ? "bg-bg-sidebar text-text-base ui2:bg-selected" : "text-text-muted hover:bg-bg-sidebar hover:text-text-base ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base"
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

/**
 * The list of surfaces the panel can show. Each row's letter opens it while
 * focus is in the list. Changes shows only while agents are on, since only
 * an agent session has changes to show.
 */
function Picker({ onPick, focusNonce }: { onPick: (surface: RightPanelSurface) => void; focusNonce: number }) {
  const agentsOn = useAgentSessionsEnabled() === true;
  const surfaces = RIGHT_PANEL_SURFACES.filter((s) => s.id !== "changes" || agentsOn);
  const first = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (focusNonce > 0) first.current?.focus();
  }, [focusNonce]);

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const surface = surfaceForKey(event);
    if (!surface || !surfaces.includes(surface)) return;
    event.preventDefault();
    onPick(surface);
  };

  return (
    <div onKeyDown={onKeyDown} className="flex flex-1 flex-col items-center justify-center gap-3 p-4">
      <h2 id="right-panel-picker" className="text-[13px] font-medium text-text-base">
        Open a surface
      </h2>
      <ul aria-labelledby="right-panel-picker" className="flex w-full max-w-[240px] flex-col gap-0.5">
        {surfaces.map((surface, index) => {
          const Icon = SURFACE_ICON[surface.id];
          return (
            <li key={surface.id}>
              <button
                ref={index === 0 ? first : undefined}
                onClick={() => onPick(surface)}
                aria-keyshortcuts={surface.letter.toUpperCase()}
                className="flex w-full items-center gap-2 h-8 px-2.5 rounded-md text-[12px] text-text-muted hover:bg-bg-sidebar hover:text-text-base focus-visible:bg-bg-sidebar focus-visible:text-text-base outline-none ui2:hover:bg-hovered ui2:focus-visible:bg-selected"
              >
                <Icon size={14} className="shrink-0" />
                <span className="flex-1 text-left">{surface.label}</span>
                <kbd aria-hidden="true" className="shrink-0 rounded bg-bg-sidebar px-1.5 py-0.5 font-sans text-[10px] text-text-muted ui2:bg-transparent ui2:text-text-subtle">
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

/** The open agent session's changed files, or a note when no session is open or an orchestrator is. */
function ChangesSurface() {
  const { feed, sessions, orchestrators, orchestratorId } = useAgentSessions();
  if (orchestratorId !== null || (feed && orchestrators.some((o) => o.run?.id === feed.sessionId))) {
    return (
      <p className="p-4 text-[12px] text-text-muted">
        An orchestrator changes no files itself. Open one of its sessions to see that session's changes.
      </p>
    );
  }
  if (!feed) {
    return <p className="p-4 text-[12px] text-text-muted">Open an agent session to see its changes.</p>;
  }
  const session = sessions.find((s) => s.id === feed.sessionId);
  // The same rule as the session's own Changes section: a turn runs only while the session does.
  const turnActive = session !== undefined && session.running && !feed.view.exited && feed.view.turnActive;
  return (
    <div className="flex-1 min-h-0 overflow-y-auto custom-scrollbar px-2.5 py-3 text-[12px]">
      <ChangesSection key={feed.sessionId} sessionId={feed.sessionId} turnActive={turnActive} />
    </div>
  );
}

/**
 * The right panel, docked on the right of every screen. It opens on a
 * picker of surfaces, and its left edge sets its width. A closed panel
 * keeps its surface, so it shows again where the user left it.
 *
 * Its terminal is its own: one shell in the home folder, apart from the
 * bottom panel's tabs. It runs on until the user closes it.
 *
 * `besideRef` is the main content to its left. The panel measures the room
 * the two share, so it never squeezes the main content below its minimum.
 * Without it, the window width stands in for that room.
 */
export default function RightPanel({ besideRef }: { besideRef?: RefObject<HTMLElement | null> }) {
  const { isOpen, shownWidth, surface, hide, setWidth, setAvailableWidth, saveWidth, openSurface, closeSurface } = useRightPanel();
  const asideRef = useRef<HTMLElement>(null);
  const { sideTerminal, openSideTerminal, closeSideTerminal } = useTerminal();
  const [dragging, setDragging] = useState(false);
  const draggingRef = useRef(false);
  const [focusNonce, setFocusNonce] = useState(0);
  // Starts as the saved state, so a panel open at launch does not take focus.
  const wasOpen = useRef(isOpen);

  // Opening the panel moves focus to the picker, so a letter key works at
  // once, or to the running terminal. An ended one keeps its last output.
  useEffect(() => {
    if (isOpen && !wasOpen.current) {
      if (surface === null) setFocusNonce((n) => n + 1);
      else if (surface === "terminal" && sideTerminal && !hasEnded(sideTerminal)) openSideTerminal();
    }
    wasOpen.current = isOpen;
  }, [isOpen, openSideTerminal, sideTerminal, surface]);

  useLayoutEffect(() => {
    const aside = asideRef.current;
    const beside = besideRef?.current ?? null;
    const row = aside?.parentElement ?? null;
    if (!aside) return;
    const measure = () => {
      // The room runs from the main content's left edge to the row's right
      // edge. Unlike the two widths, the edges hold even when a panel too
      // wide for the row squeezes the main content to nothing.
      const room = beside && row ? row.getBoundingClientRect().right - beside.getBoundingClientRect().left : window.innerWidth;
      setAvailableWidth(Math.round(room));
    };
    measure();
    window.addEventListener("resize", measure);
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    // The main content resizes when a sidebar does, and the row when the window does.
    if (beside) observer?.observe(beside);
    if (row) observer?.observe(row);
    return () => {
      window.removeEventListener("resize", measure);
      observer?.disconnect();
    };
  }, [besideRef, setAvailableWidth]);

  const pick = (picked: RightPanelSurface) => {
    if (picked.id === "terminal") openSideTerminal();
    openSurface(picked.id);
  };

  const backToPicker = () => {
    closeSurface();
    setFocusNonce((n) => n + 1);
  };

  const closeTerminal = () => {
    closeSideTerminal();
    backToPicker();
  };

  const current = RIGHT_PANEL_SURFACES.find((s) => s.id === surface) ?? null;

  return (
    <>
      {isOpen && (
        <ColumnResizeHandle
          label="Resize the right panel"
          width={shownWidth}
          grows="left"
          // setWidth clamps against the measured room.
          clamp={(next) => next}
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
          isOpen ? "border-l border-border-strong/40 ui2:mr-2 ui2:mb-2 ui2:rounded-xl ui2:border ui2:border-line ui2:bg-bg-base" : ""
        } ${dragging ? "" : "transition-[width] duration-200 ease-out"}`}
        ref={asideRef}
        style={{ width: isOpen ? shownWidth : 0 }}
      >
        {/* A fixed width keeps the content from reflowing while the panel slides. */}
        <div className="flex flex-1 min-h-0 flex-col" style={{ width: shownWidth }}>
          <div className="flex items-center gap-1 h-9 px-2 border-b border-border-strong/40 select-none ui2:border-line">
            <button
              onClick={backToPicker}
              className="flex items-center justify-center w-[26px] h-[26px] rounded-md text-text-muted hover:bg-bg-sidebar hover:text-text-base shrink-0 ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base"
              aria-label="Open a surface"
              title="Open a surface"
            >
              <Plus size={14} />
            </button>
            {current && <span className="truncate text-[12px] text-text-base">{current.label}</span>}
            {surface === "terminal" && (
              <button
                onClick={closeTerminal}
                className="flex items-center justify-center w-5 h-5 rounded text-text-muted hover:bg-surface-hover hover:text-text-base shrink-0 ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base"
                aria-label="Close terminal"
                title="Close this terminal. Ends its shell."
              >
                <X size={12} />
              </button>
            )}
            <button
              onClick={hide}
              className="ml-auto flex items-center justify-center w-[26px] h-[26px] rounded-md text-text-muted hover:bg-bg-sidebar hover:text-text-base shrink-0 ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base"
              aria-label="Hide right panel"
              title={`Hide right panel (${RIGHT_PANEL_SHORTCUT_LABEL})`}
            >
              <PanelRightClose size={14} />
            </button>
          </div>
          <div className="relative flex flex-1 min-h-0 flex-col">
            {/* Mounted behind the other surfaces too, so the shell keeps its screen. */}
            {sideTerminal && <TerminalTabBody key={sideTerminal.key} tab={sideTerminal} visible={isOpen && surface === "terminal"} />}
            {surface === null && <Picker onPick={pick} focusNonce={focusNonce} />}
            {surface === "changes" && <ChangesSurface />}
          </div>
        </div>
      </aside>
    </>
  );
}
