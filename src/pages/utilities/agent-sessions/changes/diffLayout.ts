import { uiText } from "../../../../lib/i18n";
/**
 * Diff layouts: how a file's hunks are laid out on screen (unified, side by
 * side, or changes only), the stored layout choice, and a parser that turns
 * a raw unified patch, such as GitHub's `patch` field, into hunks. Pure
 * apart from the stored choice, so each layout can be tested on its own.
 */
import { useSyncExternalStore } from "react";
import type { DiffLine, Hunk } from "./changes";

export type DiffLayout = "unified" | "split" | "changes";

export const DIFF_LAYOUTS: { value: DiffLayout; label: string; title: string }[] = [
  { value: "unified", get label() { return uiText("Unified"); }, get title() { return uiText("Old and new lines in one column"); } },
  { value: "split", get label() { return uiText("Side by side"); }, get title() { return uiText("Old lines on the left, new lines on the right"); } },
  { value: "changes", get label() { return uiText("Changes only"); }, get title() { return uiText("Only added and removed lines"); } },
];

/** localStorage key for the chosen layout, per machine. */
export const DIFF_LAYOUT_STORAGE_KEY = "automatic.diffLayout";

/** The stored layout, or "unified" when nothing valid is stored. */
export function parseDiffLayout(raw: string | null): DiffLayout {
  return raw === "split" || raw === "changes" || raw === "unified" ? raw : "unified";
}

const listeners = new Set<() => void>();
let current: DiffLayout | null = null;

function readStored(): DiffLayout {
  try {
    return parseDiffLayout(localStorage.getItem(DIFF_LAYOUT_STORAGE_KEY));
  } catch (err) {
    console.error("Could not read the diff layout:", err);
    return "unified";
  }
}

function getLayout(): DiffLayout {
  current ??= readStored();
  return current;
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/**
 * Stores the layout and updates every open diff. A storage failure only
 * loses the choice for the next launch.
 */
export function setDiffLayout(layout: DiffLayout): void {
  current = layout;
  try {
    localStorage.setItem(DIFF_LAYOUT_STORAGE_KEY, layout);
  } catch (err) {
    console.error("Could not save the diff layout:", err);
  }
  listeners.forEach((listener) => listener());
}

/** The current layout. Every diff shares it, so a change shows everywhere at once. */
export function useDiffLayout(): DiffLayout {
  return useSyncExternalStore(subscribe, getLayout);
}

/** Forgets the cached layout, so tests start from storage. */
export function resetDiffLayoutForTests(): void {
  current = null;
}

/** One side-by-side row. A null side is filler, where the other side has more lines. */
export interface SplitRow {
  left: DiffLine | null;
  right: DiffLine | null;
}

/**
 * Pairs a hunk's lines for side by side. A context line fills both sides.
 * Each run of removed and added lines is paired in order, so the first
 * removed line sits beside the first added line, and the shorter run gets
 * filler rows.
 */
export function splitRows(lines: DiffLine[]): SplitRow[] {
  const rows: SplitRow[] = [];
  let removed: DiffLine[] = [];
  let added: DiffLine[] = [];
  const flush = () => {
    for (let i = 0; i < Math.max(removed.length, added.length); i++) {
      rows.push({ left: removed[i] ?? null, right: added[i] ?? null });
    }
    removed = [];
    added = [];
  };
  for (const line of lines) {
    if (line.kind === "removed") {
      // A removed line after added ones starts a new run.
      if (added.length > 0) flush();
      removed.push(line);
    } else if (line.kind === "added") {
      added.push(line);
    } else {
      flush();
      rows.push({ left: line, right: line });
    }
  }
  flush();
  return rows;
}

/** The hunk's added and removed lines, without context. */
export function changedLines(lines: DiffLine[]): DiffLine[] {
  return lines.filter((line) => line.kind !== "context");
}

const HUNK_HEADER = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/;

/**
 * Parses a unified patch into hunks with old and new line numbers taken
 * from each `@@` header. Lines before the first header (file headers) and
 * "\ No newline at end of file" markers are skipped, as they are not lines
 * of the file. Throws on a malformed `@@` header, since every number after
 * it would be wrong.
 */
export function parsePatch(patch: string): Hunk[] {
  const hunks: Hunk[] = [];
  let hunk: Hunk | null = null;
  let oldLine = 0;
  let newLine = 0;
  const raw = patch.split("\n");
  // A patch ending in a newline leaves one empty string that is not a line.
  if (raw.length > 0 && raw[raw.length - 1] === "") raw.pop();
  for (const text of raw) {
    if (text.startsWith("@@")) {
      const match = HUNK_HEADER.exec(text);
      if (!match) throw new Error(`The diff has a malformed hunk header: ${text}`);
      oldLine = Number(match[1]);
      newLine = Number(match[2]);
      hunk = { header: text, lines: [] };
      hunks.push(hunk);
      continue;
    }
    if (!hunk || text.startsWith("\\")) continue;
    if (text.startsWith("+")) {
      hunk.lines.push({ kind: "added", text: text.slice(1), oldLine: null, newLine: newLine++ });
    } else if (text.startsWith("-")) {
      hunk.lines.push({ kind: "removed", text: text.slice(1), oldLine: oldLine++, newLine: null });
    } else {
      // A context line starts with a space. Some tools trim it from blank lines.
      hunk.lines.push({ kind: "context", text: text.slice(1), oldLine: oldLine++, newLine: newLine++ });
    }
  }
  return hunks;
}
