import { uiText } from "./i18n";
import { useEffect, useState } from "react";
// Open-licence (OFL-1.1) fonts that ship with the app, so these choices work
// on machines that do not have them installed. Each file registers a
// "<name> Variable" family. The stacks below try an installed copy first.
import "@fontsource-variable/jetbrains-mono/wght.css";
import "@fontsource-variable/fira-code/wght.css";
import "@fontsource-variable/cascadia-code/wght.css";

/** Which font setting: the interface font, or the font for code. */
export type FontSlot = "interface" | "monospace";

/** A font the user can pick, and the CSS font stack it applies. */
export interface FontOption {
  id: string;
  label: string;
  stack: string;
}

// Every stack ends with the default stack, so a font that is not installed
// falls back to the default instead of to the browser's serif font.
const DEFAULT_SANS = "Inter, Avenir, Helvetica, Arial, sans-serif";
const DEFAULT_MONO =
  'ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, "Liberation Mono", "Courier New", monospace';

/** Interface fonts. The first entry is the default. */
export const INTERFACE_FONTS: readonly FontOption[] = [
  { id: "inter", label: "Inter", stack: DEFAULT_SANS },
  {
    id: "system",
    get label() { return uiText("System"); },
    stack: `system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", Ubuntu, ${DEFAULT_SANS}`,
  },
  // WebKit only exposes SF Pro through the system font keywords, not by name.
  { id: "sf-pro", label: "SF Pro", stack: `-apple-system, BlinkMacSystemFont, ${DEFAULT_SANS}` },
  { id: "helvetica-neue", label: "Helvetica Neue", stack: `"Helvetica Neue", ${DEFAULT_SANS}` },
  { id: "avenir-next", label: "Avenir Next", stack: `"Avenir Next", ${DEFAULT_SANS}` },
  { id: "segoe-ui", label: "Segoe UI", stack: `"Segoe UI", ${DEFAULT_SANS}` },
  { id: "arial", label: "Arial", stack: `Arial, ${DEFAULT_SANS}` },
];

/** Monospace fonts. The first entry is the default. */
export const MONOSPACE_FONTS: readonly FontOption[] = [
  { id: "default", get label() { return uiText("System monospace"); }, stack: DEFAULT_MONO },
  // WebKit only exposes SF Mono through `ui-monospace`, not by name.
  { id: "sf-mono", label: "SF Mono", stack: `ui-monospace, "SF Mono", ${DEFAULT_MONO}` },
  { id: "menlo", label: "Menlo", stack: `Menlo, ${DEFAULT_MONO}` },
  { id: "monaco", label: "Monaco", stack: `Monaco, ${DEFAULT_MONO}` },
  { id: "jetbrains-mono", label: "JetBrains Mono", stack: `"JetBrains Mono", "JetBrains Mono Variable", ${DEFAULT_MONO}` },
  { id: "fira-code", label: "Fira Code", stack: `"Fira Code", "Fira Code Variable", ${DEFAULT_MONO}` },
  { id: "cascadia-code", label: "Cascadia Code", stack: `"Cascadia Code", "Cascadia Code Variable", ${DEFAULT_MONO}` },
  { id: "consolas", label: "Consolas", stack: `Consolas, ${DEFAULT_MONO}` },
];

const SLOTS: Record<FontSlot, { options: readonly FontOption[]; storageKey: string; cssVar: string }> = {
  interface: { options: INTERFACE_FONTS, storageKey: "automatic.font_interface", cssVar: "--font-sans" },
  monospace: { options: MONOSPACE_FONTS, storageKey: "automatic.font_monospace", cssVar: "--font-mono" },
};

const CHANGE_EVENT = "automatic:typography";

/** The font options for a slot. */
export function fontOptions(slot: FontSlot): readonly FontOption[] {
  return SLOTS[slot].options;
}

/**
 * Finds the option for a stored id. Returns the slot's default for a missing
 * or unknown id, so a font removed from the list does not break the setting.
 */
export function resolveFont(slot: FontSlot, id: string | null): FontOption {
  const options = SLOTS[slot].options;
  return options.find((o) => o.id === id) ?? options[0]!;
}

/** The stored font for a slot, or the slot's default. */
export function getFont(slot: FontSlot): FontOption {
  let raw: string | null = null;
  try {
    raw = localStorage.getItem(SLOTS[slot].storageKey);
  } catch {
    // localStorage can throw in restricted contexts. The default font is a safe answer.
  }
  return resolveFont(slot, raw);
}

/** Sets the CSS variable for a slot on the root element. */
function applyFont(slot: FontSlot, font: FontOption): void {
  document.documentElement.style.setProperty(SLOTS[slot].cssVar, font.stack);
}

/** Applies both stored fonts. Call once at startup. */
export function applyStoredFonts(): void {
  applyFont("interface", getFont("interface"));
  applyFont("monospace", getFont("monospace"));
}

/** Stores, applies and announces a font choice. Unknown ids store the default. */
export function setFont(slot: FontSlot, id: string): void {
  const font = resolveFont(slot, id);
  try {
    localStorage.setItem(SLOTS[slot].storageKey, font.id);
  } catch {
    // The font still applies for this session. It is not kept after a restart.
  }
  applyFont(slot, font);
  window.dispatchEvent(new CustomEvent(CHANGE_EVENT));
}

/** The current font for a slot. Re-renders when it changes. */
export function useFont(slot: FontSlot): FontOption {
  const [font, setFontState] = useState<FontOption>(() => getFont(slot));

  useEffect(() => {
    const refresh = () => setFontState(getFont(slot));
    const onStorage = (e: StorageEvent) => {
      if (e.key === SLOTS[slot].storageKey) {
        applyFont(slot, getFont(slot));
        refresh();
      }
    };
    window.addEventListener(CHANGE_EVENT, refresh);
    window.addEventListener("storage", onStorage);
    return () => {
      window.removeEventListener(CHANGE_EVENT, refresh);
      window.removeEventListener("storage", onStorage);
    };
  }, [slot]);

  return font;
}
