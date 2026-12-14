// File references in agent replies, such as `src/App.tsx:42` or a link to
// `src/App.tsx#L42-L50`. MarkdownPreview shows each one as a file chip.

/** A reference to a file, with an optional line or line range. */
export interface FileReference {
  /** The path as written, without its line suffix. */
  path: string;
  /** The last segment of `path`. */
  name: string;
  /** The first line, counted from 1. */
  line?: number;
  /** The last line of a range. Only set when it is after `line`. */
  endLine?: number;
}

// `#L42`, `#L42-L50` or `#L42-50`, as GitHub and agents write them.
const HASH_LINES = /#L(\d+)(?:-L?(\d+))?$/;
// `:42`, `:42:7` or `:42-50`. The column is ignored.
const COLON_LINES = /:(\d+)(?:-(\d+))?(?::\d+)?$/;
// A Windows drive prefix such as `C:\` or `C:/`. Any other colon is a scheme.
const DRIVE_PREFIX = /^[a-zA-Z]:[\\/]/;
// Characters that do not appear in the paths agents write, but do appear in
// code such as `foo.bar()` or `map<K, V>`.
const NOT_IN_PATH = /[\s()[\]{}<>"'`,;|*?!=$&^%]/;

/**
 * Parse `text` as a file reference, or return null when it is not one.
 *
 * Accepts `path`, `path:42`, `path:42:7` (the column is ignored), `path:42-50`,
 * `path#L42` and `path#L42-L50`. Rejects empty text, whitespace, URL schemes
 * (`http:`, `mailto:`, `file:`, `javascript:` and others), `//host` links,
 * and names `isKnownFileName` does not recognise, which rules out version
 * strings (`1.2.0`), abbreviations (`e.g.`) and code (`obj.method`).
 * Extensions made only of digits are rejected for the same reason.
 *
 * `isKnownFileName` receives the last path segment. Pure.
 */
export function parseFileRef(text: string, isKnownFileName: (name: string) => boolean): FileReference | null {
  if (text === "" || NOT_IN_PATH.test(text)) return null;

  let path = text;
  let line: number | undefined;
  let endLine: number | undefined;
  const lines = HASH_LINES.exec(text) ?? COLON_LINES.exec(text);
  if (lines) {
    path = text.slice(0, lines.index);
    line = Number(lines[1]);
    endLine = lines[2] === undefined ? undefined : Number(lines[2]);
    if (line < 1 || (endLine !== undefined && endLine < line)) return null;
    if (endLine === line) endLine = undefined;
  }

  if (path === "" || path.startsWith("//") || path.includes("#")) return null;
  const withoutDrive = DRIVE_PREFIX.test(path) ? path.slice(2) : path;
  if (withoutDrive.includes(":")) return null;

  const segments = path.split(/[\\/]/);
  const name = segments[segments.length - 1] ?? "";
  if (name === "" || name.endsWith(".")) return null;
  const extension = name.includes(".") ? name.slice(name.lastIndexOf(".") + 1) : "";
  if (/^\d+$/.test(extension)) return null;
  if (!isKnownFileName(name)) return null;

  return {
    path,
    name,
    ...(line === undefined ? {} : { line }),
    ...(endLine === undefined ? {} : { endLine }),
  };
}

/**
 * Parse a markdown link target as a file reference, or return null.
 *
 * Markdown percent-encodes link targets, so the target is decoded first. A
 * target that does not decode is not a file reference. Otherwise the rules
 * of `parseFileRef` apply.
 */
export function parseFileLinkTarget(
  href: string,
  isKnownFileName: (name: string) => boolean,
): FileReference | null {
  let decoded: string;
  try {
    decoded = decodeURIComponent(href);
  } catch (e) {
    // A malformed escape such as `%E0%A4%A` means the target is not a path.
    if (e instanceof URIError) return null;
    throw e;
  }
  return parseFileRef(decoded, isKnownFileName);
}

/** The chip label's line part: `L42`, `L42-50`, or null without a line. */
export function lineLabel(ref: FileReference): string | null {
  if (ref.line === undefined) return null;
  return ref.endLine === undefined ? `L${ref.line}` : `L${ref.line}-${ref.endLine}`;
}
