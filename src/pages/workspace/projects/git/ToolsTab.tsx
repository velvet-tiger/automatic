import { useState, type ReactNode } from "react";
import { parseCleanPreview, parseCount, parseGitignore, parseNothing, parseUndoPreview, type GitignoreView, type UndoPreview } from "./gitTypes";
import type { GitLinks } from "./links";
import { isoAgo } from "./logic";
import { Box, EmptyLine, ErrorLine, LoadingLine } from "./parts";
import { readValue, useGitRead } from "./useGitRead";
import { useGitWrite } from "./useGitWrite";
import { ActionButton, ConfirmPanel, RowMenu } from "./writeParts";
import { AGENT_ASK_TITLE, agentPrompt, type AgentAsk } from "./writeLogic";

type ToolPanel = "undo" | "clean" | "ignore" | null;

const PLAIN_BUTTON = "h-6 px-2 rounded-md border border-border-strong/50 text-[11px] text-text-base hover:bg-surface-hover";

/** "1 file" or "3 files". */
function filesText(n: number): string {
  return n === 1 ? "1 file" : `${n} files`;
}

function ToolRow({ title, sub, children }: { title: string; sub: ReactNode; children: ReactNode }) {
  return (
    <div className="flex items-center gap-3 px-3 py-2 border-b border-border-strong/40 last:border-b-0 text-[12px]">
      <span className="min-w-0 flex-1">
        <b className="font-medium text-text-base">{title}</b>
        <span className="block text-[11px] text-text-muted">{sub}</span>
      </span>
      {children}
    </div>
  );
}

/**
 * The Tools tab: undo the last action the Git area made, remove untracked
 * files after a preview, edit `.gitignore` with Automatic's block locked,
 * prune remote branches, and ask an agent while agent sessions are on.
 */
export default function ToolsTab({ projectKey, tick, links }: { projectKey: string; tick: number; links: GitLinks }) {
  const write = useGitWrite();
  const [panel, setPanel] = useState<ToolPanel>(null);
  const undoRead = useGitRead("git_undo_preview", { project: projectKey }, parseUndoPreview, projectKey, tick);
  const undo = readValue(undoRead);
  const toggle = (next: Exclude<ToolPanel, null>) => setPanel(panel === next ? null : next);
  const prune = () =>
    void write.run("Pruning remote branches", "git_fetch", { remote: null }, parseNothing).then((r) => {
      if (r.ok) write.setNotice("Fetched every remote and removed the local copies of branches deleted there.");
    });
  const askAgent = links.askAgent;
  const ask = (what: AgentAsk) => {
    if (askAgent === undefined) return;
    askAgent({ title: AGENT_ASK_TITLE[what], prompt: agentPrompt(what, null), edits: false })
      .then((note) => note !== null && write.setNotice(note, "warn"))
      .catch((e: unknown) => write.setNotice(`Could not start an agent session: ${e instanceof Error ? e.message : String(e)}`, "warn"));
  };
  return (
    <div className="overflow-y-auto custom-scrollbar h-full pr-1 max-w-3xl">
      <Box>
        <ToolRow
          title="Undo last action"
          sub={
            undoRead.status === "failed" ? (
              `Could not read the last action: ${undoRead.error}`
            ) : undo === null ? (
              "Nothing to undo. Undo covers actions made in the Git area, never a push."
            ) : (
              `${undo.summary}, ${isoAgo(undo.at, Date.now())}`
            )
          }
        >
          <ActionButton onClick={() => toggle("undo")} disabled={undo === null}>
            Undo…
          </ActionButton>
        </ToolRow>
        {panel === "undo" && undo !== null && <UndoPanel preview={undo} onDone={() => setPanel(null)} />}
        <ToolRow title="Remove untracked files" sub="Shows the list of files first. Ignored files and other repositories are kept.">
          <ActionButton onClick={() => toggle("clean")}>Preview…</ActionButton>
        </ToolRow>
        {panel === "clean" && <CleanPanel projectKey={projectKey} onDone={() => setPanel(null)} />}
        <ToolRow title="Ignored files" sub="Edit .gitignore. The block Automatic manages is shown but locked.">
          <ActionButton onClick={() => toggle("ignore")}>Edit</ActionButton>
        </ToolRow>
        {panel === "ignore" && <GitignorePanel projectKey={projectKey} onDone={() => setPanel(null)} />}
        <ToolRow title="Prune remote branches" sub="Fetches every remote and removes local copies of branches deleted there.">
          <ActionButton onClick={prune}>Prune</ActionButton>
        </ToolRow>
        {askAgent !== undefined && (
          <ToolRow title="Ask an agent" sub="Start a session to review your changes or explain the history. It does not change files.">
            <RowMenu
              label="Ask an agent"
              text="Start…"
              items={[
                { label: "Review my changes", onSelect: () => ask("review") },
                { label: "Explain the history", onSelect: () => ask("history") },
              ]}
            />
          </ToolRow>
        )}
      </Box>
    </div>
  );
}

