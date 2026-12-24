import { uiText } from "../../../../../lib/i18n";
// The project's "Merge into" setting: the branch agent sessions start from
// and merge back into. Saved in `.automatic.json` as `merge_branch`, so
// everyone on the repository uses the same branch.

import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { GitMerge } from "lucide-react";
import { FooterSelect, type FooterSelectOption } from "../../../../../components/FooterSelect";
import { parseBranches } from "../../git/gitTypes";

/** The picker's value for "Detect automatically". No branch has an empty name. */
const DETECT = "";

/** The picker's accessible name. */
export const MERGE_BRANCH_PICKER = "Merge into";

interface MergeBranchCardProps {
  /** local_key of the open project. */
  projectKey: string;
  /** The project's setting. `undefined` detects the branch. */
  value: string | undefined;
  disabled?: boolean;
  onChange: (value: string | undefined) => void;
}

/** What the branch list read found. */
type BranchList =
  | { kind: "loading" }
  | { kind: "names"; names: string[] }
  | { kind: "no-repository" }
  | { kind: "error"; message: string };

/**
 * The choices: "Detect automatically", then each local branch. A saved
 * branch the repository no longer has is listed too, so the picker can
 * show it.
 */
export function mergeBranchOptions(names: readonly string[], value: string | undefined): FooterSelectOption<string>[] {
  const options: FooterSelectOption<string>[] = [{ value: DETECT, label: uiText("Detect automatically") }];
  for (const name of names) options.push({ value: name, label: name });
  if (value !== undefined && !names.includes(value)) options.push({ value, label: uiText("{0} (missing)", value) });
  return options;
}

/** The "Merge into" card in the project's Settings tab. */
export function MergeBranchCard({ projectKey, value, disabled = false, onChange }: MergeBranchCardProps) {
  const [branches, setBranches] = useState<BranchList>({ kind: "loading" });

  useEffect(() => {
    let cancelled = false;
    const load = async () => {
      try {
        const reply = parseBranches(await invoke<unknown>("git_branches", { project: projectKey }));
        if (cancelled) return;
        setBranches(reply === null ? { kind: "no-repository" } : { kind: "names", names: reply.local.map((b) => b.name) });
      } catch (e: unknown) {
        if (!cancelled) setBranches({ kind: "error", message: String(e) });
      }
    };
    void load();
    return () => {
      cancelled = true;
    };
  }, [projectKey]);

  // A folder that is not a git repository has no sessions to merge, unless
  // the committed setting already names a branch.
  if (branches.kind === "no-repository" && value === undefined) return null;

  const names = branches.kind === "names" ? branches.names : [];
  const missing = branches.kind === "names" && value !== undefined && !names.includes(value);

  return (
    <div className="bg-bg-input border border-border-strong/40 rounded-lg overflow-hidden">
      <div className="px-4 py-3 flex items-center justify-between gap-4">
        <div className="min-w-0">
          <div className="flex items-center gap-1.5 text-[13px] font-medium text-text-base">
            <GitMerge size={12} className="text-text-muted" />
            {uiText("Merge into")}
          </div>
          <div className="text-[11px] text-text-muted mt-0.5 leading-relaxed">
            {uiText("Sessions start from this branch and merge back into it. Detect automatically uses the branch the project folder was on when the session started. Saved in")}{" "}
            <code className="bg-bg-sidebar px-1 rounded text-[10px]">.automatic.json</code>.
          </div>
        </div>
        <div className="flex-shrink-0 rounded border border-border-strong/30 bg-bg-sidebar text-[12px] text-text-base">
          <FooterSelect<string>
            label={MERGE_BRANCH_PICKER}
            value={value ?? DETECT}
            options={mergeBranchOptions(names, value)}
            disabled={disabled || branches.kind === "loading"}
            align="end"
            onChange={(choice) => onChange(choice === DETECT ? undefined : choice)}
          />
        </div>
      </div>
      {missing && (
        <p className="px-4 pb-3 text-[11px] text-danger">
          {uiText("This repository has no branch named")} {value}{uiText(". Sessions cannot start in a new worktree or merge until you create the branch or choose another one.")}
        </p>
      )}
      {branches.kind === "error" && (
        <p className="px-4 pb-3 text-[11px] text-danger">{uiText("Automatic could not list the branches.")} {branches.message}</p>
      )}
    </div>
  );
}
