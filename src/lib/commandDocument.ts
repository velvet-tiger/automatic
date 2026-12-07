import { parseFrontmatter, quoteYamlString } from "./frontmatter";

/** Parse command markdown into its frontmatter description and body. */
export function parseCommandContent(raw: string): { description: string; body: string } {
  const { meta, body } = parseFrontmatter(raw);
  return { description: meta.description ?? "", body };
}

/**
 * Rebuild command markdown from a description and body. The description is
 * always double-quoted, so any text reads back unchanged.
 */
export function buildCommandContent(description: string, body: string): string {
  return `---\ndescription: ${quoteYamlString(description)}\n---\n\n${body}`;
}
