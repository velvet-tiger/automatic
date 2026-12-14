import type { ITheme } from "@xterm/xterm";

/** A design token's value on the page, such as `--bg-input`. */
function token(styles: CSSStyleDeclaration, name: string): string | undefined {
  const value = styles.getPropertyValue(name).trim();
  return value === "" ? undefined : value;
}

/**
 * The ANSI colours with no design token on a dark background. On a dark
 * theme the theme's own tokens give red, green, yellow, blue and magenta.
 */
export const DARK_ANSI: ITheme = {
  black: "#3f3f46",
  white: "#d4d4d8",
  cyan: "#22d3ee",
  brightBlack: "#8b8b94",
  brightRed: "#f87171",
  brightGreen: "#4ade80",
  brightYellow: "#fbbf24",
  brightBlue: "#818cf8",
  brightMagenta: "#c084fc",
  brightCyan: "#67e8f9",
  brightWhite: "#fafafa",
};

/**
 * Every ANSI colour on a light background. The theme tokens are not used
 * here: `--warning` and `--success` are too pale to read on white, and
 * xterm's defaults suit only dark backgrounds.
 */
export const LIGHT_ANSI: ITheme = {
  black: "#18181b",
  red: "#b91c1c",
  green: "#15803d",
  yellow: "#854d0e",
  blue: "#4338ca",
  magenta: "#7e22ce",
  white: "#52525b",
  cyan: "#0e7490",
  brightBlack: "#52525b",
  brightRed: "#b91c1c",
  brightGreen: "#15803d",
  brightYellow: "#854d0e",
  brightBlue: "#4338ca",
  brightMagenta: "#7e22ce",
  brightCyan: "#155e75",
  brightWhite: "#27272a",
};

/** The selection colour on a light background: a clear blue that dark text stays readable on. */
const LIGHT_SELECTION = "#93c5fd";

/** The red, green and blue channels (0 to 255) of `#rrggbb` or `rgb(...)`, or null. */
function channelsOf(colour: string | undefined): [number, number, number] | null {
  if (!colour) return null;
  let channels: number[] | null = null;
  const hex = /^#([0-9a-f]{6})$/i.exec(colour);
  if (hex) channels = [0, 2, 4].map((i) => parseInt(hex[1].slice(i, i + 2), 16));
  const rgb = /^rgba?\(([^)]+)\)$/i.exec(colour);
  if (rgb) channels = rgb[1].split(",").slice(0, 3).map((part) => Number(part.trim()));
  if (!channels || channels.length < 3 || channels.some((c) => !Number.isFinite(c))) return null;
  return [channels[0], channels[1], channels[2]];
}

/** Whether a CSS colour such as `#ffffff` or `rgb(255, 255, 255)` is light. */
export function isLightColour(colour: string | undefined): boolean {
  const channels = channelsOf(colour);
  if (!channels) return false;
  const [r, g, b] = channels;
  // Perceived brightness (ITU-R BT.601), 0 to 255.
  return 0.299 * r + 0.587 * g + 0.114 * b > 140;
}

/** The WCAG contrast ratio of two colours, from 1 to 21. NaN when either cannot be read. */
export function contrastRatio(a: string, b: string): number {
  const luminance = (colour: string): number => {
    const channels = channelsOf(colour);
    if (!channels) return NaN;
    const [r, g, b] = channels.map((c) => {
      const v = c / 255;
      return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const [high, low] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (high + 0.05) / (low + 0.05);
}

/**
 * The terminal's colours from the app's design tokens, so it follows the
 * theme. The ANSI colours with no token come from a light or dark palette
 * that matches the background.
 */
export function themeFromTokens(): ITheme {
  const styles = getComputedStyle(document.documentElement);
  const background = token(styles, "--bg-input");
  const base: ITheme = {
    background,
    foreground: token(styles, "--text-base"),
    cursor: token(styles, "--text-base"),
    cursorAccent: background,
  };
  if (isLightColour(background)) return { ...base, ...LIGHT_ANSI, selectionBackground: LIGHT_SELECTION };
  return {
    ...base,
    ...DARK_ANSI,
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
