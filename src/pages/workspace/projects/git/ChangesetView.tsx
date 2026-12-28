import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AlertCircle, CheckCircle2, GitBranch, Loader2 } from "lucide-react";
import { changesText, commitAcrossLabel, commitBlocked, commitTargets, type RepositoryResult, type RepositoryState } from "./changeset";
import { parseCommitResult, parseGitStatus, parseGitTrust, parseNothing } from "./gitTypes";
import { branchText, operationText, shortHash } from "./logic";
import { ErrorLine, LoadingLine, Pill } from "./parts";
import { RepositoryProvider } from "./repository";
import { TrustNotice } from "./TrustNotice";
import { errorText, readValue, useGitRead } from "./useGitRead";
import { GitWriteProvider, useGitWrite } from "./useGitWrite";

const PLAIN = "h-6 px-2 rounded-md border border-border-strong/50 text-[11px] text-text-base hover:bg-surface-hover disabled:opacity-40";

const NO_FILES: readonly string[] = [];

/** The engine checks each repository's own trust. This view turns controls off by it too. */
const CHECKED_PER_REPOSITORY = { trustCheckedElsewhere: true };

/**
 * The uncommitted changes of several repositories, with one commit box for
 * them all. Each repository has its own branch, trust and staged files, and
 * gets its own commit with the shared message. With `session`, each is that
 * agent session's checkout of the repository. `onOpen` shows one repository
 * alone. `beforeSession` names files that were changed before the session
 * started: they are marked, and Stage all leaves them out. Null means they are
 * not known yet, which keeps Stage all off. `tick` changes when everything should be read again.
 */
export function ChangesetView({
  projectKey,
  session,
  repositories,
  beforeSession,
  tick,
  onChanged,
  onOpen,
}: {
  projectKey: string;
  session?: string;
  repositories: readonly string[];
  beforeSession?: ReadonlyMap<string, readonly string[] | null>;
  tick: number;
  onChanged: () => void;
  onOpen?: (repository: string) => void;
}) {
  const [states, setStates] = useState<ReadonlyMap<string, RepositoryState>>(new Map());
  const report = useCallback((name: string, state: RepositoryState) => setStates((all) => new Map(all).set(name, state)), []);
  return (
    <GitWriteProvider project={projectKey} session={session} canWrite onChanged={onChanged}>
      <div className="space-y-3">
        {repositories.map((name) => (
          <RepositoryProvider key={name} name={name}>
            <RepositorySection projectKey={projectKey} session={session} name={name} before={beforeSession === undefined ? NO_FILES : (beforeSession.get(name) ?? null)} tick={tick} onChanged={onChanged} onOpen={onOpen} onState={report} />
          </RepositoryProvider>
        ))}
        <WriteError />
        <CommitAcross projectKey={projectKey} session={session} repositories={repositories} states={states} />
      </div>
    </GitWriteProvider>
  );
}

function WriteError() {
  const write = useGitWrite();
  if (write.error === null) return null;
  return (
    <div role="alert">
      <ErrorLine>{write.error}</ErrorLine>
    </div>
  );
}

