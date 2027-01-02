import { useState } from "react";
import { Loader2 } from "lucide-react";
import { RepositoryResults } from "../../../workspace/projects/git/ChangesetView";
import { useGitRead } from "../../../workspace/projects/git/useGitRead";
import { useGitWrite } from "../../../workspace/projects/git/useGitWrite";
import { PanelMoveBox, useOptionalTaskMoves } from "../task/PanelMoveBox";
import type { SessionGit, SessionGitOrigin } from "./SessionGit";
import { AskInstead, PLAIN, PRIMARY } from "./panelParts";
import { mergeResults, mergeWork, parseRepositoryMerges, setMergeAskNote, type RepositoryMerge } from "./setMerge";

/**
 * The merge preview of a session that works on several repositories: what
 * each one would merge. One that cannot merge stops them all, so nothing
 * is half done by a problem known beforehand. When a merge fails part way,
 * the panel stays and says which repositories merged. Merge then tries
 * only the others again.
 */
export function SetMergePanel({ git, origin, onAsk, onDone }: { git: SessionGit; origin: SessionGitOrigin; onAsk?: (note: string | null) => void; onDone: () => void }) {
  const write = useGitWrite();
  const moveTask = useOptionalTaskMoves()?.box?.moveTask;
  const [last, setLast] = useState<RepositoryMerge[] | null>(null);
  const read = useGitRead(
    "git_session_merge_set_preview",
    { project: git.projectKey, session: git.sessionId },
    parseRepositoryMerges,
    `${git.projectKey}\n${git.sessionId}`,
    git.version,
  );
  const merges = read.status === "loaded" ? read.value : null;
  const { work, blocked } = mergeWork(merges ?? []);
  const uncommitted = git.repositories.filter((r) => r.uncommitted > 0).map((r) => r.name);
  const note = merges === null ? null : setMergeAskNote(merges);

  const merge = () =>
    void write
      .run(`Merging ${work.map((w) => w.name).join(", ")}`, "git_session_merge_set", { work, ...(moveTask && { moveTask }) }, parseRepositoryMerges, { trustCheckedElsewhere: true })
      .then((r) => {
        if (!r.ok) return;
        const merged = r.value.filter((m) => m.state === "merged").map((m) => m.name);
        if (mergeResults(r.value).some((m) => !m.ok)) {
          setLast(r.value);
          return;
        }
        write.setNotice(merged.length === 0 ? "There was nothing left to merge." : `Merged ${merged.join(", ")}.`);
        onDone();
      });

  return (
    <div role="region" aria-label="Merge repositories" className="space-y-2 rounded-lg border border-border-strong/40 bg-bg-sidebar p-2.5 text-[12px]">
      <p className="text-[11px] text-text-muted">
        Each repository merges where its main branch is checked out. All of them are checked first.
      </p>
      {read.status === "loading" && (
        <p className="flex items-center gap-1.5 text-[11px] text-text-muted">
          <Loader2 size={11} className="animate-spin" aria-hidden="true" />
          Reading what the merge would do
        </p>
      )}
      {read.status === "failed" && (
        <p role="alert" className="text-text-base">
          {read.error}
        </p>
      )}
      {last !== null && (
        <div role="alert">
          <p className="text-text-base">The last merge did not finish in every repository. The ones that merged stay merged.</p>
          <RepositoryResults results={mergeResults(last)} label="Last merge" />
        </div>
      )}
      {merges !== null && (
        <>
          {last !== null && <p className="text-[11px] text-text-muted">Now:</p>}
          <RepositoryResults results={mergeResults(merges)} label="Repositories to merge" />
          {blocked !== null && work.length === 0 && <p className="text-[11px] text-text-muted">{blocked}</p>}
        </>
      )}
      {uncommitted.length > 0 && (
        <p className="text-[11px] text-warning">
          {uncommitted.join(", ")} {uncommitted.length === 1 ? "has" : "have"} changes that are not committed. They are not part of the merge.
        </p>
      )}
      <PanelMoveBox origin={origin} />
      <div className="flex items-center gap-3">
        <AskInstead onAsk={onAsk === undefined ? undefined : () => onAsk(note)} prominent={note !== null} />
        <span className="flex-1" />
        <button type="button" onClick={onDone} className={PLAIN}>
          Cancel
        </button>
        <button type="button" onClick={merge} disabled={write.running !== null || blocked !== null} title={blocked ?? undefined} className={PRIMARY}>
          {work.length > 1 ? `Merge ${work.length} repositories` : "Merge"}
        </button>
      </div>
    </div>
  );
}
