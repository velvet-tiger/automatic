import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { AlertCircle, ChevronDown, ChevronUp, MessageSquareShare, Play, Plus, SquareTerminal, X } from "lucide-react";
import { describeExit, isTerminalShortcut, terminalChatMessage } from "../../lib/terminal";
import { useTerminal, type PendingConfirm, type TerminalTab } from "./TerminalContext";
import TerminalView from "./TerminalView";

/** How far one arrow key press moves the panel's top edge, in pixels. */
const KEYBOARD_STEP = 24;

/** Height of the hidden panel while tabs remain: the 36px tab bar plus the panel's 1px top border. */
export const COLLAPSED_HEIGHT = 37;

/**
 * Toggles the terminal panel. Sits in the top bar with the other app-wide
 * buttons. The panel's shortcut, Ctrl+`, works on every screen.
 */
export function TerminalToggleButton() {
  const { isOpen, toggle } = useTerminal();
  const label = isOpen ? "Hide terminal (Ctrl+`)" : "Show terminal (Ctrl+`)";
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
      <SquareTerminal size={14} />
    </button>
  );
}

/** Toggles the panel on Ctrl+`, even while a shell has keyboard focus. */
export function useTerminalShortcut(toggle: () => void): void {
  useEffect(() => {
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (!isTerminalShortcut(event)) return;
      event.preventDefault();
      toggle();
    };
    // Capture runs before the shell's own key handling.
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [toggle]);
}

/** The top edge, dragged up and down to set the panel height. */
function HeightHandle({
  height,
  onChange,
  onCommit,
  onDragChange,
}: {
  height: number;
  onChange: (height: number) => void;
  /** Save the height: once when a drag ends, and after each key press. */
  onCommit: () => void;
  onDragChange: (dragging: boolean) => void;
}) {
  const drag = useRef<{ pointerY: number; height: number } | null>(null);

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    // Capture keeps the move events coming when the pointer leaves the thin handle.
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { pointerY: event.clientY, height };
    document.body.style.cursor = "row-resize";
    onDragChange(true);
  };

  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const start = drag.current;
    if (!start) return;
    onChange(start.height + (start.pointerY - event.clientY));
  };

  const endDrag = (event: PointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    drag.current = null;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    document.body.style.cursor = "";
    onDragChange(false);
    onCommit();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
    event.preventDefault();
    onChange(height + (event.key === "ArrowUp" ? KEYBOARD_STEP : -KEYBOARD_STEP));
    onCommit();
  };

  return (
    <div
      role="separator"
      aria-orientation="horizontal"
      aria-label="Resize the terminal"
      aria-valuenow={height}
      tabIndex={0}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
      onKeyDown={onKeyDown}
      className="absolute -top-1 left-0 right-0 h-2 z-10 cursor-row-resize hover:bg-brand/40 focus-visible:bg-brand/60 outline-none transition-colors"
    />
  );
}

/** Whether `el` shows its last line. A box with nothing hidden counts as scrolled to the end. */
function scrolledToEnd(el: HTMLElement): boolean {
  return el.scrollTop + el.clientHeight >= el.scrollHeight - 1;
}

/** How long the strip's Run button stays inactive after the strip appears. */
export const RUN_ARM_DELAY_MS = 500;

/**
 * Asks before a reply's Run command starts: it shows the exact command and
 * the folder it runs in. Nothing runs until the user presses Run. The
 * command box scrolls and is isolated left to right, so no text can hide
 * part of the command, and the buttons come after all of it. Run waits
 * {@link RUN_ARM_DELAY_MS} before it works, so a double click on the
 * chat's Run button cannot land on it as the panel opens. When the command
 * is taller than its box, Run also waits until the user has scrolled to the
 * end, so no part of the command runs unseen.
 */
