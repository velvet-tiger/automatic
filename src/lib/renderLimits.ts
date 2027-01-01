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
  `(?:(?:>|(?:[-*+]|\\d{1,9}[.)])(?=[ \\t])|\\[\\^(?:\\\\.|[^\\[\\]\\\\\\s]){1,999}\\]:)[ \\t]*){${MAX_DEPTH}}`,
);

/** Indentation that can continue `MAX_DEPTH` lists from the lines above. Each list needs two columns. */
const DEEP_INDENT = new RegExp(`^(?: {2}|\\t){${MAX_DEPTH}}`, "m");

/** An unbroken run of emphasis markers, which nests one level for every one or two of them. */
const EMPHASIS_RUN = new RegExp(`\\*{${MAX_DEPTH}}|_{${MAX_DEPTH}}`);

/**
 * The most emphasis and strikethrough characters in one paragraph. The parser compares each closing
 * marker with the earlier ones, so its time grows with the square of the count.
 */
const MAX_EMPHASIS = 2_000;

/** One emphasis or strikethrough character. An underscore inside a word, as in `snake_case`, is not one. */
const EMPHASIS = /[*~]|(?<![\p{L}\p{N}])_|_(?![\p{L}\p{N}])/gu;

/** Whether one paragraph has more than `MAX_EMPHASIS` emphasis characters. */
function hasCrowdedParagraph(markdown: string): boolean {
  return markdown.split(/\n[ \t\r]*\n/).some((paragraph) => (paragraph.match(EMPHASIS)?.length ?? 0) > MAX_EMPHASIS);
}

/**
 * Whether the markdown parser would take many seconds on this text: a line
 * that opens too many quotes, lists or emphasis, or a paragraph crowded with
 * emphasis markers. Check before parsing.
 */
export function isCostlyMarkdown(markdown: string): boolean {
  return DEEP_LINE.test(markdown) || DEEP_INDENT.test(markdown) || EMPHASIS_RUN.test(markdown) || hasCrowdedParagraph(markdown);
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
 * tables would fill more than `max` cells. The step to HTML creates the
 * padded cells, and a 31 KB table can use all memory there.
 */
export function remarkTableLimit(max: number = MAX_NODES) {
  return (tree: MarkdownRoot) => {
    const pending: MarkdownContent[] = [...tree.children];
    let cells = 0;
    for (let node = pending.pop(); node !== undefined; node = pending.pop()) {
      if (node.type === "table") {
        cells += (node.children[0]?.children.length ?? 0) * node.children.length;
        if (cells > max) throw new RangeError(`The tables have more than ${max} cells.`);
      } else if ("children" in node) {
        for (const child of node.children) pending.push(child);
      }
    }
  };
}

/** Rehype plugin, for use before the costly plugins: throw a `RangeError` when the tree has more than `max` nodes. */
export function rehypeSizeLimit(max: number = MAX_NODES) {
  return (tree: Root) => {
    const pending: RootContent[] = [...tree.children];
    let count = 0;
    for (let node = pending.pop(); node !== undefined; node = pending.pop()) {
      count += 1;
      if (count > max) throw new RangeError(`The text makes more than ${max} nodes.`);
      if (node.type === "element") for (const child of node.children) pending.push(child);
    }
  };
}