/** Exactly what Undo will do, or why it cannot, before the user confirms. */
function UndoPanel({ preview, onDone }: { preview: UndoPreview; onDone: () => void }) {
  const write = useGitWrite();
  const run = () =>
    void write.run(`Undoing ${preview.summary}`, "git_undo", { at: preview.at }, parseNothing).then((r) => {
      if (!r.ok) return;
      write.setNotice(`Undid ${preview.summary}.`);
      onDone();
    });
  if (preview.refused !== null) {
    return (
      <div role="alertdialog" aria-label="Undo last action" className="m-2 space-y-2 rounded-md border border-border-strong/40 bg-bg-sidebar p-3 text-[12px]">
        <p className="text-text-base">{preview.refused}</p>
        <div className="flex justify-end">
          <button type="button" onClick={onDone} className={PLAIN_BUTTON}>
            Close
          </button>
        </div>
      </div>
    );
  }
  return (
    <ConfirmPanel label="Undo last action" confirm="Undo" tone="primary" onConfirm={run} onCancel={onDone}>
      <p className="text-text-base">Undo {preview.summary}? This will:</p>
      <ul aria-label="What undo will do" className="list-disc pl-5 text-text-base">
        {preview.steps.map((step) => (
          <li key={step}>{step}</li>
        ))}
      </ul>
      {preview.onRemote.length > 0 && (
        <p className="text-[11px] text-warning">
          {preview.onRemote.join(", ")} already {preview.onRemote.length === 1 ? "has" : "have"} this commit. Undo changes only this computer.
        </p>
      )}
      <p className="text-[11px] text-text-muted">Undo never changes a push. Anything you pushed stays on the remote.</p>
    </ConfirmPanel>
  );
}

/** The untracked files a clean would delete, then a confirmation that deletes exactly those. */
function CleanPanel({ projectKey, onDone }: { projectKey: string; onDone: () => void }) {
  const write = useGitWrite();
  const read = useGitRead("git_clean_preview", { project: projectKey }, parseCleanPreview, projectKey);
  if (read.status === "loading") return <LoadingLine>Listing untracked files</LoadingLine>;
  if (read.status === "failed") return <ErrorLine>Could not list the untracked files: {read.error}</ErrorLine>;
  const preview = read.value;
  if (preview === null) return null;
  const nested =
    preview.nested.length > 0 ? (
      <p className="text-[11px] text-text-muted">Kept, because each holds another repository: {preview.nested.join(", ")}</p>
    ) : null;
  if (preview.files.length === 0) {
    return (
      <div className="m-2 text-[12px]">
        <EmptyLine>There are no untracked files to remove.</EmptyLine>
        {nested}
      </div>
    );
  }
  if (preview.tooMany) {
    return <p className="m-2 text-[12px] text-warning">There are more than 2,000 untracked files. Remove them in the Terminal.</p>;
  }
  const run = () =>
    void write.run(`Removing ${filesText(preview.files.length)}`, "git_clean", { files: preview.files }, parseCount).then((r) => {
      if (!r.ok) return;
      write.setNotice(`Removed ${filesText(r.value)}.`);
      onDone();
    });
  return (
    <ConfirmPanel label="Remove untracked files" confirm={`Delete ${filesText(preview.files.length)}`} onConfirm={run} onCancel={onDone}>
      <p className="text-text-base">These files are not in git. Deleting them cannot be undone.</p>
      <ul aria-label="Files that will be deleted" className="max-h-48 overflow-y-auto custom-scrollbar rounded bg-danger/10 px-2 py-1 font-mono text-[11px] text-text-base">
        {preview.files.map((path) => (
          <li key={path}>{path}</li>
        ))}
      </ul>
      {nested}
      <p className="text-[11px] text-text-muted">Ignored files and empty folders stay. If the list changes before you confirm, nothing is deleted.</p>
    </ConfirmPanel>
  );
}

