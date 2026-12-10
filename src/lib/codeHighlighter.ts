import { createCssVariablesTheme, createHighlighterCoreSync, type ThemedToken } from "shiki/core";
import { createJavaScriptRegexEngine } from "shiki/engine/javascript";
import bash from "shiki/langs/bash.mjs";
import css from "shiki/langs/css.mjs";
import diff from "shiki/langs/diff.mjs";
import html from "shiki/langs/html.mjs";
import javascript from "shiki/langs/javascript.mjs";
import json from "shiki/langs/json.mjs";
import jsx from "shiki/langs/jsx.mjs";
import markdown from "shiki/langs/markdown.mjs";
import php from "shiki/langs/php.mjs";
import python from "shiki/langs/python.mjs";
import rust from "shiki/langs/rust.mjs";
import sql from "shiki/langs/sql.mjs";
import toml from "shiki/langs/toml.mjs";
import tsx from "shiki/langs/tsx.mjs";
import typescript from "shiki/langs/typescript.mjs";
import xml from "shiki/langs/xml.mjs";
import yaml from "shiki/langs/yaml.mjs";

// This module pulls in every grammar, so it is large. Load it with a dynamic
// import (see useCodeHighlighter) to keep it out of the main bundle.

/**
 * Colours come from `--shiki-*` CSS variables, which `App.css` sets per
 * theme. So every Automatic theme can colour code its own way.
 */
const THEME = createCssVariablesTheme({ name: "automatic", variablePrefix: "--shiki-", fontStyle: true });

/**
 * Built once, synchronously. The JavaScript regex engine avoids loading the
 * Oniguruma WASM file, so highlighting never waits after this module loads.
 */
const highlighter = createHighlighterCoreSync({
  themes: [THEME],
  langs: [bash, css, diff, html, javascript, json, jsx, markdown, php, python, rust, sql, toml, tsx, typescript, xml, yaml],
  engine: createJavaScriptRegexEngine(),
});

/**
 * Fence labels that differ from a grammar name or alias. Shiki already knows
 * common aliases such as `ts`, `js`, `sh`, `py`, `rs` and `yml`.
 */
const EXTRA_ALIASES: Record<string, string> = {
  zsh: "bash",
  console: "bash",
  jsonc: "json",
  json5: "json",
  svg: "xml",
};

/** The grammar for a fence label, or null when no loaded grammar matches. */
export function resolveLanguage(lang: string): string | null {
  const key = lang.trim().toLowerCase();
  if (!key) return null;
  const name = EXTRA_ALIASES[key] ?? key;
  return highlighter.getLoadedLanguages().includes(name) ? name : null;
}

/**
 * Split `code` into coloured tokens, one array per line.
 *
 * Returns null when the language is unknown, so the caller shows plain text.
 * Each token's `color` is a `var(--shiki-…)` value. Token content is plain
 * text, so callers render it as React text and never as HTML.
 */
export function highlightTokens(code: string, lang: string): ThemedToken[][] | null {
  const resolved = resolveLanguage(lang);
  if (!resolved) return null;
  return highlighter.codeToTokensBase(code, { lang: resolved, theme: THEME.name });
}
