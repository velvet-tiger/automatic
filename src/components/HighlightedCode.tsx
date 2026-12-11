import React, { useEffect, useMemo, useState } from "react";
import type { highlightTokens } from "../lib/codeHighlighter";

type Highlight = typeof highlightTokens;

// One shared load for the whole app. The highlighter module holds every
// grammar, so it is fetched on first use instead of with the main bundle.
let loaded: Highlight | null = null;
let loading: Promise<Highlight> | null = null;

function loadHighlighter(): Promise<Highlight> {
  loading ??= import("../lib/codeHighlighter").then(
    (m) => (loaded = m.highlightTokens),
    (e: unknown) => {
      // Let the next code block try again instead of caching the failure.
      loading = null;
      throw e;
    },
  );
  return loading;
}

/**
 * The highlight function, or null until the highlighter has loaded.
 * After the first load every caller gets it on its first render.
 */
export function useCodeHighlighter(): Highlight | null {
  const [highlight, setHighlight] = useState<Highlight | null>(() => loaded);

  useEffect(() => {
    if (highlight) return;
    let live = true;
    loadHighlighter().then(
      (fn) => {
        if (live) setHighlight(() => fn);
      },
      (e: unknown) => {
        // Code still shows as plain text, so the reply stays readable.
        console.error("Could not load the code highlighter:", e);
      },
    );
    return () => {
      live = false;
    };
  }, [highlight]);

  return highlight;
}

// Bit flags from Shiki's FontStyle enum.
const ITALIC = 1;
const BOLD = 2;
const UNDERLINE = 4;

/**
 * Render `code` with syntax colours for `lang`.
 *
 * Shows plain text while the highlighter loads, and for languages it does not
 * know. Output is React text nodes only, so code can never inject HTML.
 */
export function HighlightedCode({ code, lang }: { code: string; lang: string }) {
  const highlight = useCodeHighlighter();
  const lines = useMemo(() => (highlight ? highlight(code, lang) : null), [highlight, code, lang]);

  if (!lines) return <>{code}</>;

  return (
    <>
      {lines.map((tokens, li) => (
        <React.Fragment key={li}>
          {li > 0 && "\n"}
          {tokens.map((token, ti) => {
            const style = token.fontStyle ?? 0;
            return (
              <span
                key={ti}
                style={{
                  color: token.color,
                  fontStyle: style & ITALIC ? "italic" : undefined,
                  fontWeight: style & BOLD ? 600 : undefined,
                  textDecoration: style & UNDERLINE ? "underline" : undefined,
                }}
              >
                {token.content}
              </span>
            );
          })}
        </React.Fragment>
      ))}
    </>
  );
}
