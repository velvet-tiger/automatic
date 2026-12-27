import { useCallback, useEffect, useState } from "react";
import { addSessionRepositories, trustSessionSet, untrustedFolders, worktreeRepositories, type SessionRepository, type SetFolderTrust } from "../../../../lib/agentSessions";
import { RepositoryPicker } from "../../../workspace/projects/git/RepositoryPicker";
import { SetTrustReview } from "../TrustReview";
import ChangesSection from "./ChangesSection";

/**
 * The files a session changed. A session that works on several
 * repositories has a section for each. In the project folder it works on
 * all of them, so only the ones with changes show. A session in its own
 * folder of worktrees can take on more repositories here.
 */
export default function SessionChangesSection({
  sessionId,
  projectKey,
  repositories = [],
  turnActive,
}: {
  sessionId: string;
  projectKey: string;
  repositories?: readonly SessionRepository[];
  turnActive: boolean;
}) {
  const [counts, setCounts] = useState<Readonly<Record<string, number>>>({});
  const read = useCallback((name: string, files: number) => setCounts((all) => (all[name] === files ? all : { ...all, [name]: files })), []);
  if (repositories.length === 0) return <ChangesSection sessionId={sessionId} turnActive={turnActive} />;
  const inSet = repositories.some((r) => r.branch);
  const hidden = (name: string) => !inSet && counts[name] === 0;
  return (
    <div className="space-y-3">
      {repositories.map(({ name }) => (
        // Hidden, not removed, so it reads again when a turn ends.
        <section key={name} aria-label={`Changes in ${name}`} hidden={hidden(name)}>
          <h3 className="px-1.5 font-mono text-[11px] text-text-base">{name}</h3>
          <ChangesSection sessionId={sessionId} repository={name} turnActive={turnActive} onRead={(files) => read(name, files)} />
        </section>
      ))}
      {repositories.every((r) => hidden(r.name)) && <p className="px-1.5 text-[12px] text-text-muted">No files changed.</p>}
      {inSet && <AddRepositories sessionId={sessionId} projectKey={projectKey} current={repositories} />}
    </div>
  );
}

/** Gives the session a worktree of more of the project's repositories, then asks for their trust. */
function AddRepositories({ sessionId, projectKey, current }: { sessionId: string; projectKey: string; current: readonly SessionRepository[] }) {
  const [available, setAvailable] = useState<readonly string[]>([]);
  const [picked, setPicked] = useState<readonly string[]>([]);
  const [review, setReview] = useState<{ folder: string; folders: SetFolderTrust[] } | null>(null);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<{ failed: boolean; text: string } | null>(null);
  const names = current.map((r) => r.name);

  useEffect(() => {
    let shown = true;
    worktreeRepositories(projectKey)
      .then((found) => {
        if (shown) setAvailable(found.projectIsRepository ? [] : found.repositories);
      })
      .catch((e: unknown) => {
        if (shown) setNote({ failed: true, text: `Could not read the project's repositories: ${String(e)}` });
      });
    return () => {
      shown = false;
    };
  }, [projectKey]);

  const adding = picked.filter((name) => available.includes(name) && !names.includes(name));
  const more = available.some((name) => !names.includes(name));

  const act = async (action: () => Promise<void>) => {
    setBusy(true);
    setNote(null);
    try {
      await action();
    } catch (e: unknown) {
      setNote({ failed: true, text: String(e) });
    } finally {
      setBusy(false);
    }
  };
  const add = () =>
    act(async () => {
      const made = await addSessionRepositories(sessionId, adding);
      setPicked([]);
      const untrusted = untrustedFolders(made.trust);
      if (untrusted.length > 0) setReview({ folder: made.folder, folders: untrusted });
      if (made.warnings.length > 0) setNote({ failed: false, text: made.warnings.join(" ") });
    });
  const trust = (shown: { folder: string; folders: SetFolderTrust[] }) =>
    act(async () => {
      await trustSessionSet(projectKey, shown.folder, shown.folders);
      setReview(null);
    });

  if (!more && review === null && note === null) return null;
  return (
    <div className="space-y-2 px-1.5">
      {more && (
        <div className="flex flex-wrap items-center gap-2">
          <RepositoryPicker available={available} chosen={available.filter((name) => names.includes(name) || adding.includes(name))} locked={names} onChange={setPicked} disabled={busy} />
          <button
            type="button"
            onClick={() => void add()}
            disabled={busy || adding.length === 0}
            title={adding.length === 0 ? "Pick another repository first" : undefined}
            className="h-7 rounded-md border border-border-strong/50 px-2.5 text-[12px] text-text-base hover:bg-surface-hover disabled:opacity-40"
          >
            Add to session
          </button>
        </div>
      )}
      {note !== null && (
        <p role={note.failed ? "alert" : "status"} className={`whitespace-pre-wrap break-words text-[11px] ${note.failed ? "text-danger" : "text-text-muted"}`}>
          {note.text}
        </p>
      )}
      {review !== null && (
        <SetTrustReview folders={review.folders} busy={busy} action="Trust" onTrust={() => void trust(review)} onCancel={() => setReview(null)} />
      )}
    </div>
  );
}
