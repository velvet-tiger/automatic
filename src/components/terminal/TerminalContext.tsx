import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  clampTerminalHeight,
  closeTerminal,
  listTerminals,
  onTerminalExit,
  onTerminalOutput,
  openTerminal,
  parseTerminalHeight,
  runTerminalCommand,
  checkChatCommand,
  TERMINAL_HEIGHT_STORAGE_KEY,
  type TerminalExit,
} from "../../lib/terminal";

/** Where a terminal shows: a tab of the bottom panel, or the right panel's own terminal. */
export type TerminalPlace = "bottom" | "side";

/** One terminal: a tab of the bottom panel, or the right panel's terminal. */
export interface TerminalTab {
  /** Stable for the tab's life, including while its terminal starts. */
  key: string;
  place: TerminalPlace;
  title: string;
  /** The folder the terminal started in. Null for the home folder. */
  cwd: string | null;
  /**
   * The command a command tab runs, from chat or a script. Null for an
   * interactive shell, which never receives text from either.
   */
  command: string | null;
  /** The backend terminal's id. Null while it starts, or when it failed to. */
  terminalId: string | null;
  /** How the shell or command ended. Null while it runs. */
  exit: TerminalExit | null;
  /** Why the terminal could not start. */
  error: string | null;
}

/** Where a terminal view takes the shell's output. */
export interface TerminalSink {
  write: (data: string) => void;
}

/** Reads the text a terminal view shows: its scrollback and screen. */
export type TerminalReader = () => string;

/**
 * Where "Send to chat" puts a terminal tab's output: the message box of
 * the open session chat. Nothing is sent until the user sends it.
 */
export interface ChatTarget {
  /** The session's name, shown in the button's tooltip. */
  label: string;
  /** Add `text` to the message box. */
  insert: (text: string) => void;
}

/** A command from chat or a script, and the folder it runs in. */
export interface ChatCommand {
  /** The session's working folder (its worktree, or the project folder), or the script's folder. */
  folder: string;
  command: string;
}

/** A Run command waiting for the user to press Run or Cancel in the panel. */
export interface PendingConfirm extends ChatCommand {
  /** Increases with each request, so the strip can tell one from the next. */
  id: number;
}

export interface TerminalState {
  isOpen: boolean;
  /** The panel height in pixels. */
  height: number;
  /** The bottom panel's tabs. The right panel's terminal is not one of them. */
  tabs: TerminalTab[];
  /** The right panel's terminal, or null when it has none. */
  sideTerminal: TerminalTab | null;
  activeKey: string | null;
  /**
   * The tab that should take keyboard focus, from an explicit terminal
   * action (a tab click, a new tab, the toggle, or Run in the strip). The
   * nonce changes with each request. Chat opening the panel never focuses
   * a terminal, so the next keys stay where the user was typing.
   */
  focusRequest: { key: string; nonce: number } | null;
  /** The Run command the panel asks about, or null. */
  confirm: PendingConfirm | null;
  show: () => void;
  hide: () => void;
  toggle: () => void;
  /** Set the panel height, during a drag. */
  setHeight: (height: number) => void;
  /** Save the current height, when a drag or key press ends. */
  saveHeight: () => void;
  /** Open a shell tab in the selected project's folder, or the home folder. */
  newTab: () => void;
  /** Close a tab and end its shell or command. */
  closeTab: (key: string) => void;
  focusTab: (key: string) => void;
  /**
   * Focus the right panel's terminal. Starts a shell in the home folder,
   * whatever project or session is open, when there is none or it ended.
   */
  openSideTerminal: () => void;
  /** Close the right panel's terminal and end its shell. */
  closeSideTerminal: () => void;
  /**
   * Run `command` at once in a new command tab in `folder`, and show it.
   * For `!command`, which the user typed. Resolves to why it could not
   * start, or null once it started. Always settles.
   */
  runCommand: (command: ChatCommand) => Promise<string | null>;
  /**
   * Run `command` at once in a new command tab in `folder`, show it and give
   * it the keyboard. For a Run button beside a script the user chose, which
   * may ask for input. Resolves as `runCommand` does.
   */
  runScript: (command: ChatCommand) => Promise<string | null>;
  /**
   * Show the panel with `command` and its folder, and run it only when the
   * user presses Run there. For a reply's Run button. Resolves to why it
   * could not start, or null once it started or the user cancelled.
   * Always settles, including when a later request replaces it.
   */
  requestRun: (command: ChatCommand) => Promise<string | null>;
  /** The user's answer to `confirm`. */
  answerConfirm: (run: boolean) => void;
  /** Connect a view to the terminal `terminalId`. Returns the disconnect. */
  attachSink: (terminalId: string, sink: TerminalSink) => () => void;
  /** Let the panel read the text of the view for `terminalId`. Returns the disconnect. */
  attachReader: (terminalId: string, read: TerminalReader) => () => void;
  /** The text the view for `terminalId` shows, or null when no view is connected. */
  readTerminal: (terminalId: string) => string | null;
  /** The open session chat, or null when none is open. */
  chatTarget: ChatTarget | null;
  /**
   * Make `target` the chat that "Send to chat" fills, for as long as it
   * stays registered. The newest registered target is used. Returns the
   * unregister.
   */
  registerChatTarget: (target: ChatTarget) => () => void;
}

