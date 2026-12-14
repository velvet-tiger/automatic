import { createContext, useCallback, useContext, useMemo, useRef, useState, type ReactNode } from "react";
import {
  clampRightPanelWidth,
  maxRightPanelWidth,
  parseRightPanelOpen,
  parseRightPanelWidth,
  shownRightPanelWidth,
  RIGHT_PANEL_OPEN_STORAGE_KEY,
  RIGHT_PANEL_WIDTH_STORAGE_KEY,
  type RightPanelSurfaceId,
} from "../../lib/rightPanel";

export interface RightPanelState {
  isOpen: boolean;
  /** The width the user chose, in pixels. Saved between launches. */
  width: number;
  /**
   * The width the panel shows at: `width`, narrowed when the room beside
   * the sidebars is too small for it.
   */
  shownWidth: number;
  /** The surface the panel shows, or null for the picker. */
  surface: RightPanelSurfaceId | null;
  show: () => void;
  hide: () => void;
  toggle: () => void;
  /** Set the panel width, during a drag. Kept between the minimum and the room the layout leaves. */
  setWidth: (width: number) => void;
  /** Report the pixels the main content and the panel share. The panel measures them. */
  setAvailableWidth: (available: number) => void;
  /** Save the current width, when a drag or key press ends. */
  saveWidth: () => void;
  /** Show `id` in the panel. */
  openSurface: (id: RightPanelSurfaceId) => void;
  /** Go back to the picker. */
  closeSurface: () => void;
}

const RightPanelContext = createContext<RightPanelState | null>(null);

function readStored<T>(key: string, parse: (saved: string | null) => T): T {
  try {
    return parse(localStorage.getItem(key));
  } catch (err) {
    // Storage that cannot be read only costs the saved value for this launch.
    console.warn(`[right-panel] could not read ${key}`, err);
    return parse(null);
  }
}

function writeStored(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch (err) {
    // The value still applies for this launch.
    console.warn(`[right-panel] could not save ${key}`, err);
  }
}

/**
 * Holds the right panel's visibility, width and surface for the whole app.
 * The open state and width are kept between launches. The surface is not,
 * so the panel starts on the picker.
 */
export function RightPanelProvider({ children }: { children: ReactNode }) {
  const [isOpen, setIsOpen] = useState(() => readStored(RIGHT_PANEL_OPEN_STORAGE_KEY, parseRightPanelOpen));
  const [width, setWidthState] = useState(() => readStored(RIGHT_PANEL_WIDTH_STORAGE_KEY, parseRightPanelWidth));
  const [surface, setSurface] = useState<RightPanelSurfaceId | null>(null);
  const widthRef = useRef(width);
  // Until the panel measures the layout, the window width stands in for it.
  const [available, setAvailable] = useState(() => window.innerWidth);
  const availableRef = useRef(available);

  const setOpen = useCallback((open: boolean) => {
    setIsOpen(open);
    writeStored(RIGHT_PANEL_OPEN_STORAGE_KEY, String(open));
  }, []);

  const show = useCallback(() => setOpen(true), [setOpen]);
  const hide = useCallback(() => setOpen(false), [setOpen]);
  const toggle = useCallback(() => setOpen(!isOpen), [isOpen, setOpen]);

  const setWidth = useCallback((next: number) => {
    const clamped = clampRightPanelWidth(next, maxRightPanelWidth(availableRef.current));
    widthRef.current = clamped;
    setWidthState(clamped);
  }, []);

  const setAvailableWidth = useCallback((next: number) => {
    availableRef.current = next;
    setAvailable(next);
  }, []);

  const shownWidth = shownRightPanelWidth(width, available);

  const saveWidth = useCallback(() => writeStored(RIGHT_PANEL_WIDTH_STORAGE_KEY, String(widthRef.current)), []);

  const openSurface = useCallback((id: RightPanelSurfaceId) => setSurface(id), []);
  const closeSurface = useCallback(() => setSurface(null), []);

  const value = useMemo<RightPanelState>(
    () => ({ isOpen, width, shownWidth, surface, show, hide, toggle, setWidth, setAvailableWidth, saveWidth, openSurface, closeSurface }),
    [isOpen, width, shownWidth, surface, show, hide, toggle, setWidth, setAvailableWidth, saveWidth, openSurface, closeSurface],
  );

  return <RightPanelContext.Provider value={value}>{children}</RightPanelContext.Provider>;
}

/** The right panel's state. Must be inside a RightPanelProvider. */
export function useRightPanel(): RightPanelState {
  const state = useContext(RightPanelContext);
  if (!state) throw new Error("useRightPanel must be used inside a RightPanelProvider");
  return state;
}

/** The right panel's state, or null outside a RightPanelProvider. */
export function useOptionalRightPanel(): RightPanelState | null {
  return useContext(RightPanelContext);
}
