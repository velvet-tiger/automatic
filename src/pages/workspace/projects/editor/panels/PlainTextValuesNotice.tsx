import { useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ChevronDown, ChevronRight } from "lucide-react";
import type { PlainTextFile, ProjectProblem, ValuesRemoval } from "../../types";
import { removalNeedsAction } from "../../notices";
import { renderInlineCode } from "./inlineCode";
import { NOTICE_PRIMARY_BUTTON, NOTICE_SECONDARY_BUTTON, NoticeRow } from "./NoticeRow";

/** "2 in this project, 6 in worktrees", or only the part that has files. */
export function filePlaces(files: PlainTextFile[]): string {
  const worktree = files.filter((file) => file.in_worktree).length;
  const own = files.length - worktree;
  return [own > 0 && `${own} in this project`, worktree > 0 && `${worktree} in worktrees`].filter(Boolean).join(", ");
}

interface PlainTextValuesNoticeProps {
  problem: ProjectProblem;
  /** local_key of the open project. */
  selectedKey: string;
  /** Read-only or archived, so Automatic may not change its files. */
  readOnly: boolean;
  syncing: boolean;
  onRemoved: (projectKey: string, removal: ValuesRemoval) => Promise<void>;
}

/** Agent config files hold MCP server values. Offers to remove them all. */
export function PlainTextValuesNotice({ problem, selectedKey, readOnly, syncing, onRemoved }: PlainTextValuesNoticeProps) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [showFiles, setShowFiles] = useState(false);
  const files = problem.files ?? [];

  const remove = async () => {
    setBusy(true);
    setError(null);
    try {
      const removal = await invoke<ValuesRemoval>("remove_plain_text_mcp_values", { name: selectedKey });
      await onRemoved(selectedKey, removal);
    } catch (err) {
      setError(`Could not remove the values: ${err}`);
    } finally {
      setBusy(false);
    }
  };

  const Chevron = showFiles ? ChevronDown : ChevronRight;
  return (
    <NoticeRow
      severity="problem"
      title={problem.title}
      actions={
        !readOnly && (
          <button onClick={() => void remove()} disabled={busy || syncing} className={NOTICE_PRIMARY_BUTTON}>
            {busy ? "Removing…" : "Remove values"}
          </button>
        )
      }
    >
      <div>{renderInlineCode(problem.description)}</div>
      {readOnly ? (
        <ul className="mt-1 space-y-0.5 list-disc pl-4">
          {(problem.solution ?? []).map((step) => (
            <li key={step}>{renderInlineCode(step)}</li>
          ))}
        </ul>
      ) : (
        <div className="mt-1">
          Remove values deletes these servers from the files of agents this project does not use, so they stop working
          there. Agents it does use keep them, because Automatic adds the values when they start the server. If a file
          was ever committed or shared, replace its keys too.
        </div>
      )}
      {files.length > 0 && (
        <button
          type="button"
          onClick={() => setShowFiles(!showFiles)}
          aria-expanded={showFiles}
          className="mt-1.5 flex items-center gap-1 hover:text-text-base transition-colors"
        >
          <Chevron size={12} aria-hidden="true" />
          {showFiles ? "Hide files" : "Show files"} ({filePlaces(files)})
        </button>
      )}
      {showFiles && (
        <ul className="mt-0.5 space-y-0.5 list-disc pl-4">
          {files.map((file) => (
            <li key={file.path} className="break-all">
              {renderInlineCode(`\`${file.path}\``)}: {file.servers.join(", ")}
            </li>
          ))}
        </ul>
      )}
      {error && (
        <p role="alert" className="mt-1 text-danger">
          {error}
        </p>
      )}
    </NoticeRow>
  );
}

/** The heading for what a removal did. */
export function removalTitle({ cleaned, failed }: ValuesRemoval): string {
  const files = (count: number) => `${count} file${count === 1 ? "" : "s"}`;
  if (failed.length === 0) {
    return cleaned.length === 0 ? "No MCP values were left to remove" : `Removed MCP values from ${files(cleaned.length)}`;
  }
  const left = `${files(failed.length)} still ${failed.length === 1 ? "holds" : "hold"} MCP values`;
  return cleaned.length === 0 ? left : `Removed MCP values from ${files(cleaned.length)}. ${left}`;
}

/** What a removal did, shown until the user dismisses it. */
export function ValuesRemovalNotice({ removal, onDismiss }: { removal: ValuesRemoval; onDismiss: () => void }) {
  const { to_commit, commit_unknown, failed, problems } = removal;
  return (
    <NoticeRow
      severity={removalNeedsAction(removal) ? "warning" : "notice"}
      title={removalTitle(removal)}
      actions={
        <button onClick={onDismiss} className={NOTICE_SECONDARY_BUTTON}>
          Dismiss
        </button>
      }
    >
      {failed.length > 0 && (
        <FileList label="Remove the values from these files yourself:">
          {failed.map((file) => (
            <li key={file.path} className="break-all">
              {renderInlineCode(`\`${file.path}\``)}: {renderInlineCode(file.reason)}
            </li>
          ))}
        </FileList>
      )}
      {to_commit.length > 0 && (
        <FileList label="Git tracks these files. Review and commit the change:">
          {to_commit.map((path) => (
            <li key={path} className="break-all">
              {renderInlineCode(`\`${path}\``)}
            </li>
          ))}
        </FileList>
      )}
      {commit_unknown.length > 0 && (
        <FileList label="Automatic could not ask git about these folders. Check whether the changed files need a commit:">
          {commit_unknown.map((path) => (
            <li key={path} className="break-all">
              {renderInlineCode(`\`${path}\``)}
            </li>
          ))}
        </FileList>
      )}
      {problems.map((problem) => (
        <div key={problem} className="mt-1">
          {problem}
        </div>
      ))}
      <div className="mt-1">
        If a file was ever committed or shared, replace the keys it held. Removing them from the file does not cancel them.
      </div>
    </NoticeRow>
  );
}

function FileList({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="mt-1">
      <div className="font-semibold text-text-base">{label}</div>
      <ul className="mt-0.5 space-y-0.5 list-disc pl-4">{children}</ul>
    </div>
  );
}
