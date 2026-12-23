import type { Root, RootContent } from "hast";
// Adds the `raw` node type to hast.
import type {} from "mdast-util-to-hast";

// An HTML parser re-opens every unclosed formatting tag inside each later
// block. A 25 KB text with 1,500 open `<b>` tags and 3,000 paragraphs becomes
// millions of elements and freezes the window. Under an unknown tag name the
// parser treats them as ordinary elements, so the tree stays the size of the
// text. An unclosed link then nests later links instead of ending at them, so
// the renderer must not draw a link inside a link.

const PREFIX = "shielded-";
const NAMES = ["a", "b", "big", "code", "em", "font", "i", "nobr", "s", "small", "strike", "strong", "tt", "u"];
const FORMATTING: ReadonlySet<string> = new Set(NAMES);
const SHIELDED: ReadonlySet<string> = new Set(NAMES.map((name) => PREFIX + name));
const RAW_TAG = new RegExp(`<(/?)(${NAMES.join("|")})(?=[\\s/>]|$)`, "gi");

/** Call `visit` on every node below `root`. It uses a list, not recursion, because the text decides the depth. */
function eachNode(root: Root, visit: (node: RootContent) => void): void {
  const pending: RootContent[] = [...root.children];
  for (let node = pending.pop(); node !== undefined; node = pending.pop()) {
    visit(node);
    if (node.type === "element") for (const child of node.children) pending.push(child);
  }
}

/** Rehype plugin, for use before `rehype-raw`: rename formatting tags in place so the parser does not repeat them. */
export function rehypeShieldFormatting() {
  return (tree: Root) =>
    eachNode(tree, (node) => {
      if (node.type === "raw") node.value = node.value.replace(RAW_TAG, `<$1${PREFIX}$2`);
      else if (node.type === "element" && FORMATTING.has(node.tagName)) node.tagName = PREFIX + node.tagName;
    });
}

/** Rehype plugin, for use after `rehype-raw`: give the renamed tags their own names back, in place. */
export function rehypeUnshieldFormatting() {
  return (tree: Root) =>
    eachNode(tree, (node) => {
      if (node.type === "element" && SHIELDED.has(node.tagName)) node.tagName = node.tagName.slice(PREFIX.length);
    });
}