/** One repository: its branch, trust notice, and files with a check box to stage each. */
function RepositorySection({
  projectKey,
  session,
  name,
  before,
  tick,
  onChanged,
  onOpen,
  onState,
}: {
  projectKey: string;
  session?: string;
  name: string;
  before: readonly string[] | null;
  tick: number;
  onChanged: () => void;
  onOpen?: (repository: string) => void;
  onState: (name: string, state: RepositoryState) => void;
}) {
  const write = useGitWrite();
  const args = { project: projectKey, ...(session === undefined ? {} : { session }) };
  const identity = `${projectKey}\n${session ?? ""}`;
  const statusRead = useGitRead("git_status", args, parseGitStatus, identity, tick);
  const trustRead = useGitRead("git_trust", args, parseGitTrust, identity, tick);
  const status = readValue(statusRead);
  const trust = readValue(trustRead);
  useEffect(() => onState(name, { status, trust }), [name, status, trust, onState]);

  const off = trust?.trusted !== true || write.running !== null;
  const stage = (paths: string[] | null, on: boolean) =>
    void write.run(`${on ? "Staging" : "Unstaging"} in ${name}`, on ? "git_stage" : "git_unstage", { repository: name, paths }, parseNothing, CHECKED_PER_REPOSITORY);

  const files =
    status === null
      ? []
      : [
          ...status.conflicted.map((entry) => ({ entry, staged: false, conflict: true })),
          ...status.staged.map((entry) => ({ entry, staged: true, conflict: false })),
          ...[...status.unstaged, ...status.untracked].map((entry) => ({ entry, staged: false, conflict: false })),
        ];

  const notStaged = status === null ? [] : [...status.unstaged, ...status.untracked].map((entry) => entry.path);
  const toStage = notStaged.filter((path) => before?.includes(path) !== true);

  return (
    <section aria-label={name} className="rounded-lg border border-border-strong/40 bg-bg-input">
      <div className="flex flex-wrap items-center gap-2 px-3 py-2 text-[12px]">
        <h2 className="font-mono font-medium text-text-base">{name}</h2>
        {status !== null && (
          <>
            <span className="inline-flex items-center gap-1 font-mono text-text-muted">
              <GitBranch size={12} aria-hidden="true" />
              {branchText(status)}
            </span>
            {(status.ahead ?? 0) > 0 && <Pill tone="info">{status.ahead} to push</Pill>}
            {(status.behind ?? 0) > 0 && <Pill tone="warn">{status.behind} to pull</Pill>}
            <span className="text-text-muted">{changesText(status)}</span>
          </>
        )}
        <span className="flex-1" />
        {status !== null && toStage.length > 0 && (
          <button type="button" disabled={off || before === null || status.conflicted.length > 0} title={before === null ? "Still reading which files were changed before this session" : undefined} onClick={() => stage(before?.length === 0 ? null : toStage, true)} aria-label={`Stage all in ${name}`} className={PLAIN}>
            Stage all
          </button>
        )}
        {onOpen !== undefined && (
          <button type="button" onClick={() => onOpen(name)} aria-label={`Open ${name}`} className={PLAIN}>
            Open
          </button>
        )}
      </div>
      {statusRead.status === "loading" && <LoadingLine>Reading {name}</LoadingLine>}
      {statusRead.status === "failed" && <ErrorLine>Could not read {name}: {statusRead.error}</ErrorLine>}
      {statusRead.status === "loaded" && status === null && <ErrorLine>{name} is not a git repository, or git is not installed.</ErrorLine>}
      {trustRead.status === "failed" && <ErrorLine>Could not check whether {name} is trusted: {trustRead.error}</ErrorLine>}
      {status !== null && status.operation !== null && <p className="px-3 pb-2 text-[12px] text-warning">{operationText(status.operation)}</p>}
      {trust !== null && !trust.trusted && <TrustNotice project={projectKey} session={session} trust={trust} onTrusted={onChanged} area={name} className="mx-3 mb-2" />}
      {files.length > 0 && (
        <ul aria-label={`Changed files in ${name}`} className="max-h-56 overflow-y-auto custom-scrollbar border-t border-border-strong/40">
          {files.map(({ entry, staged, conflict }) => (
            <li key={`${staged}:${entry.path}`} className="flex items-center gap-2 px-3 py-1">
              <input
                type="checkbox"
                checked={staged}
                disabled={off || conflict}
                aria-label={`Stage ${name}/${entry.path}`}
                onChange={(e) => stage(staged && entry.origPath !== null ? [entry.path, entry.origPath] : [entry.path], e.target.checked)}
                className="accent-brand"
              />
              <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-text-base" title={entry.path}>
                {entry.path}
              </span>
              {before?.includes(entry.path) && <span className="shrink-0 text-[10px] text-text-muted">from before</span>}
              {conflict && <Pill tone="warn">Conflict</Pill>}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/**
 * One message, and a check box per repository. Each chosen repository gets
 * its own commit. One that fails does not stop the others: the commits are
 * separate, and the list says what happened to each.
 */
function CommitAcross({
  projectKey,
  session,
  repositories,
  states,
}: {
  projectKey: string;
  session?: string;
  repositories: readonly string[];
  states: ReadonlyMap<string, RepositoryState>;
}) {
  const write = useGitWrite();
  const [message, setMessage] = useState("");
  const [excluded, setExcluded] = useState<ReadonlySet<string>>(new Set());
  const [results, setResults] = useState<RepositoryResult[]>([]);
  const [committing, setCommitting] = useState(false);
  const targets = useMemo(() => commitTargets(repositories, states, excluded), [repositories, states, excluded]);

  const commit = async () => {
    setCommitting(true);
    setResults([]);
    const done: RepositoryResult[] = [];
    for (const repository of targets) {
      const made = await write.run(`Committing to ${repository}`, "git_commit", { repository, message, amend: false }, parseCommitResult, { ...CHECKED_PER_REPOSITORY, showError: false });
      done.push(made.ok ? { repository, ok: true, text: `Committed ${shortHash(made.value)}` } : { repository, ok: false, text: made.error });
      setResults([...done]);
      if (made.ok && made.cancelAsked) break;
    }
    // Kept after a failure, so the rest can be committed with the same message.
    if (done.length === targets.length && done.every((r) => r.ok)) setMessage("");
    setCommitting(false);
  };

  const busy = committing || write.running !== null;
  return (
    <div role="group" aria-label="Commit" className="rounded-lg border border-border-strong/40 bg-bg-input p-3">
      <textarea
        value={message}
        onChange={(e) => setMessage(e.target.value)}
        placeholder="Describe the change"
        aria-label="Commit message"
        className="w-full min-h-[64px] resize-y rounded-md border border-border-strong/50 bg-bg-sidebar p-2 text-[12px] text-text-base placeholder:text-text-muted focus:outline-none focus:border-brand/60"
      />
      <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1.5">
        {repositories.map((name) => {
          const blocked = commitBlocked(states.get(name));
          return (
            <label key={name} title={blocked ?? undefined} className={`inline-flex items-center gap-1.5 text-[12px] ${blocked === null ? "text-text-base" : "text-text-muted opacity-60"}`}>
              <input
                type="checkbox"
                aria-label={`Commit to ${name}`}
                checked={blocked === null && !excluded.has(name)}
                disabled={blocked !== null || busy}
                onChange={(e) => {
                  const next = new Set(excluded);
                  if (e.target.checked) next.delete(name);
                  else next.add(name);
                  setExcluded(next);
                }}
                className="accent-brand"
              />
              <span className="font-mono">{name}</span>
            </label>
          );
        })}
        <span className="flex-1" />
        <WriteMessage projectKey={projectKey} session={session} targets={targets} disabled={busy} onMessage={setMessage} />
        <button
          type="button"
          onClick={() => void commit()}
          disabled={busy || targets.length === 0 || message.trim() === ""}
          title={targets.length === 0 ? "Stage some changes first" : undefined}
          className="inline-flex items-center gap-1 h-7 px-3 rounded-md bg-brand hover:bg-brand-hover text-[12px] text-white disabled:opacity-40 disabled:cursor-not-allowed"
        >
          {busy && <Loader2 size={12} className="animate-spin" aria-hidden="true" />}
          {commitAcrossLabel(targets.length)}
        </button>
      </div>
      <RepositoryResults results={results} label="Commit results" />
      <p className="mt-2 text-[11px] text-text-muted">Each repository gets its own commit with this message, and runs its own hooks and signing.</p>
    </div>
  );
}

/** Writes a message with AI from the staged changes of every repository in `targets`. */
function WriteMessage({ projectKey, session, targets, disabled, onMessage }: { projectKey: string; session?: string; targets: readonly string[]; disabled: boolean; onMessage: (text: string) => void }) {
  const [enabled, setEnabled] = useState(false);
  const [writing, setWriting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let current = true;
    invoke<boolean>("agent_features_enabled")
      .then((on) => current && setEnabled(on === true))
      .catch(() => current && setEnabled(false));
    return () => {
      current = false;
    };
  }, []);
  if (!enabled) return null;
  const writeIt = async () => {
    setWriting(true);
    setError(null);
    try {
      const text = await invoke<unknown>("git_ai_commit_message_across", { project: projectKey, session: session ?? null, repositories: targets });
      if (typeof text !== "string") throw new Error("The AI reply was not text.");
      onMessage(text);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setWriting(false);
    }
  };
  return (
    <>
      {error !== null && (
        <span role="alert" className="text-[11px] text-danger">
          Could not write a message: {error}
        </span>
      )}
      <button type="button" onClick={() => void writeIt()} disabled={disabled || writing || targets.length === 0} className="h-7 px-2.5 rounded-md border border-border-strong/50 text-[12px] text-text-base hover:bg-surface-hover disabled:opacity-40">
        {writing ? "Writing…" : "Write message with AI"}
      </button>
    </>
  );
}

/** What an action over several repositories did in each. */
export function RepositoryResults({ results, label }: { results: readonly RepositoryResult[]; label: string }) {
  if (results.length === 0) return null;
  return (
    <ul aria-label={label} className="mt-2 space-y-1">
      {results.map((r) => (
        <li key={r.repository} className="flex items-start gap-1.5 text-[11px]">
          {r.ok ? <CheckCircle2 size={12} className="mt-0.5 shrink-0 text-success" aria-hidden="true" /> : <AlertCircle size={12} className="mt-0.5 shrink-0 text-danger" aria-hidden="true" />}
          <span className="font-mono text-text-base">{r.repository}</span>
          <span className="min-w-0 whitespace-pre-wrap break-words text-text-muted">{r.text}</span>
        </li>
      ))}
    </ul>
  );
}
