import { useCallback } from "react";
import { parseNothing, type LocalBranch, type RemoteBranch } from "./gitTypes";
import { useGitWrite } from "./useGitWrite";
import { localNameFor } from "./writeLogic";

/** What happens to uncommitted changes on a switch: they move to the branch, or a stash saves them. */
export type SwitchChoice = "bring" | "stash";

/** A branch to put in the working tree: a local one to switch to, or a remote one to check out as a local branch. */
export type SwitchTarget = { kind: "local"; branch: LocalBranch } | { kind: "remote"; branch: RemoteBranch };

/** The local branch the working tree is on after a switch to `target`. */
export function switchTargetName(target: SwitchTarget): string {
  return target.kind === "local" ? target.branch.name : localNameFor(target.branch);
}

/**
 * Why `target` cannot be switched to here, or null when it can.
 *
 * @param localNames the names of the repository's local branches
 */
export function switchBlock(target: SwitchTarget, localNames: ReadonlySet<string>): string | null {
  if (target.kind === "local") {
    return target.branch.worktree === null ? null : `${target.branch.name} is checked out in another worktree, so it cannot be switched to here.`;
  }
  const local = localNameFor(target.branch);
  return localNames.has(local) ? `A local branch named ${local} exists. Switch to it instead.` : null;
}

/**
 * Returns a function that switches the working tree to a branch. It resolves
 * to whether git did it; a failure shows in the Git area's error line. The
 * caller asks about uncommitted changes first.
 */
export function useSwitchBranch(): (target: SwitchTarget, changes: SwitchChoice) => Promise<boolean> {
  const { run } = useGitWrite();
  return useCallback(
    async (target, changes) => {
      const { name, fullRef } = target.branch;
      const result =
        target.kind === "local"
          ? await run(`Switching to ${name}`, "git_switch_branch", { name, changes }, parseNothing)
          : await run(`Checking out ${name}`, "git_checkout_remote", { remoteRef: fullRef, local: switchTargetName(target), changes }, parseNothing);
      return result.ok;
    },
    [run],
  );
}
