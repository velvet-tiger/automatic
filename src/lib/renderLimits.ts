import type { Root, RootContent } from "hast";
import type { Root as MarkdownRoot, RootContent as MarkdownContent } from "mdast";

// Deep nesting overflows the call stack in the parsers and in React, and some
// of those overflows happen where no error boundary can catch them. Written
// text stays far below this limit.
const MAX_DEPTH = 200;

/**
 * Text at GitHub's 65,536 character limit rarely passes this. A table can,
 * because every short row is padded to the width of the header.
 */
const MAX_NODES = 50_000;

/**
 * `MAX_DEPTH` quote, list or footnote markers in a row. It is not tied to the
 * start of the line, so text the parser skips first cannot hide the markers.
 */
const DEEP_LINE = new RegExp(
  `(?:(?:>|(?:[-*+]|\\d{1,9}[.)])(?=[ \\t])|\\[\\^(?:\\\\.|[^\\]\\\\\\s]){1,999}\\]:)[ \\t]*){${MAX_DEPTH}}`,
);

/**
 * Whether one line of markdown opens too many quotes or lists. The markdown
 * parser itself takes many seconds on such a line, so check before parsing.
 */
export function hasDeepLine(markdown: string): boolean {
  return DEEP_LINE.test(markdown);
}

/** Rehype plugin: throw a `RangeError` when the tree is nested deeper than `MAX_DEPTH`. */
export function rehypeNestingLimit() {
  return (tree: Root) => {
    const pending: { node: RootContent; depth: number }[] = tree.children.map((node) => ({ node, depth: 1 }));
    for (let next = pending.pop(); next !== undefined; next = pending.pop()) {
      const { node, depth } = next;
      if (depth > MAX_DEPTH) throw new RangeError(`The text is nested more than ${MAX_DEPTH} levels deep.`);
      if (node.type === "element") for (const child of node.children) pending.push({ node: child, depth: depth + 1 });
    }
  };
}

/**
 * Remark plugin, for use after `remark-gfm`: throw a `RangeError` when the
 * tables would fill more than `MAX_NODES` cells. The step to HTML creates the
 * padded cells, and a 31 KB table can use all memory there.
 */
export function remarkTableLimit() {
  return (tree: MarkdownRoot) => {
    const pending: MarkdownContent[] = [...tree.children];
    let cells = 0;
    for (let node = pending.pop(); node !== undefined; node = pending.pop()) {
      if (node.type === "table") {
        cells += (node.children[0]?.children.length ?? 0) * node.children.length;
        if (cells > MAX_NODES) throw new RangeError(`The tables have more than ${MAX_NODES} cells.`);
      } else if ("children" in node) {
        for (const child of node.children) pending.push(child);
      }
    }
  };
}

/** Rehype plugin, for use before the costly plugins: throw a `RangeError` when the tree has more than `MAX_NODES` nodes. */
export function rehypeSizeLimit() {
  return (tree: Root) => {
    const pending: RootContent[] = [...tree.children];
    let count = 0;
    for (let node = pending.pop(); node !== undefined; node = pending.pop()) {
      count += 1;
      if (count > MAX_NODES) throw new RangeError(`The text makes more than ${MAX_NODES} nodes.`);
      if (node.type === "element") for (const child of node.children) pending.push(child);
    }
  };
}
