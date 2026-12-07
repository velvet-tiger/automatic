import { escapeYamlDoubleQuoted } from "./yaml";

/** Flat key/value view of a markdown file's YAML frontmatter. */
export interface Frontmatter {
  name?: string;
  description?: string;
  [key: string]: string | undefined;
}

/** Escape sequences unescaped inside a double-quoted value. */
const DOUBLE_QUOTED_ESCAPES: Record<string, string> = { n: "\n", r: "\r", t: "\t" };

/**
 * Parse a scalar value written on the same line as its key.
 * A value wrapped in matching quotes keeps everything inside them, with
 * `\n`, `\r`, `\t`, `\"` and `\\` unescaped in double quotes, and `''`
 * unescaped in single quotes.
 * An unquoted value drops a trailing ` # comment`, as YAML does.
 */
function parseInlineValue(rest: string): string {
  const double = rest.match(/^"((?:[^"\\]|\\.)*)"(?:\s+#.*)?$/);
  if (double) return double[1]!.replace(/\\([nrt"\\])/g, (_, c: string) => DOUBLE_QUOTED_ESCAPES[c] ?? c);
  const single = rest.match(/^'((?:[^']|'')*)'(?:\s+#.*)?$/);
  if (single) return single[1]!.replace(/''/g, "'");
  return rest.replace(/\s+#.*$/, "").trim();
}

/**
 * Split a markdown file into its YAML frontmatter fields and its body.
 *
 * This is a small reader for skill-style frontmatter, not a full YAML parser.
 * It handles one level of `key: value` pairs, quoted values, trailing
 * comments, and the block scalars `>`, `>-`, `|` and `|-`. Content without a
 * frontmatter block returns empty `meta` and the content unchanged as `body`.
 */
export function parseFrontmatter(raw: string): { meta: Frontmatter; body: string } {
  const match = raw.match(/^---\r?\n([\s\S]*?)\r?\n---\r?\n?([\s\S]*)$/);
  if (!match) return { meta: {}, body: raw };

  const meta: Frontmatter = {};
  const lines = match[1]!.split(/\r?\n/);
  let i = 0;
  while (i < lines.length) {
    const line = lines[i]!;
    const colonIdx = line.indexOf(":");
    if (colonIdx === -1) { i++; continue; }

    const key = line.slice(0, colonIdx).trim();
    const rest = line.slice(colonIdx + 1).trim();

    if (!key) { i++; continue; }

    // YAML block scalar: `key: >`, `key: >-`, `key: |`, `key: |-`
    if (rest === ">" || rest === ">-" || rest === "|" || rest === "|-") {
      i++;
      const blockLines: string[] = [];
      while (i < lines.length && (lines[i]!.startsWith(" ") || lines[i]!.startsWith("\t"))) {
        blockLines.push(lines[i]!.trim());
        i++;
      }
      // `>` folds lines into one with spaces; `|` keeps the newlines.
      meta[key] = blockLines.join(rest.startsWith("|") ? "\n" : " ");
    } else {
      meta[key] = parseInlineValue(rest);
      i++;
    }
  }

  return { meta, body: match[2]!.trimStart() };
}

/**
 * Write a string as a YAML double-quoted scalar, quotes included.
 * Backslashes, quotes and line breaks are escaped, so parseFrontmatter reads
 * back exactly the same text and the result is always valid YAML.
 */
export function quoteYamlString(value: string): string {
  const escaped = escapeYamlDoubleQuoted(value)
    .replace(/\r/g, "\\r")
    .replace(/\n/g, "\\n");
  return `"${escaped}"`;
}

/** Build a skill's frontmatter block from its machine name and description. */
export function buildFrontmatter(name: string, description: string): string {
  return `---\nname: ${name}\ndescription: ${quoteYamlString(description)}\n---\n`;
}
