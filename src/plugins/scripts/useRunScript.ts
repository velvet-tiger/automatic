import { useCallback, useRef } from "react";
import type { TerminalState } from "../../components/terminal/TerminalContext";
import { checkProjectScriptFolder, scriptKey, type ScriptEntry } from "./types";

/** How long after a script starts another press on its Run does nothing, in milliseconds. */
export const RUN_AGAIN_DELAY_MS = 500;

/** What a press on Run did. An ignored press must leave an error on screen alone. */
export type RunResult = "started" | "ignored" | { problem: string };

/**
 * Runs one of `project`'s scripts in a terminal tab. A second press while it
 * starts, or right after, is ignored, so a double click on `make deploy`
 * deploys once.
 *
 * `folder` is where the scripts were read: a session's worktree, or null for
 * the project folder. A script in a subfolder is checked again first, since
 * the folder may have become a link out of the project.
 */
export function useRunScript(project: string, folder: string | null, runScript: TerminalState["runScript"] | null) {
  const held = useRef(new Set<string>());
  return useCallback(
    async (script: ScriptEntry): Promise<RunResult> => {
      const key = scriptKey(script);
      if (runScript === null || held.current.has(key)) return "ignored";
      held.current.add(key);
      try {
        if (script.subdirectory !== "") await checkProjectScriptFolder(project, folder, script.subdirectory);
        const problem = await runScript({ folder: script.folder, command: script.command });
        return problem === null ? "started" : { problem };
      } catch (e: unknown) {
        return { problem: String(e) };
      } finally {
        setTimeout(() => held.current.delete(key), RUN_AGAIN_DELAY_MS);
      }
    },
    [project, folder, runScript],
  );
}
