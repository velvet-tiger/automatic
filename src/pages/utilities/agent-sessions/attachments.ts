/** A file the user attached to the message they are writing. */
export interface ComposerAttachment {
  /** The absolute path of the original file. */
  path: string;
  /** The file name shown on its chip. */
  name: string;
}

/** The last part of a path, on macOS, Linux or Windows. */
export function fileName(path: string): string {
  const parts = path.split(/[\\/]/).filter((p) => p !== "");
  return parts[parts.length - 1] ?? path;
}

/** `current` with each of `paths` added once, in order. */
export function addAttachments(current: ComposerAttachment[], paths: string[]): ComposerAttachment[] {
  const seen = new Set(current.map((a) => a.path));
  const added: ComposerAttachment[] = [];
  for (const path of paths) {
    if (seen.has(path)) continue;
    seen.add(path);
    added.push({ path, name: fileName(path) });
  }
  return added.length === 0 ? current : [...current, ...added];
}
