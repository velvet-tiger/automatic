import { parseFrontmatter } from "./frontmatter";

/**
 * Read a skill's human name from the `name` field of its YAML frontmatter.
 *
 * Returns undefined when the content has no frontmatter, no `name` field,
 * or the name is the same as the machine name, so callers show the machine
 * name once instead of twice.
 */
export function skillDisplayName(content: string, machineName: string): string | undefined {
  const value = parseFrontmatter(content).meta.name?.trim();
  if (!value || value === machineName) return undefined;
  return value;
}
