import { useEffect, useRef } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { bufferText, commandHeaderLine, describeExit, isTerminalShortcut, resizeTerminal, writeTerminal, type TerminalExit } from "../../lib/terminal";
import { useTerminal } from "./TerminalContext";
import { openExternalUrl } from "../../lib/externalLinks";
import { monoFont, themeFromTokens } from "./terminalTheme";

/**
 * One shell's screen. It stays mounted while its tab is hidden or the
 * panel is closed, so the scrollback is kept. It measures itself only
 * while `visible`, since a hidden element has no size.
 */
export default function TerminalView({
  terminalId,
  visible,
  focusNonce,
  exit,
  command = null,
}: {
  terminalId: string;
  visible: boolean;
  /**
   * Set and changed when this view should take keyboard focus, after an
   * explicit terminal action. Null when no request is for this view.
   */
  focusNonce: number | null;
  exit: TerminalExit | null;
  /**
   * The command a command tab runs, or null for a shell. A command tab
   * shows it as its first line, and its end is the command's.
   */
  command?: string | null;
}) {
  const { attachSink, attachReader } = useTerminal();
  const host = useRef<HTMLDivElement>(null);
  const terminal = useRef<Terminal | null>(null);
  const fit = useRef<FitAddon | null>(null);
  const visibleRef = useRef(visible);
  visibleRef.current = visible;
  // A tab's command does not change, so it is read once, when the screen is made.
  const commandRef = useRef(command);

  useEffect(() => {
    const element = host.current;
    if (!element) return;
    const term = new Terminal({
      fontFamily: monoFont(),
      fontSize: 12,
      cursorBlink: true,
      scrollback: 5000,
      theme: themeFromTokens(),
      // Links in shell output (OSC 8) open only with an allowed scheme, in
      // the system browser. xterm's default would open any scheme in a window.
      linkHandler: {
        activate: (_event, uri) => void openExternalUrl(uri),
      },
    });
    const fitAddon = new FitAddon();
    term.loadAddon(fitAddon);
    term.open(element);
    // The panel's shortcut must reach the window, not the shell.
    term.attachCustomKeyEventHandler((event) => !isTerminalShortcut(event));
    terminal.current = term;
    fit.current = fitAddon;
    // Written before the sink attaches, so it comes before any held output.
    if (commandRef.current !== null) term.write(commandHeaderLine(commandRef.current));

    const input = term.onData((data) => {
      writeTerminal(terminalId, data).catch((e: unknown) => console.warn(`[terminal] could not write to ${terminalId}`, e));
    });
    const resized = term.onResize(({ cols, rows }) => {
      resizeTerminal(terminalId, cols, rows).catch((e: unknown) => console.warn(`[terminal] could not resize ${terminalId}`, e));
    });
    const detach = attachSink(terminalId, {
      write: (data) => term.write(data),
    });
    // The normal buffer holds the scrollback. A full-screen program shows the alternate one.
    const detachReader = attachReader(terminalId, () => bufferText(term.buffer.active));

    // Measure again whenever the panel or window changes size.
    const observer = new ResizeObserver(() => {
      if (visibleRef.current && element.clientHeight > 0) fitAddon.fit();
    });
    observer.observe(element);

    // Follow theme changes, which set `data-theme` on the root element.
    const themeObserver = new MutationObserver(() => {
      term.options.theme = themeFromTokens();
      term.options.fontFamily = monoFont();
    });
    themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "style"] });

    return () => {
      themeObserver.disconnect();
      observer.disconnect();
      detach();
      detachReader();
      input.dispose();
      resized.dispose();
      term.dispose();
      terminal.current = null;
      fit.current = null;
    };
  }, [attachReader, attachSink, terminalId]);

  useEffect(() => {
    if (visible && host.current && host.current.clientHeight > 0) fit.current?.fit();
  }, [visible]);

  // Each request focuses once, when the view can show it. A view shown for
  // another reason, such as chat opening the panel, leaves focus alone.
  const handledFocus = useRef<number | null>(null);
  useEffect(() => {
    if (!visible || focusNonce === null || handledFocus.current === focusNonce) return;
    handledFocus.current = focusNonce;
    terminal.current?.focus();
  }, [focusNonce, visible]);

  // A hidden terminal must not keep the keyboard, or typing would reach it unseen.
  useEffect(() => {
    if (!visible) terminal.current?.blur();
  }, [visible]);

  // Written once, even when the effect runs again for the same exit.
  const shownExit = useRef<TerminalExit | null>(null);
  useEffect(() => {
    if (!exit || shownExit.current === exit) return;
    shownExit.current = exit;
    terminal.current?.write(`\r\n\x1b[2m[${describeExit(exit, command !== null ? "Command" : "Shell")}]\x1b[0m\r\n`);
  }, [exit, command]);

  return <div ref={host} className={`absolute inset-0 px-2 pt-1 ${visible ? "" : "invisible"}`} />;
}
