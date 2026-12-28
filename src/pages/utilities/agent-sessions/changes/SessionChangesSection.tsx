import { useCallback, useEffect, useState } from "react";
import { addSessionRepositories, reviewAddedRepositories, sessionSetTrust, trustSessionSet, untrustedFolders, worktreeRepositories, type AgentId, type SessionRepository, type SetFolderTrust } from "../../../../lib/agentSessions";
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
  agent,
  repositories = [],
  turnActive,
}: {
  sessionId: string;
  projectKey: string;
  agent?: AgentId;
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
      {inSet && <AddRepositories sessionId={sessionId} projectKey={projectKey} agent={agent} current={repositories} />}
    </div>
  );
}

/**
 * What the user reviews. `add`: the project's own folders of the
 * repositories in `names`, before anything of them reaches the folder the
 * agent works in. `worktrees`: new worktrees in `folder` whose settings
 * differ from those, which only a session that is not running can get.
 */
type AddReview = { folders: SetFolderTrust[] } & ({ kind: "add"; names: readonly string[] } | { kind: "worktrees"; folder: string });

/** Asks for trust in more of the project's repositories, then gives the session a worktree of each. */
function AddRepositories({ sessionId, projectKey, agent, current }: { sessionId: string; projectKey: string; agent?: AgentId; current: readonly SessionRepository[] }) {
  const [available, setAvailable] = useState<readonly string[]>([]);
  const [picked, setPicked] = useState<readonly string[]>([]);
  const [review, setReview] = useState<AddReview | null>(null);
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
  /** Review `names` as they are now, or add them when nothing needs a review. */
  const start = async (names: readonly string[]) => {
    const untrusted = untrustedFolders(await reviewAddedRepositories(sessionId, names));
    if (untrusted.length > 0) setReview({ kind: "add", names, folders: untrusted });
    else await add(names, []);
  };
  const add = async (names: readonly string[], accepted: readonly SetFolderTrust[]) => {
    const made = await addSessionRepositories(sessionId, names, accepted);
    setPicked([]);
    const untrusted = untrustedFolders(made.trust);
    setReview(untrusted.length > 0 ? { kind: "worktrees", folder: made.folder, folders: untrusted } : null);
    if (made.warnings.length > 0) setNote({ failed: false, text: made.warnings.join(" ") });
  };
  /** Accept `shown`. When that fails, read the folders again, so a changed one can be reviewed as it is now. */
  const trust = (shown: AddReview) =>
    act(async () => {
      try {
        if (shown.kind === "add") return await add(shown.names, shown.folders);
        await trustSessionSet(projectKey, shown.folder, shown.folders);
        setReview(null);
      } catch (e: unknown) {
        if (shown.kind === "add") {
          const folders = untrustedFolders(await reviewAddedRepositories(sessionId, shown.names));
          setReview(folders.length > 0 ? { ...shown, folders } : null);
        } else {
          const names = shown.folders.flatMap((f) => (f.repository === null ? [] : [f.repository]));
          const folders = untrustedFolders(await sessionSetTrust(projectKey, shown.folder, names, agent ?? null)).filter((f) => f.repository !== null);
          setReview(folders.length > 0 ? { ...shown, folders } : null);
        }
        throw e;
      }
    });
  const cancel = (shown: AddReview) => {
    setReview(null);
    const text = shown.kind === "add" ? "Nothing was added." : "The repositories were added. Automatic asks for this review again when you resume the session.";
    setNote({ failed: false, text });
  };

  if (!more && review === null && note === null) return null;
  return (
    <div className="space-y-2 px-1.5">
      {more && (
        <div className="flex flex-wrap items-center gap-2">
          <RepositoryPicker available={available} chosen={available.filter((name) => names.includes(name) || adding.includes(name))} locked={names} onChange={setPicked} disabled={busy || review !== null} />
          <button
            type="button"
            onClick={() => void act(() => start(adding))}
            disabled={busy || review !== null || adding.length === 0}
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
        <SetTrustReview folders={review.folders} busy={busy} action={review.kind === "add" ? "Trust and add" : "Trust"} onTrust={() => void trust(review)} onCancel={() => cancel(review)} />
      )}
    </div>
  );
}
