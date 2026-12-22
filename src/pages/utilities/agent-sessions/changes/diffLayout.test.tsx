/**
 * Diff layouts: the patch parser, side-by-side pairing, the changes-only
 * filter, the stored layout, and the switch in the shared diff view.
 */
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import DiffBodyView from "./DiffBodyView";
import type { DiffLine } from "./changes";
import { changedLines, DIFF_LAYOUT_STORAGE_KEY, parseDiffLayout, parsePatch, resetDiffLayoutForTests, setDiffLayout, splitRows } from "./diffLayout";

const ctx = (text: string, oldLine: number, newLine: number): DiffLine => ({ kind: "context", text, oldLine, newLine });
const del = (text: string, oldLine: number): DiffLine => ({ kind: "removed", text, oldLine, newLine: null });
const add = (text: string, newLine: number): DiffLine => ({ kind: "added", text, oldLine: null, newLine });

afterEach(() => {
  localStorage.clear();
  resetDiffLayoutForTests();
});

describe("parsePatch", () => {
  it("numbers lines from each hunk header", () => {
    const patch = ["@@ -16,3 +16,4 @@ use", " a", "-b", "+B", "+c", "@@ -40 +41 @@", " z"].join("\n");
    expect(parsePatch(patch)).toEqual([
      { header: "@@ -16,3 +16,4 @@ use", lines: [ctx("a", 16, 16), del("b", 17), add("B", 17), add("c", 18)] },
      { header: "@@ -40 +41 @@", lines: [ctx("z", 40, 41)] },
    ]);
  });

  it("skips file headers, no-newline markers and a trailing newline", () => {
    const patch = ["--- a/x", "+++ b/x", "@@ -1 +1 @@", "-old", "\\ No newline at end of file", "+new", ""].join("\n");
    expect(parsePatch(patch)).toEqual([{ header: "@@ -1 +1 @@", lines: [del("old", 1), add("new", 1)] }]);
  });

  it("keeps a blank context line whose leading space was trimmed", () => {
    expect(parsePatch("@@ -1,2 +1,2 @@\n\n x")[0].lines).toEqual([ctx("", 1, 1), ctx("x", 2, 2)]);
  });

  it("refuses a malformed hunk header", () => {
    expect(() => parsePatch("@@ broken @@\n x")).toThrow("malformed hunk header");
  });
});

describe("splitRows", () => {
  it("pairs removed and added runs, filling the shorter side", () => {
    const lines = [ctx("a", 1, 1), del("b", 2), del("c", 3), add("B", 2), ctx("d", 4, 3)];
    expect(splitRows(lines)).toEqual([
      { left: lines[0], right: lines[0] },
      { left: lines[1], right: lines[3] },
      { left: lines[2], right: null },
      { left: lines[4], right: lines[4] },
    ]);
  });

  it("puts pure additions and pure deletions on one side", () => {
    expect(splitRows([add("x", 1)])).toEqual([{ left: null, right: add("x", 1) }]);
    expect(splitRows([del("y", 1)])).toEqual([{ left: del("y", 1), right: null }]);
  });

  it("starts a new run when a removal follows additions", () => {
    const lines = [del("a", 1), add("A", 1), del("b", 2), add("B", 2)];
    expect(splitRows(lines)).toEqual([
      { left: lines[0], right: lines[1] },
      { left: lines[2], right: lines[3] },
    ]);
  });
});

describe("changedLines", () => {
  it("drops context lines", () => {
    expect(changedLines([ctx("a", 1, 1), del("b", 2), add("B", 2)])).toEqual([del("b", 2), add("B", 2)]);
  });
});

describe("parseDiffLayout", () => {
  it("falls back to unified for anything unknown", () => {
    expect(parseDiffLayout("split")).toBe("split");
    expect(parseDiffLayout("changes")).toBe("changes");
    expect(parseDiffLayout(null)).toBe("unified");
    expect(parseDiffLayout("sideways")).toBe("unified");
  });
});

describe("DiffBodyView layouts", () => {
  const body = { type: "text" as const, hunks: [{ header: "@@ -1,2 +1,2 @@", lines: [ctx("keep", 1, 1), del("old", 2), add("new", 2)] }] };

  const rows = () => within(screen.getByRole("region", { name: "Diff of a.ts" })).getAllByRole("row");

  it("switches layout, stores it and updates every open diff", () => {
    render(
      <>
        <DiffBodyView path="a.ts" body={body} />
        <DiffBodyView path="b.ts" body={body} />
      </>,
    );
    // Unified: header, context, removed, added.
    expect(rows()).toHaveLength(4);

    fireEvent.click(screen.getAllByRole("button", { name: "Side by side" })[0]);
    // Side by side: header, context, one paired row.
    expect(rows()).toHaveLength(3);
    const paired = rows()[2];
    expect(paired).toHaveTextContent("-old");
    expect(paired).toHaveTextContent("+new");
    expect(localStorage.getItem(DIFF_LAYOUT_STORAGE_KEY)).toBe("split");
    for (const button of screen.getAllByRole("button", { name: "Side by side" })) {
      expect(button).toHaveAttribute("aria-pressed", "true");
    }

    fireEvent.click(screen.getAllByRole("button", { name: "Changes only" })[0]);
    // Changes only: header, removed, added.
    expect(rows()).toHaveLength(3);
    expect(screen.getByRole("region", { name: "Diff of a.ts" })).not.toHaveTextContent("keep");
  });

  it("opens in the stored layout", () => {
    localStorage.setItem(DIFF_LAYOUT_STORAGE_KEY, "split");
    render(<DiffBodyView path="a.ts" body={body} />);
    expect(screen.getByRole("button", { name: "Side by side" })).toHaveAttribute("aria-pressed", "true");
  });

  it("wraps long lines only when asked, in every layout", () => {
    for (const layout of ["unified", "split", "changes"] as const) {
      act(() => setDiffLayout(layout));
      const { rerender, unmount } = render(<DiffBodyView path="a.ts" body={body} />);
      const region = screen.getByRole("region", { name: "Diff of a.ts" });
      expect(region.querySelector("table")).toHaveClass("min-w-full");
      expect(region.querySelectorAll(".whitespace-pre")).not.toHaveLength(0);
      expect(region.querySelectorAll(".whitespace-pre-wrap")).toHaveLength(0);
      rerender(<DiffBodyView path="a.ts" body={body} wrap />);
      expect(region.querySelector("table")).toHaveClass("w-full");
      expect(region.querySelectorAll(".whitespace-pre")).toHaveLength(0);
      expect(region.querySelectorAll(".whitespace-pre-wrap.wrap-anywhere")).not.toHaveLength(0);
      unmount();
    }
  });
});