function ConfirmStrip({ confirm, onAnswer }: { confirm: PendingConfirm; onAnswer: (run: boolean) => void }) {
  const [armed, setArmed] = useState(false);
  const [seenEnd, setSeenEnd] = useState(true);
  const box = useRef<HTMLPreElement>(null);
  useEffect(() => {
    const timer = setTimeout(() => setArmed(true), RUN_ARM_DELAY_MS);
    return () => clearTimeout(timer);
  }, []);
  // Checked before paint, so Run never shows as ready over a clipped command.
  useLayoutEffect(() => {
    if (box.current) setSeenEnd(scrolledToEnd(box.current));
  }, []);
  return (
    <div role="group" aria-label="Run this command?" className="flex flex-col gap-1.5 px-3 py-2 border-b border-border-strong/40 bg-bg-sidebar">
      <p className="text-[11px] text-text-muted">
        Run this command in{" "}
        <bdi dir="ltr" className="font-mono text-text-base break-all">
          {confirm.folder}
        </bdi>
        ?
      </p>
      <pre
        ref={box}
        dir="ltr"
        aria-label="Command"
        onScroll={(e) => {
          if (scrolledToEnd(e.currentTarget)) setSeenEnd(true);
        }}
        style={{ unicodeBidi: "isolate" }}
        className="max-h-40 overflow-auto custom-scrollbar rounded border border-border-strong/40 bg-bg-input px-2 py-1 font-mono text-[12px] text-text-base whitespace-pre-wrap break-all"
      >
        {confirm.command}
      </pre>
      <div className="flex items-center justify-end gap-2">
        {!seenEnd && <p className="mr-auto text-[11px] text-text-muted">Scroll to the end of the command to run it.</p>}
        <button
          onClick={() => onAnswer(false)}
          className="h-[26px] px-2.5 rounded-md text-[12px] text-text-muted hover:bg-surface-hover hover:text-text-base"
        >
          Cancel
        </button>
        <button
          onClick={() => onAnswer(true)}
          disabled={!armed || !seenEnd}
          className="flex items-center gap-1.5 h-[26px] px-2.5 rounded-md text-[12px] font-medium bg-brand hover:bg-brand-hover text-white disabled:opacity-50 disabled:cursor-not-allowed"
        >
          <Play size={12} />
          Run
        </button>
      </div>
    </div>
  );
}

function TabButton({ tab, active, onSelect, onClose }: { tab: TerminalTab; active: boolean; onSelect: () => void; onClose: () => void }) {
  const ended = tab.exit !== null || tab.error !== null;
  const what = tab.command === null ? "Shell" : "Command";
  const hover = [tab.command ?? null, tab.cwd ?? "Home folder", tab.exit ? describeExit(tab.exit, what) : null]
    .filter((part): part is string => part !== null)
    .join("\n");
  const Icon = tab.command === null ? SquareTerminal : Play;
  return (
    <div
      className={`group flex items-center gap-1.5 h-7 pl-2.5 pr-1 rounded-md text-[12px] shrink-0 max-w-[220px] ${
        active ? "bg-bg-sidebar text-text-base ui2:bg-selected" : "text-text-muted hover:bg-bg-sidebar hover:text-text-base ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base"
      }`}
    >
      <button role="tab" aria-selected={active} onClick={onSelect} className="flex items-center gap-1.5 min-w-0" title={hover}>
        <Icon size={12} className={`shrink-0 ${ended ? "opacity-50" : ""}`} />
        <span className={`truncate ${ended ? "line-through opacity-70" : ""}`}>{tab.title}</span>
      </button>
      <button
        onClick={onClose}
        className="flex items-center justify-center w-5 h-5 rounded text-text-muted hover:text-text-base hover:bg-surface-hover"
        aria-label={`Close ${tab.title}`}
        title={tab.command === null ? "Close this terminal. Ends its shell." : "Close this tab. Stops the command if it still runs."}
      >
        <X size={12} />
      </button>
    </div>
  );
}

/**
 * Puts the active tab's output, or why it could not start, in the open
 * session's message box. The user reviews it there and sends it, so no
 * output reaches the agent unseen. Shown only while a session chat is open.
 */
function SendToChatButton({ tab }: { tab: TerminalTab | null }) {
  const { chatTarget, readTerminal } = useTerminal();
  const [notice, setNotice] = useState<string | null>(null);
  if (chatTarget === null) return null;
  const canSend = tab !== null && (tab.error !== null || tab.terminalId !== null);
  const send = () => {
    if (tab === null) return;
    const text = tab.error ?? (tab.terminalId === null ? null : readTerminal(tab.terminalId));
    if (text === null || text.trim() === "") {
      setNotice("This terminal has no output to send.");
      return;
    }
    setNotice(null);
    chatTarget.insert(terminalChatMessage({ cwd: tab.cwd, command: tab.command, text }));
  };
  const label = `Add this terminal's output to the message box of "${chatTarget.label}". Nothing is sent until you send it.`;
  return (
    <>
      {notice !== null && (
        <span role="status" className="text-[11px] text-text-muted shrink-0">
          {notice}
        </span>
      )}
      <button
        onClick={send}
        disabled={!canSend}
        className="flex items-center gap-1.5 h-[26px] px-2 rounded-md text-[12px] text-text-muted hover:bg-bg-sidebar hover:text-text-base shrink-0 disabled:opacity-50 disabled:cursor-not-allowed"
        aria-label="Send to chat"
        title={label}
      >
        <MessageSquareShare size={14} />
        Send to chat
      </button>
    </>
  );
}

