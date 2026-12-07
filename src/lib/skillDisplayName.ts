/**
 * Read a skill's human name from the `name:` field of its YAML frontmatter.
 *
 * Returns undefined when the content has no frontmatter, no `name` field,
 * or the name is the same as the machine name, so callers show the machine
 * name once instead of twice.
 */
export function skillDisplayName(content: string, machineName: string): string | undefined {
  const frontmatter = content.match(/^---\r?\n([\s\S]*?)\r?\n---(?:\r?\n|$)/)?.[1];
  if (frontmatter === undefined) return undefined;

  const line = frontmatter.split(/\r?\n/).find((l) => /^name\s*:/.test(l));
  if (line === undefined) return undefined;

  const value = line.slice(line.indexOf(":") + 1).trim().replace(/^(["'])(.*)\1$/, "$2").trim();
  if (!value || value === machineName) return undefined;
  return value;
}
