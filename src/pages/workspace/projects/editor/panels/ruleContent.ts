import { invoke } from "@tauri-apps/api/core";

/**
 * Pulls the markdown body out of the string `read_rule` returns. The command
 * returns the stored rule as a JSON string of `{ name, content }`, not the
 * body itself. Throws when the value is not that shape, so callers can show
 * or record the error instead of treating the JSON wrapper as the body.
 */
export function parseRuleContent(raw: string): string {
  const parsed: unknown = JSON.parse(raw);
  if (
    typeof parsed !== "object" || parsed === null ||
    typeof (parsed as { content?: unknown }).content !== "string"
  ) {
    throw new Error("The rule file has no content field.");
  }
  return (parsed as { content: string }).content;
}

/** Reads a library rule's markdown body. Throws when the read or parse fails. */
export async function readRuleContent(ruleId: string): Promise<string> {
  const raw: string = await invoke("read_rule", { machineName: ruleId });
  return parseRuleContent(raw);
}
