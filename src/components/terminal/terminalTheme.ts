import type { ITheme } from "@xterm/xterm";

/** A design token's value on the page, such as `--bg-input`. */
function token(styles: CSSStyleDeclaration, name: string): string | undefined {
  const value = styles.getPropertyValue(name).trim();
  return value === "" ? undefined : value;
}

/**
 * The ANSI colours with no design token, readable on a dark or a light
 * background. xterm's defaults suit only dark ones: its white and bright
 * white would vanish on a light theme.
 */
const DARK_ANSI: ITheme = {
  black: "#3f3f46",
  white: "#d4d4d8",
  cyan: "#22d3ee",
  brightBlack: "#71717a",
  brightRed: "#f87171",
  brightGreen: "#4ade80",
  brightYellow: "#fbbf24",
  brightBlue: "#818cf8",
  brightMagenta: "#c084fc",
  brightCyan: "#67e8f9",
  brightWhite: "#fafafa",
};

const LIGHT_ANSI: ITheme = {
  black: "#18181b",
  white: "#52525b",
  cyan: "#0e7490",
  brightBlack: "#52525b",
  brightRed: "#b91c1c",
  brightGreen: "#15803d",
  brightYellow: "#a16207",
  brightBlue: "#4338ca",
  brightMagenta: "#7e22ce",
  brightCyan: "#155e75",
  brightWhite: "#27272a",
};

/** Whether a CSS colour such as `#ffffff` or `rgb(255, 255, 255)` is light. */
export function isLightColour(colour: string | undefined): boolean {
  if (!colour) return false;
  let channels: number[] | null = null;
  const hex = /^#([0-9a-f]{6})$/i.exec(colour);
  if (hex) channels = [0, 2, 4].map((i) => parseInt(hex[1].slice(i, i + 2), 16));
  const rgb = /^rgba?\(([^)]+)\)$/i.exec(colour);
  if (rgb) channels = rgb[1].split(",").slice(0, 3).map((part) => Number(part.trim()));
  if (!channels || channels.some((c) => !Number.isFinite(c))) return false;
  const [r, g, b] = channels;
  // Perceived brightness (ITU-R BT.601), 0 to 255.
  return 0.299 * r + 0.587 * g + 0.114 * b > 140;
}

/**
 * The terminal's colours from the app's design tokens, so it follows the
 * theme. The ANSI colours with no token come from a light or dark palette
 * that matches the background.
 */
export function themeFromTokens(): ITheme {
  const styles = getComputedStyle(document.documentElement);
  const background = token(styles, "--bg-input");
  return {
    ...(isLightColour(background) ? LIGHT_ANSI : DARK_ANSI),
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

export function monoFont(): string {
  return token(getComputedStyle(document.documentElement), "--font-mono") ?? "monospace";
}
