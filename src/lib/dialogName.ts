/** The most characters of a name a native dialog shows. */
const MAX_LENGTH = 80;

/**
 * `name`, made safe to put in a native dialog. Names can come from committed
 * files, and a dialog shows text as it is. Line breaks and direction
 * characters could add a false sentence to the question, so each run of
 * control, format and separator characters becomes one space.
 */
export function dialogName(name: string): string {
  const clean = name.replace(/[\p{Cc}\p{Cf}\p{Z}]+/gu, " ").trim();
  const characters = [...clean];
  if (characters.length === 0) return "(no name)";
  if (characters.length <= MAX_LENGTH) return clean;
  return `${characters.slice(0, MAX_LENGTH - 1).join("").trimEnd()}…`;
}
