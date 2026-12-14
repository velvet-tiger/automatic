import { useEffect, useRef } from "react";
import { Terminal, type ITheme } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { describeExit, isTerminalShortcut, resizeTerminal, writeTerminal, type TerminalExit } from "../../lib/terminal";
import { useTerminal } from "./TerminalContext";

/** A design token's value on the page, such as `--bg-input`. */
function token(styles: CSSStyleDeclaration, name: string): string | undefined {
  const value = styles.getPropertyValue(name).trim();
  return value === "" ? undefined : value;
}

/**
 * The terminal's colours from the app's design tokens, so it follows the
 * theme. The ANSI colours keep xterm's defaults, apart from the ones the
 * app has tokens for.
 */
function themeFromTokens(): ITheme {
  const styles = getComputedStyle(document.documentElement);
  const background = token(styles, "--bg-input");
  return {
    background,
    foreground: token(styles, "--text-base"),
    cursor: token(styles, "--text-base"),
    cursorAccent: background,
    selectionBackground: token(styles, "--surface-active"),
    red: token(styles, "--danger"),
    green: token(styles, "--success"),
    yellow: token(styles, "--warning"),
    blue: token(styles, "--brand"),
    magenta: token(styles, "--accent"),
  };
}

function monoFont(): string {
  return token(getComputedStyle(document.documentElement), "--font-mono") ?? "monospace";
}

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
}: {
  terminalId: string;
  visible: boolean;
  /** Changes when the view should take keyboard focus. */
  focusNonce: number;
  exit: TerminalExit | null;
}) {
  const { attachSink } = useTerminal();
  const host = useRef<HTMLDivElement>(null);
  const terminal = useRef<Terminal | null>(null);
  const fit = useRef<FitAddon | null>(null);
  const visibleRef = useRef(visible);
  visibleRef.current = visible;

  useEffect(() => {
    const element = host.current;
    if (!element) return;
    const term = new Terminal({
      fontFamily: monoFont(),
      fontSize: 12,
      cursorBlink: true,
      scrollback: 5000,
      theme: themeFromTokens(),
    });
    const fitAddon = new FitAddon();
    term.loadAddon(fitAddon);
    term.open(element);
    // The panel's shortcut must reach the window, not the shell.
    term.attachCustomKeyEventHandler((event) => !isTerminalShortcut(event));
    terminal.current = term;
    fit.current = fitAddon;

    const input = term.onData((data) => {
      writeTerminal(terminalId, data).catch((e: unknown) => console.warn(`[terminal] could not write to ${terminalId}`, e));
    });
    const resized = term.onResize(({ cols, rows }) => {
      resizeTerminal(terminalId, cols, rows).catch((e: unknown) => console.warn(`[terminal] could not resize ${terminalId}`, e));
    });
    const detach = attachSink(terminalId, {
      write: (data) => term.write(data),
      paste: (text) => term.paste(text),
    });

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
      input.dispose();
      resized.dispose();
      term.dispose();
      terminal.current = null;
      fit.current = null;
    };
  }, [attachSink, terminalId]);

  useEffect(() => {
    if (visible && host.current && host.current.clientHeight > 0) fit.current?.fit();
  }, [visible]);

  // A hidden shell must not keep the keyboard, or typing would reach it unseen.
  useEffect(() => {
    if (visible) terminal.current?.focus();
    else terminal.current?.blur();
  }, [focusNonce, visible]);

  // Written once, even when the effect runs again for the same exit.
  const shownExit = useRef<TerminalExit | null>(null);
  useEffect(() => {
    if (!exit || shownExit.current === exit) return;
    shownExit.current = exit;
    terminal.current?.write(`\r\n\x1b[2m[${describeExit(exit)}]\x1b[0m\r\n`);
  }, [exit]);

  return <div ref={host} className={`absolute inset-0 px-2 pt-1 ${visible ? "" : "invisible"}`} />;
}
