// A local branch's "More" menu and the forms it opens, shared by the Branches
// tab and the History tab's branch panel, so both offer the same actions.

import { parseDeleteOutcome, parseNothing, parseRemotes, type DeleteOutcome, type IntegrateAction, type LocalBranch } from "./gitTypes";
import { usePushFlow } from "./NetworkActions";
import { IntegratePanel } from "./OperationViews";
import { readValue, useGitRead } from "./useGitRead";
import { useGitWrite } from "./useGitWrite";
import { pushBlockText } from "./writeLogic";
import { ConfirmPanel, NameForm, RowMenu, useCopy, type MenuItem } from "./writeParts";

/** A remote's name, and why Automatic refuses to push to it (null when it may). */
export interface RemoteChoice {
  name: string;
  blocked: string | null;
}

/** The repository's remotes, read with the caller. Empty until read. */
export function useRemoteNames(projectKey: string, tick: number): RemoteChoice[] {
  const read = useGitRead("git_remotes", { project: projectKey }, parseRemotes, projectKey, tick);
  return (readValue(read) ?? []).map((r) => ({ name: r.name, blocked: pushBlockText(r.pushBlock) }));
}

/** A form or question that a branch's menu opens. */
export type BranchForm = { kind: "rename" } | { kind: "delete" } | { kind: "integrate"; action: IntegrateAction };

/** Returns a function that deletes a branch. It resolves to git's answer, or null when the delete failed. */
function useDeleteBranch(): (name: string, force: boolean) => Promise<DeleteOutcome | null> {
  const { run } = useGitWrite();
  return async (name, force) => {
    const result = await run(`Deleting ${name}`, "git_delete_branch", { name, force }, parseDeleteOutcome);
    return result.ok ? result.value : null;
  };
}

/**
 * The "More" menu of a local branch.
 *
 * @param current the branch the working tree is on, or null on a detached HEAD
 * @param openSession opens the session that works on the branch; the menu offers it only when given
 * @param onPick runs before any item's own action
 * @param onSwitch asks for a switch to the branch
 * @param onForm opens one of the branch's forms, which {@link BranchFormView} draws
 * @param onDeleted runs after a merged branch was deleted from the menu itself
 */
export function BranchMenu({
  branch,
  current,
  remotes,
  openSession = null,
  onPick,
  onSwitch,
  onForm,
  onDeleted,
}: {
  branch: LocalBranch;
  current: string | null;
  remotes: RemoteChoice[];
  openSession?: (() => void) | null;
  onPick?: () => void;
  onSwitch: () => void;
  onForm: (form: BranchForm) => void;
  onDeleted: () => void;
}) {
  const flow = usePushFlow();
  const { copied, copy } = useCopy();
  const deleteBranch = useDeleteBranch();
  const elsewhere = branch.worktree !== null;

  const askDelete = async () => {
    if (!branch.merged) {
      onForm({ kind: "delete" });
      return;
    }
    // The engine checks merged the way git does; only then is forcing offered.
    const outcome = await deleteBranch(branch.name, false);
    if (outcome === "notMerged") onForm({ kind: "delete" });
    else if (outcome === "deleted") onDeleted();
  };

  // Merge and rebase need a current branch, and a rebase switches to the
  // branch it rebases, so one checked out elsewhere cannot be rebased.
  const integrate: MenuItem[] =
    branch.current || current === null
      ? []
      : [
          { label: `Merge into ${current}`, onSelect: () => onForm({ kind: "integrate", action: "merge" }), write: true },
          {
            label: `Rebase onto ${current} (switches to ${branch.name})`,
            onSelect: () => onForm({ kind: "integrate", action: "rebase" }),
            write: true,
            disabledReason: elsewhere ? `${branch.name} is checked out in another worktree, so it cannot be rebased here.` : undefined,
          },
        ];
  const items: MenuItem[] = [
    ...(openSession !== null ? [{ label: "Open session", onSelect: openSession }] : []),
    ...(!branch.current && !elsewhere ? [{ label: "Switch to this branch", onSelect: onSwitch, write: true }] : []),
    ...integrate,
    ...remotes.map(({ name: remote, blocked }) => ({
      label: `Push and track ${remote}`,
      onSelect: () => flow.push({ branch: branch.name, remote, track: true, label: `Pushing ${branch.name} to ${remote}` }),
      write: true,
      disabledReason: blocked ?? undefined,
    })),
    ...(!elsewhere ? [{ label: "Rename…", onSelect: () => onForm({ kind: "rename" }), write: true }] : []),
    { label: copied === branch.name ? "Copied" : "Copy name", onSelect: () => copy(branch.name) },
    ...(!branch.current && !elsewhere ? [{ label: branch.merged ? "Delete" : "Delete…", onSelect: () => void askDelete(), write: true, danger: true }] : []),
  ];
  const picked = items.map((item) => ({
    ...item,
    onSelect: () => {
      onPick?.();
      item.onSelect();
    },
  }));
  return <RowMenu label={`More for ${branch.name}`} items={picked} />;
}

/**
 * The form or question that {@link BranchMenu} asked for: the merge or
 * rebase preview, the new name, or the warning before an unmerged branch
 * is deleted.
 *
 * @param onClose runs when the user cancels, and after a merge or rebase
 * @param onRenamed runs after the rename, with the new name
 * @param onDeleted runs after the delete
 */
export function BranchFormView({
  projectKey,
  branch,
  form,
  onClose,
  onRenamed,
  onDeleted,
}: {
  projectKey: string;
  branch: LocalBranch;
  form: BranchForm;
  onClose: () => void;
  onRenamed: (to: string) => void;
  onDeleted: () => void;
}) {
  const write = useGitWrite();
  const deleteBranch = useDeleteBranch();
  if (form.kind === "integrate") return <IntegratePanel projectKey={projectKey} action={form.action} branch={branch.name} onDone={onClose} />;
  if (form.kind === "rename") {
    return (
      <NameForm
        label={`Rename ${branch.name}`}
        submit="Rename"
        initial={branch.name}
        onCancel={onClose}
        onSubmit={(to) =>
          void write.run(`Renaming ${branch.name}`, "git_rename_branch", { from: branch.name, to }, parseNothing).then((r) => {
            if (r.ok) onRenamed(to);
          })
        }
      />
    );
  }
  const remove = async () => {
    if ((await deleteBranch(branch.name, true)) === "deleted") onDeleted();
  };
  return (
    <ConfirmPanel label={`Delete ${branch.name}`} confirm="Delete anyway" onConfirm={() => void remove()} onCancel={onClose}>
      <p className="text-text-base">
        <span className="font-mono">{branch.name}</span> has commits that are not merged. Deleting it loses them unless another branch has them.
      </p>
    </ConfirmPanel>
  );
}