const TerminalContext = createContext<TerminalState | null>(null);

/** Output kept for a terminal with no view yet, at most this many characters. */
const MAX_BUFFERED_OUTPUT = 1_000_000;

/** The size a terminal starts at, before its view measures itself. */
const START_COLS = 100;
const START_ROWS = 24;

/** The longest command shown whole as a tab title. */
const MAX_TITLE = 32;

/** Why an unsettled request ended: the panel went away. */
const PANEL_GONE = "The terminal panel closed before the command started.";

/** Whether the terminal's shell or command ended, or never started. */
export function hasEnded(tab: TerminalTab): boolean {
  return tab.exit !== null || tab.error !== null;
}

/** The bottom panel's tabs among every open terminal. */
function bottomTabs(all: readonly TerminalTab[]): TerminalTab[] {
  return all.filter((tab) => tab.place === "bottom");
}

function findSideTerminal(all: readonly TerminalTab[]): TerminalTab | null {
  return all.find((tab) => tab.place === "side") ?? null;
}

function folderName(folder: string | null): string {
  if (folder === null) return "Home";
  const parts = folder.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? folder;
}

/** A command tab's title: the command, cut short with an ellipsis. */
export function commandTitle(command: string): string {
  return command.length <= MAX_TITLE ? command : `${command.slice(0, MAX_TITLE - 1)}…`;
}

function loadHeight(): number {
  try {
    return parseTerminalHeight(localStorage.getItem(TERMINAL_HEIGHT_STORAGE_KEY));
  } catch (err) {
    // Storage that cannot be read only costs the saved height for this launch.
    console.warn("[terminal] could not read the panel height", err);
    return parseTerminalHeight(null);
  }
}

/**
 * Holds the terminal panel's tabs, visibility and height for the whole app,
 * so the panel and the agent session chat reach the same place. Hiding the
 * panel keeps every terminal running. Closing a tab ends its terminal.
 *
 * It also holds the right panel's one terminal, a plain shell in the home
 * folder. That terminal never shows in the bottom panel or changes it.
 *
 * Chat never types into an interactive shell. A chat command runs in a
 * command tab of its own, as the only thing that tab's shell does.
 *
 * `defaultFolder` gives the folder a new shell tab starts in: the selected
 * project's folder, or null for the home folder.
 */
