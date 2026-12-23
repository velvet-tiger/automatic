import type { Root, RootContent } from "hast";

// Deep nesting overflows the call stack in the parsers and in React, and some
// of those overflows happen where no error boundary can catch them. Written
// text stays far below this limit.
const MAX_DEPTH = 200;

/**
 * Text at GitHub's 65,536 character limit rarely passes this. A table can,
 * because every short row is padded to the width of the header.
 */
const MAX_NODES = 50_000;

/** `MAX_DEPTH` quote or list markers at the start of one line. */
const DEEP_LINE = new RegExp(`^(?:[ \\t]*(?:>|(?:[-*+]|\\d{1,9}[.)])(?=[ \\t]))){${MAX_DEPTH}}`, "m");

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
