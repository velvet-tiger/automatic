import { uiText } from "./i18n";
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

export type Theme = "system" | "dark" | "light" | "corporate-dark" | "corporate-light" | "accessible" | "cyberpunk" | "synthwave-glow" | "coral" | "arctic-light" | "christmas" | "christmas-light";

/**
 * A selectable theme.
 *
 * `months` limits a seasonal theme to those months, counted from 0 as in
 * `Date.getMonth()`. A theme without `months` is available all year.
 */
export interface ThemeDefinition {
  id: Theme;
  name: string;
  description: string;
  colors: { primary: string; surface: string };
  months?: number[];
}

const DECEMBER = 11;

export const THEMES: ThemeDefinition[] = [
  {
    id: "dark",
    name: "Dark",
    get description() { return uiText("The default Automatic dark mode with subtle Indigo highlights."); },
    colors: { primary: "#6366f1", surface: "#18181b" }
  },
  {
    id: "light",
    name: "Light",
    get description() { return uiText("The default Automatic light mode with crisp Indigo highlights."); },
    colors: { primary: "#4f46e5", surface: "#ffffff" }
  },
  {
    id: "corporate-dark",
    name: "Corporate Dark",
    get description() { return uiText("Pure monochrome — black, dark grey, and white. No colour."); },
    colors: { primary: "#2a2a2a", surface: "#1a1a1a" }
  },
  {
    id: "corporate-light",
    name: "Corporate Light",
    get description() { return uiText("Pure monochrome light — white, light grey, and near-black. No colour."); },
    colors: { primary: "#2a2a2a", surface: "#ffffff" }
  },
  {
    id: "accessible",
    name: "Accessible",
    get description() { return uiText("WCAG AA+, CVD-safe. High contrast blue on white — readable for all vision types."); },
    colors: { primary: "#1d4ed8", surface: "#ffffff" }
  },
  {
    id: "cyberpunk",
    name: "Cyberpunk",
    get description() { return uiText("Deep dark backgrounds with vibrant Cyan and Electric Purple."); },
    colors: { primary: "#00f0ff", surface: "#18181b" }
  },
  {
    id: "synthwave-glow",
    name: "Synthwave Glow",
    get description() { return uiText("Rich dark purples with glowing Magenta and Amber."); },
    colors: { primary: "#ec4899", surface: "#4c1d95" }
  },
  {
    id: "coral",
    name: "Coral",
    get description() { return uiText("Stark dark mode with vibrant Coral and minimal Slate accents."); },
    colors: { primary: "#f97316", surface: "#27272a" }
  },
  {
    id: "arctic-light",
    name: "Arctic Light",
    get description() { return uiText("Clean, crisp light mode with cool Blue and Teal highlights."); },
    colors: { primary: "#0ea5e9", surface: "#ffffff" }
  },
  {
    id: "christmas",
    name: "Christmas",
    get description() { return uiText("December only. Pine green with Cranberry red and Gold."); },
    colors: { primary: "#dc2626", surface: "#0f2a1d" },
    months: [DECEMBER]
  },
  {
    id: "christmas-light",
    name: "Christmas Light",
    get description() { return uiText("December only. Warm snow white with Cranberry red and Pine green."); },
    colors: { primary: "#b91c1c", surface: "#fffdf7" },
    months: [DECEMBER]
  }
];

/** True for the two December themes, which share the snowfall effect. */
export function isChristmasTheme(theme: Theme): boolean {
  return theme === "christmas" || theme === "christmas-light";
}

/** True when `theme` can be used on `date`. "system" and non-seasonal themes always can. */
export function isThemeAvailable(theme: Theme, date: Date): boolean {
  const months = THEMES.find((t) => t.id === theme)?.months;
  return months === undefined || months.includes(date.getMonth());
}

/** The themes to offer on `date`. Seasonal themes are left out outside their months. */
export function availableThemes(date: Date): ThemeDefinition[] {
  return THEMES.filter((t) => isThemeAvailable(t.id, date));
}

/**
 * Switch a saved seasonal theme back to "system" once its season has ended.
 *
 * The app calls this at startup and again while it runs, so a theme saved on
 * 31 December does not survive into January. Returns true when it changed the
 * saved theme.
 */
export function retireOutOfSeasonTheme(date: Date): boolean {
  if (isThemeAvailable(getStoredTheme(), date)) return false;
  setStoredTheme("system");
  return true;
}

/**
 * Returns the resolved theme id when "system" is selected,
 * i.e. "dark" or "light" based on the OS preference.
 */
export function resolveSystemTheme(): "dark" | "light" {
  return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

export function applyTheme(theme: string) {
  if (theme === "sleek-hacker") theme = "corporate-dark";
  if (theme === "sleek") theme = "corporate-dark";
  if (theme === "neon-cyberpunk") theme = "cyberpunk";
  if (theme === "minimalist-coral") theme = "coral";

  // "system" resolves to dark or light based on OS preference
  if (theme === "system") theme = resolveSystemTheme();

  if (theme === "dark") {
    document.documentElement.removeAttribute("data-theme");
  } else {
    document.documentElement.setAttribute("data-theme", theme);
  }

  syncWindowBackground();
}

/**
 * Paint the native window and webview with the page's background colour.
 *
 * During a resize the window grows before the page redraws. Whatever the
 * native layers show fills that gap, and their default is white. Reading the
 * computed `body` colour keeps the CSS as the single source of theme colours.
 */
function syncWindowBackground(): void {
  if (!isTauri()) return;
  const rgb = getComputedStyle(document.body).backgroundColor.match(/\d+(\.\d+)?/g);
  if (!rgb || rgb.length < 3) {
    console.warn("[theme] cannot parse body background colour; window background left unchanged");
    return;
  }
  const [r, g, b] = rgb.slice(0, 3).map((n) => Math.round(Number(n)));
  getCurrentWebviewWindow()
    .setBackgroundColor([r, g, b, 255])
    .catch((err: unknown) => console.error("[theme] failed to set window background colour:", err));
}

const THEME_STORAGE_KEY = "automatic.theme";
const THEME_CHANGED_EVENT = "automatic:theme-changed";

const LEGACY_THEME_IDS: Record<string, Theme> = {
  "sleek-hacker": "corporate-dark",
  sleek: "corporate-dark",
  "neon-cyberpunk": "cyberpunk",
  "minimalist-coral": "coral",
};

/** The saved theme id, with renamed legacy ids mapped forward. Defaults to "system". */
export function getStoredTheme(): Theme {
  const saved = localStorage.getItem(THEME_STORAGE_KEY);
  if (!saved) return "system";
  return LEGACY_THEME_IDS[saved] ?? (saved as Theme);
}

/**
 * Save, apply and announce a theme. Every theme change goes through here so
 * components that show the current theme (sidebar switcher, Settings) stay in step.
 */
export function setStoredTheme(theme: Theme): void {
  localStorage.setItem(THEME_STORAGE_KEY, theme);
  applyTheme(theme);
  window.dispatchEvent(new CustomEvent<Theme>(THEME_CHANGED_EVENT, { detail: theme }));
}

/** Subscribe to theme changes made through `setStoredTheme`. Returns an unsubscribe function. */
export function onThemeChanged(listener: (theme: Theme) => void): () => void {
  const handler = (e: Event) => listener((e as CustomEvent<Theme>).detail);
  window.addEventListener(THEME_CHANGED_EVENT, handler);
  return () => window.removeEventListener(THEME_CHANGED_EVENT, handler);
}