/**
 * The terminal panel. TerminalDockProvider places it in the active dock,
 * under the main area or a screen's working pane. It slides up when shown
 * and its top edge sets its height. Every tab stays mounted while hidden,
 * so the shells keep their screens. Hidden while tabs remain, it collapses
 * to its tab bar so those tabs stay in view; it disappears only with no tabs.
 */
export default function TerminalPanel() {
  const { isOpen, height, tabs, activeKey, focusRequest, confirm, answerConfirm, show, hide, setHeight, saveHeight, newTab, closeTab, focusTab } =
    useTerminal();
  const [dragging, setDragging] = useState(false);
  const collapsed = !isOpen && tabs.length > 0;
  const shown = isOpen || collapsed;

  return (
    <section
      aria-label="Terminal"
      aria-hidden={!shown}
      // A closed panel's buttons must leave the tab order too.
      inert={!shown}
      className={`relative flex-shrink-0 flex flex-col bg-bg-input overflow-hidden ${
        shown ? "border-t border-border-strong/40 ui2:border-line" : ""
      } ${dragging ? "" : "transition-[height] duration-200 ease-out"}`}
      style={{ height: isOpen ? height : collapsed ? COLLAPSED_HEIGHT : 0 }}
    >
      {isOpen && <HeightHandle height={height} onChange={setHeight} onCommit={saveHeight} onDragChange={setDragging} />}
      {/* A collapsed panel shows only its tab bar; the strip returns when it opens. */}
      {isOpen && confirm !== null && <ConfirmStrip key={confirm.id} confirm={confirm} onAnswer={answerConfirm} />}
      <div className="flex items-center gap-1 h-9 px-2 border-b border-border-strong/40 select-none ui2:border-line">
        <div role="tablist" aria-label="Terminals" className="flex items-center gap-1 min-w-0 overflow-x-auto custom-scrollbar">
          {tabs.map((tab) => (
            <TabButton
              key={tab.key}
              tab={tab}
              active={tab.key === activeKey}
              onSelect={() => {
                // show() asks to focus the old active tab, so it goes first.
                if (!isOpen) show();
                focusTab(tab.key);
              }}
              onClose={() => closeTab(tab.key)}
            />
          ))}
        </div>
        <button
          onClick={() => {
            if (!isOpen) show();
            newTab();
          }}
          className="flex items-center justify-center w-[26px] h-[26px] rounded-md text-text-muted hover:bg-bg-sidebar hover:text-text-base shrink-0 ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base"
          aria-label="New terminal"
          title="New terminal"
        >
          <Plus size={14} />
        </button>
        <div className="ml-auto" />
        <SendToChatButton key={activeKey} tab={tabs.find((tab) => tab.key === activeKey) ?? null} />
        <button
          onClick={isOpen ? hide : show}
          className="flex items-center justify-center w-[26px] h-[26px] rounded-md text-text-muted hover:bg-bg-sidebar hover:text-text-base shrink-0 ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base"
          aria-label={isOpen ? "Hide terminal" : "Show terminal"}
          title={isOpen ? "Hide terminal. Shells keep running." : "Show terminal"}
        >
          {isOpen ? <ChevronDown size={14} /> : <ChevronUp size={14} />}
        </button>
      </div>
      <div className="relative flex-1 min-h-0">
        {tabs.map((tab) => {
          const visible = isOpen && tab.key === activeKey;
          if (tab.error !== null) {
            return visible ? (
              <div key={tab.key} className="absolute inset-0 flex items-start gap-2 p-4 text-[12px] text-danger">
                <AlertCircle size={14} className="mt-0.5 shrink-0" />
                <span className="break-words">{tab.error}</span>
              </div>
            ) : null;
          }
          if (tab.terminalId === null) {
            return visible ? (
              <p key={tab.key} className="absolute inset-0 p-4 text-[12px] text-text-muted">{tab.command === null ? "Starting the shell…" : "Starting the command…"}</p>
            ) : null;
          }
          return (
            <TerminalView key={tab.key} terminalId={tab.terminalId} visible={visible} focusNonce={focusRequest?.key === tab.key ? focusRequest.nonce : null} exit={tab.exit} command={tab.command} />
          );
        })}
      </div>
    </section>
  );
}