export function TerminalProvider({
  defaultFolder,
  children,
}: {
  defaultFolder: () => Promise<string | null>;
  children: ReactNode;
}) {
  const [isOpen, setIsOpen] = useState(false);
  const [height, setHeightState] = useState(loadHeight);
  // Every open terminal, in both places. They share the output and exit handling.
  const [allTabs, setAllTabs] = useState<TerminalTab[]>([]);
  const tabs = useMemo(() => bottomTabs(allTabs), [allTabs]);
  const sideTerminal = useMemo(() => findSideTerminal(allTabs), [allTabs]);
  const [activeKey, setActiveKey] = useState<string | null>(null);
  const activeKeyRef = useRef(activeKey);
  activeKeyRef.current = activeKey;
  const [focusRequest, setFocusRequest] = useState<{ key: string; nonce: number } | null>(null);
  const [confirm, setConfirm] = useState<PendingConfirm | null>(null);

  // Read by callbacks that run after awaits, so they see the current tabs.
  const tabsRef = useRef<TerminalTab[]>([]);
  const nextKey = useRef(0);
  const nextConfirm = useRef(0);
  const sinks = useRef(new Map<string, TerminalSink>());
  const readers = useRef(new Map<string, TerminalReader>());
  /** Registered chat targets, oldest first. The last one is in use. */
  const chatTargets = useRef<ChatTarget[]>([]);
  const [chatTarget, setChatTarget] = useState<ChatTarget | null>(null);
  const buffered = useRef(new Map<string, string>());
  /** Terminals whose tab closed. Their late output and exit are dropped. */
  const closedIds = useRef(new Set<string>());
  const heightRef = useRef(height);
  heightRef.current = height;
  const focusNonce = useRef(0);
  /** Exits of terminals whose tab did not know their id yet. */
  const earlyExits = useRef(new Map<string, TerminalExit>());
  /** Settles every request still open, so none is left waiting. */
  const unsettled = useRef(new Set<(reason: string | null) => void>());
  /** The confirm strip's request, settled when the user answers. */
  const confirmSettle = useRef<((reason: string | null) => void) | null>(null);
  const confirmRef = useRef<PendingConfirm | null>(null);
  const earlierShellsClosed = useRef<Promise<void>>(Promise.resolve());
  const defaultFolderRef = useRef(defaultFolder);
  defaultFolderRef.current = defaultFolder;

  const updateTabs = useCallback((change: (prev: TerminalTab[]) => TerminalTab[]) => {
    tabsRef.current = change(tabsRef.current);
    setAllTabs(tabsRef.current);
  }, []);

  const patchTab = useCallback(
    (key: string, patch: Partial<TerminalTab>) =>
      updateTabs((prev) => prev.map((tab) => (tab.key === key ? { ...tab, ...patch } : tab))),
    [updateTabs],
  );

  /** A promise that settles once, and also when the provider unmounts. */
  const tracked = useCallback((start: (settle: (reason: string | null) => void) => void): Promise<string | null> => {
    return new Promise<string | null>((resolve) => {
      let done = false;
      const settle = (reason: string | null) => {
        if (done) return;
        done = true;
        unsettled.current.delete(settle);
        resolve(reason);
      };
      unsettled.current.add(settle);
      start(settle);
    });
  }, []);

  // One listener for every terminal, from the start, so output that comes
  // before a tab knows its terminal id is kept.
  useEffect(() => {
    let disposed = false;
    const unlisteners = [
      onTerminalOutput(({ id, data }) => {
        if (closedIds.current.has(id)) return;
        const sink = sinks.current.get(id);
        if (sink) {
          sink.write(data);
          return;
        }
        const kept = (buffered.current.get(id) ?? "") + data;
        buffered.current.set(id, kept.length > MAX_BUFFERED_OUTPUT ? kept.slice(-MAX_BUFFERED_OUTPUT) : kept);
      }),
      onTerminalExit(({ id, exitCode, signal }) => {
        if (closedIds.current.has(id)) return;
        const tab = tabsRef.current.find((t) => t.terminalId === id);
        // A terminal can end before its tab learns its id. The start applies it then.
        if (tab) patchTab(tab.key, { exit: { exitCode, signal } });
        else earlyExits.current.set(id, { exitCode, signal });
      }),
    ];
    // Terminals left by an earlier page load have no tab, and would run unseen.
    // New terminals wait for this, so it cannot close one of them.
    earlierShellsClosed.current = listTerminals()
      .then(async (open) => {
        if (disposed) return;
        const known = new Set(tabsRef.current.map((t) => t.terminalId));
        const earlier = open.filter((terminal) => !known.has(terminal.id));
        for (const terminal of earlier) buffered.current.delete(terminal.id);
        await Promise.all(earlier.map((terminal) => closeTerminal(terminal.id)));
      })
      // A terminal that could not be closed is logged. New tabs still open.
      .catch((e: unknown) => console.warn("[terminal] could not close the terminals of an earlier page load", e));
    const open = unsettled.current;
    return () => {
      disposed = true;
      for (const unlisten of unlisteners) void unlisten.then((stop) => stop());
      // Nothing will answer these now.
      for (const settle of [...open]) settle(PANEL_GONE);
    };
  }, [patchTab]);

  /** Start the tab's terminal: a shell, or `command` when given. Resolves to an error or null. */
  const startTerminal = useCallback(async (key: string, cwd: string | null, command: string | null): Promise<string | null> => {
    try {
      await earlierShellsClosed.current;
      // A command tab always has a folder; the backend refuses an empty one.
      const terminalId =
        command === null
          ? await openTerminal(cwd, START_COLS, START_ROWS)
          : await runTerminalCommand(cwd ?? "", command, START_COLS, START_ROWS);
      if (!tabsRef.current.some((t) => t.key === key)) {
        // The tab was closed while its terminal started.
        closedIds.current.add(terminalId);
        earlyExits.current.delete(terminalId);
        buffered.current.delete(terminalId);
        await closeTerminal(terminalId);
        return "The tab was closed before the command started.";
      }
      const exit = earlyExits.current.get(terminalId) ?? null;
      earlyExits.current.delete(terminalId);
      patchTab(key, { terminalId, exit });
      return null;
    } catch (e: unknown) {
      patchTab(key, { error: String(e) });
      return String(e);
    }
  }, [patchTab]);

  const requestFocus = useCallback((key: string) => {
    focusNonce.current += 1;
    setFocusRequest({ key, nonce: focusNonce.current });
  }, []);

  const focusTab = useCallback((key: string) => {
    setActiveKey(key);
    requestFocus(key);
  }, [requestFocus]);

  /**
   * Add a tab and show it, focusing it when `focus` (an explicit terminal
   * action). Its terminal starts unless `error` says why it cannot.
   */
  const addTab = useCallback(
    (cwd: string | null, title: string, command: string | null, focus: boolean, error: string | null = null): Promise<string | null> => {
      nextKey.current += 1;
      const key = `tab-${nextKey.current}`;
      updateTabs((prev) => [...prev, { key, place: "bottom", title, cwd, command, terminalId: null, exit: null, error }]);
      if (focus) focusTab(key);
      else setActiveKey(key);
      return error === null ? startTerminal(key, cwd, command) : Promise.resolve(error);
    },
    [focusTab, startTerminal, updateTabs],
  );

  const newTab = useCallback(() => {
    defaultFolderRef.current().then(
      (folder) => void addTab(folder, folderName(folder), null, true),
      // Starting in the home folder instead would hide that the project's folder is unknown.
      (e: unknown) => void addTab(null, "Terminal", null, true, `Could not find the selected project's folder: ${String(e)}`),
    );
  }, [addTab]);

  /** Drop `tab` from the list and end its shell or command. */
  const removeTab = useCallback((tab: TerminalTab) => {
    if (tab.terminalId !== null) {
      const terminalId = tab.terminalId;
      closedIds.current.add(terminalId);
      earlyExits.current.delete(terminalId);
      sinks.current.delete(terminalId);
      readers.current.delete(terminalId);
      buffered.current.delete(terminalId);
      closeTerminal(terminalId).catch((e: unknown) => console.warn(`[terminal] could not close ${terminalId}`, e));
    }
    updateTabs((prev) => prev.filter((t) => t.key !== tab.key));
  }, [updateTabs]);

  const closeTab = useCallback((key: string) => {
    const before = bottomTabs(tabsRef.current);
    const index = before.findIndex((t) => t.key === key);
    if (index < 0) return;
    removeTab(before[index]);
    const rest = bottomTabs(tabsRef.current);
    if (rest.length === 0) {
      setActiveKey(null);
      if (confirmRef.current === null) setIsOpen(false);
      return;
    }
    setActiveKey((current) => (current === key ? rest[Math.min(index, rest.length - 1)].key : current));
  }, [removeTab]);

  const closeSideTerminal = useCallback(() => {
    const side = findSideTerminal(tabsRef.current);
    if (side) removeTab(side);
  }, [removeTab]);

  const openSideTerminal = useCallback(() => {
    const side = findSideTerminal(tabsRef.current);
    if (side && !hasEnded(side)) {
      requestFocus(side.key);
      return;
    }
    if (side) removeTab(side);
    nextKey.current += 1;
    const key = `tab-${nextKey.current}`;
    updateTabs((prev) => [...prev, { key, place: "side", title: "Terminal", cwd: null, command: null, terminalId: null, exit: null, error: null }]);
    requestFocus(key);
    // A failed start is kept on the terminal as its error, which the panel shows.
    void startTerminal(key, null, null);
  }, [removeTab, requestFocus, startTerminal, updateTabs]);

  const show = useCallback(() => {
    setIsOpen(true);
    if (bottomTabs(tabsRef.current).length === 0) newTab();
    else if (activeKeyRef.current !== null) requestFocus(activeKeyRef.current);
  }, [newTab, requestFocus]);

  const hide = useCallback(() => setIsOpen(false), []);

  const toggle = useCallback(() => {
    if (isOpen) hide();
    else show();
  }, [hide, isOpen, show]);

  const setHeight = useCallback((next: number) => {
    const clamped = clampTerminalHeight(next, window.innerHeight * 0.8);
    heightRef.current = clamped;
    setHeightState(clamped);
  }, []);

  const saveHeight = useCallback(() => {
    try {
      localStorage.setItem(TERMINAL_HEIGHT_STORAGE_KEY, String(heightRef.current));
    } catch (err) {
      // The height still applies for this launch.
      console.warn("[terminal] could not save the panel height", err);
    }
  }, []);

  /** Start a command tab, focusing it only for an explicit terminal action. */
  const startCommand = useCallback(
    (request: ChatCommand, focus: boolean): Promise<string | null> => {
      const cleaned = checkChatCommand(request.command);
      if (!cleaned.ok) return Promise.resolve(cleaned.reason);
      setIsOpen(true);
      return tracked((settle) => {
        addTab(request.folder, commandTitle(cleaned.command), cleaned.command, focus).then(settle, (e: unknown) => settle(String(e)));
      });
    },
    [addTab, tracked],
  );

  // `!command` comes from the composer, which keeps the keyboard.
  const runCommand = useCallback((request: ChatCommand) => startCommand(request, false), [startCommand]);

  const runScript = useCallback((request: ChatCommand) => startCommand(request, true), [startCommand]);

  const setConfirmState = useCallback((next: PendingConfirm | null) => {
    confirmRef.current = next;
    setConfirm(next);
  }, []);

  const requestRun = useCallback(
    (request: ChatCommand): Promise<string | null> => {
      const cleaned = checkChatCommand(request.command);
      if (!cleaned.ok) return Promise.resolve(cleaned.reason);
      // A newer request replaces the one on screen, which the user did not answer.
      confirmSettle.current?.(null);
      nextConfirm.current += 1;
      setConfirmState({ id: nextConfirm.current, folder: request.folder, command: cleaned.command });
      setIsOpen(true);
      return tracked((settle) => {
        confirmSettle.current = settle;
      });
    },
    [setConfirmState, tracked],
  );

  const answerConfirm = useCallback(
    (run: boolean) => {
      const pending = confirmRef.current;
      const settle = confirmSettle.current;
      confirmSettle.current = null;
      setConfirmState(null);
      if (!pending || !settle) return;
      if (!run) {
        settle(null);
        if (bottomTabs(tabsRef.current).length === 0) setIsOpen(false);
        return;
      }
      // Pressing Run in the strip is a terminal action, so the new tab takes the keyboard.
      startCommand(pending, true).then(settle, (e: unknown) => settle(String(e)));
    },
    [setConfirmState, startCommand],
  );

  const attachSink = useCallback((terminalId: string, sink: TerminalSink) => {
    sinks.current.set(terminalId, sink);
    const kept = buffered.current.get(terminalId);
    if (kept) {
      buffered.current.delete(terminalId);
      sink.write(kept);
    }
    return () => {
      if (sinks.current.get(terminalId) === sink) sinks.current.delete(terminalId);
    };
  }, []);

  const attachReader = useCallback((terminalId: string, read: TerminalReader) => {
    readers.current.set(terminalId, read);
    return () => {
      if (readers.current.get(terminalId) === read) readers.current.delete(terminalId);
    };
  }, []);

  const readTerminal = useCallback((terminalId: string) => readers.current.get(terminalId)?.() ?? null, []);

  const registerChatTarget = useCallback((target: ChatTarget) => {
    chatTargets.current = [...chatTargets.current, target];
    setChatTarget(target);
    return () => {
      chatTargets.current = chatTargets.current.filter((t) => t !== target);
      setChatTarget(chatTargets.current[chatTargets.current.length - 1] ?? null);
    };
  }, []);

  const value = useMemo<TerminalState>(
    () => ({
      isOpen,
      height,
      tabs,
      sideTerminal,
      activeKey,
      focusRequest,
      confirm,
      show,
      hide,
      toggle,
      setHeight,
      saveHeight,
      newTab,
      closeTab,
      focusTab,
      openSideTerminal,
      closeSideTerminal,
      runCommand,
      runScript,
      requestRun,
      answerConfirm,
      attachSink,
      attachReader,
      readTerminal,
      chatTarget,
      registerChatTarget,
    }),
    [activeKey, answerConfirm, attachReader, attachSink, chatTarget, closeSideTerminal, closeTab, confirm, focusRequest, focusTab, height, hide, isOpen, newTab, openSideTerminal, readTerminal, registerChatTarget, requestRun, runCommand, runScript, saveHeight, setHeight, show, sideTerminal, tabs, toggle],
  );

  return <TerminalContext.Provider value={value}>{children}</TerminalContext.Provider>;
}

/** The terminal panel's state. Must be inside a TerminalProvider. */
export function useTerminal(): TerminalState {
  const state = useContext(TerminalContext);
  if (!state) throw new Error("useTerminal must be used inside a TerminalProvider");
  return state;
}

/** The terminal panel's state, or null outside a TerminalProvider. */
export function useOptionalTerminal(): TerminalState | null {
  return useContext(TerminalContext);
}