/** The `.gitignore` editor: the user's text before and after Automatic's block, which shows locked. */
function GitignorePanel({ projectKey, onDone }: { projectKey: string; onDone: () => void }) {
  const read = useGitRead("git_gitignore", { project: projectKey }, parseGitignore, projectKey);
  if (read.status === "loading") return <LoadingLine>Reading .gitignore</LoadingLine>;
  if (read.status === "failed") return <ErrorLine>Could not read .gitignore: {read.error}</ErrorLine>;
  if (read.value === null) return null;
  return <GitignoreEditor view={read.value} onDone={onDone} />;
}

function GitignoreEditor({ view, onDone }: { view: GitignoreView; onDone: () => void }) {
  const write = useGitWrite();
  const [before, setBefore] = useState(view.before);
  const [after, setAfter] = useState(view.after);
  const box =
    "w-full min-h-24 px-2 py-1 rounded-md border border-border-strong/50 bg-bg-input font-mono text-[11.5px] text-text-base focus:outline-none focus:border-brand/60 disabled:opacity-60";
  if (view.problem !== null) {
    return (
      <div role="alertdialog" aria-label="Edit .gitignore" className="m-2 space-y-2 rounded-md border border-border-strong/40 bg-bg-sidebar p-3 text-[12px]">
        <p className="text-warning">{view.problem}</p>
        <div className="flex justify-end">
          <button type="button" onClick={onDone} className={PLAIN_BUTTON}>
            Close
          </button>
        </div>
      </div>
    );
  }
  const changed = before !== view.before || after !== view.after;
  const save = () =>
    void write.run("Saving .gitignore", "git_save_gitignore", { before, after, block: view.block, hash: view.hash }, parseNothing).then((r) => {
      if (!r.ok) return;
      write.setNotice("Saved .gitignore.");
      onDone();
    });
  return (
    <form
      aria-label="Edit .gitignore"
      onSubmit={(e) => {
        e.preventDefault();
        save();
      }}
      className="m-2 space-y-2 rounded-md border border-border-strong/40 bg-bg-sidebar p-3 text-[12px]"
    >
      {!view.exists && <p className="text-text-muted">This repository has no .gitignore yet. Saving makes one at its top.</p>}
      <textarea
        aria-label={view.block === null ? ".gitignore" : ".gitignore before Automatic's block"}
        value={before}
        onChange={(e) => setBefore(e.target.value)}
        disabled={!write.canWrite}
        className={box}
      />
      {view.block !== null && (
        <>
          <div>
            <p className="text-[11px] text-text-muted">Automatic manages this block and rewrites it on every sync, so it is locked here.</p>
            <pre aria-label="Automatic's block, locked" className="mt-1 max-h-40 overflow-auto custom-scrollbar rounded bg-bg-input px-2 py-1 font-mono text-[11.5px] text-text-muted">
              {view.block}
            </pre>
          </div>
          <textarea aria-label=".gitignore after Automatic's block" value={after} onChange={(e) => setAfter(e.target.value)} disabled={!write.canWrite} className={box} />
        </>
      )}
      <div className="flex justify-end gap-2">
        <button type="button" onClick={onDone} className={PLAIN_BUTTON}>
          Cancel
        </button>
        <ActionButton tone="primary" onClick={save} disabled={!changed}>
          Save
        </ActionButton>
      </div>
    </form>
  );
}
