import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";
import { ChevronDown } from "lucide-react";
import { FooterSelect } from "../../../../components/FooterSelect";
import { parseGitStatus, parseNothing, parsePullOutcome, parsePushOutcome, parseRemotes, type GitStatus, type PullMode, type PullOutcome, type PushOutcome, type RemoteInfo } from "./gitTypes";
import { shortHash } from "./logic";
import { readValue, useGitRead } from "./useGitRead";
import { useGitWrite, type GitWrite } from "./useGitWrite";
import { ActionButton, RowMenu } from "./writeParts";
import { commitsText, pullBlocked, pullNotice, pullWarns, pushBlockText, pushedNotice, pushingText, pushLabel, strandText, syncBlocked, syncChanged, syncedNotice, syncNext, syncPulledText, syncStoppedNotice } from "./writeLogic";
import { CommitText } from "./CommitText";

/** A push the user asked for: which branch, where, and whether it then tracks the remote branch. */
export interface PushAsk {
  /** The local branch. Null for the current one. */
  branch: string | null;
  /** The remote. Null for the branch's upstream or the default remote. */
  remote: string | null;
  track: boolean;
  /** Names the push while it runs. */
  label: string;
}

/**
 * Where a push or pull stands when it needs the user: a remote to choose,
 * a push refusal to answer, or a rebase pull that would leave merged
 * branches looking unmerged.
 */
type PushStep =
  | { kind: "choose"; ask: PushAsk; remotes: string[]; remote: string }
  | { kind: "rejected"; ask: PushAsk; outcome: Extract<PushOutcome, { kind: "rejected" }>; confirming: boolean }
  | { kind: "strands"; branch: string; from: string; outcome: Extract<PullOutcome, { kind: "wouldStrand" }> }
  | null;

interface PushFlow {
  /** Push, then ask whatever the outcome needs. */
  push(ask: PushAsk): void;
  /** Push again after a refusal, replacing the remote branch only while it is still at `expected`. */
  replace(ask: PushAsk, expected: string): void;
  step: PushStep;
  setStep(step: PushStep): void;
}

const PushFlowContext = createContext<PushFlow>({ push: () => {}, replace: () => {}, step: null, setStep: () => {} });

/** Push from anywhere in the Git area. The questions a push raises show in {@link PushPanel}. */
export function usePushFlow(): PushFlow {
  return useContext(PushFlowContext);
}

/** The question a push that did not go through asks: which remote, or whether to replace what is there. */
function questionFor(ask: PushAsk, outcome: Exclude<PushOutcome, { kind: "pushed" }>): PushStep {
  if (outcome.kind === "chooseRemote") return { kind: "choose", ask, remotes: outcome.remotes, remote: outcome.remotes[0] ?? "" };
  return { kind: "rejected", ask: { ...ask, remote: outcome.remote }, outcome, confirming: false };
}

/** Holds the push in progress for the area's header, Branches tab and panel. */
export function PushFlowProvider({ children }: { children: ReactNode }) {
  const write = useGitWrite();
  const [step, setStep] = useState<PushStep>(null);
  const { run, setNotice } = write;

  const push = useCallback(
    (ask: PushAsk, expected: string | null = null) => {
      setStep(null);
      void run(ask.label, "git_push", { branch: ask.branch, remote: ask.remote, track: ask.track, expected }, parsePushOutcome).then((result) => {
        if (!result.ok) return;
        const outcome = result.value;
        if (outcome.kind === "pushed") setNotice(pushedNotice(outcome, ask.branch));
        else setStep(questionFor(ask, outcome));
      });
    },
    [run, setNotice],
  );

  const value = useMemo<PushFlow>(() => ({ push: (ask) => push(ask), replace: (ask, expected) => push(ask, expected), step, setStep }), [push, step]);
  return <PushFlowContext.Provider value={value}>{children}</PushFlowContext.Provider>;
}

/** A remote picker: Automatic's own list, never a native select. */
export function RemotePicker({ remotes, value, onChange, label = "Remote" }: { remotes: string[]; value: string; onChange: (remote: string) => void; label?: string }) {
  return (
    <FooterSelect
      label={label}
      value={value}
      options={remotes.map((r) => ({ value: r, label: r }))}
      onChange={onChange}
      className="text-[12px] text-text-base border border-border-strong/50 rounded-md bg-bg-input font-mono"
    />
  );
}

const PLAIN_BUTTON = "h-6 px-2 rounded-md border border-border-strong/50 text-[11px] text-text-base hover:bg-surface-hover";

/**
 * The question a push is waiting on: which remote, or whether to replace
 * what the remote has. The remote list leaves out every remote Automatic
 * will not push to, as the Tags tab does.
 */
export function PushPanel({ projectKey, session, className = "mx-4 mt-3" }: { projectKey: string; session?: string; className?: string }) {
  const flow = usePushFlow();
  const write = useGitWrite();
  const { step, setStep } = flow;
  const choosing = step?.kind === "choose";
  const args = session === undefined ? { project: projectKey } : { project: projectKey, session };
  const read = useGitRead(choosing ? "git_remotes" : null, args, parseRemotes, `${projectKey}\n${session ?? ""}`);
  const known = readValue(read);
  if (step === null) return null;
  if (step.kind === "choose") {
    const branch = step.ask.branch ?? "this branch";
    const blocked = new Map((known ?? []).map((r) => [r.name, pushBlockText(r.pushBlock)]));
    // Until the remotes are read, none is offered: an unchecked remote may be a folder.
    const pushable = known === null ? [] : step.remotes.filter((name) => blocked.has(name) && blocked.get(name) === null);
    const left = step.remotes.filter((name) => !pushable.includes(name));
    const remote = pushable.includes(step.remote) ? step.remote : (pushable[0] ?? "");
    return (
      <div role="alertdialog" aria-label="Choose a remote" className={`${className} space-y-2 rounded-lg border border-border-strong/40 bg-bg-sidebar px-3 py-2 text-[12px]`}>
        <p className="text-text-base">
          This repository has more than one remote and none is the default. Which one should <span className="font-mono">{branch}</span> go to? It will track the branch there.
        </p>
        {known !== null && left.length > 0 && (
          <p className="text-[11px] text-text-muted">
            Not offered: {left.map((name) => `${name} (${blocked.get(name) ?? "Automatic could not read it."})`).join(" ")}
          </p>
        )}
        {read.status === "failed" && <p className="text-[11px] text-danger">Could not read the remotes: {read.error}</p>}
        <div className="flex items-center gap-2 justify-end">
          {pushable.length > 0 && <RemotePicker remotes={pushable} value={remote} onChange={(next) => setStep({ ...step, remote: next })} />}
          <button type="button" onClick={() => setStep(null)} className={PLAIN_BUTTON}>
            Cancel
          </button>
          <ActionButton tone="primary" onClick={() => flow.push({ ...step.ask, remote, track: true })} disabled={remote === ""}>
            Push
          </ActionButton>
        </div>
      </div>
    );
  }
  if (step.kind === "strands") {
    const { outcome } = step;
    const again = (mode: PullMode, strandOk: boolean) => {
      setStep(null);
      runPull(write, mode, step.branch, step.from, strandOk, setStep);
    };
    return (
      <div role="alertdialog" aria-label="Rebase would unmerge branches" className={`${className} space-y-2 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-[12px] text-text-base`}>
        <p>
          <b>The rebase did not start.</b> {strandText(outcome.branches, outcome.total, step.branch)}
        </p>
        <div className="flex justify-end gap-2">
          <button type="button" onClick={() => setStep(null)} className={PLAIN_BUTTON}>
            Cancel
          </button>
          <button type="button" onClick={() => again("merge", false)} className={PLAIN_BUTTON}>
            Pull with merge
          </button>
          <ActionButton tone="danger" onClick={() => again("rebase", true)}>
            Rebase anyway
          </ActionButton>
        </div>
      </div>
    );
  }
  const { outcome } = step;
  const where = `${outcome.remote}/${outcome.target}`;
  const more = outcome.total - outcome.commits.length;
  return (
    <div role="alertdialog" aria-label="Push refused" className={`${className} space-y-2 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-[12px] text-text-base`}>
      <p>
        <b>The push was refused.</b> <span className="font-mono">{where}</span> has {commitsText(outcome.total)} that this branch does not have. Pull them first, or push anyway to replace them.
      </p>
      {step.confirming ? (
        <>
          <p>Pushing anyway removes these commits from {where}:</p>
          <ul aria-label="Commits that would be removed" className="rounded-md border border-border-strong/40 bg-bg-input">
            {outcome.commits.map((c) => (
              <li key={c.hash} className="flex gap-2 px-2 py-1 border-b border-border-strong/40 last:border-b-0">
                <span className="font-mono text-text-muted">{shortHash(c.hash)}</span>
                <CommitText text={c.subject} />
                <span className="text-text-muted">{c.author}</span>
              </li>
            ))}
            {more > 0 && <li className="px-2 py-1 text-text-muted">and {commitsText(more)} more</li>}
          </ul>
          <p className="text-[11px] text-text-muted">It replaces them only if {where} has not changed since Automatic checked it.</p>
          <div className="flex justify-end gap-2">
            <button type="button" onClick={() => setStep(null)} className={PLAIN_BUTTON}>
              Cancel
            </button>
            <ActionButton tone="danger" onClick={() => flow.replace(step.ask, outcome.expected)}>
              Push anyway
            </ActionButton>
          </div>
        </>
      ) : (
        <div className="flex justify-end gap-2">
          <button type="button" onClick={() => setStep(null)} className={PLAIN_BUTTON}>
            Close
          </button>
          <ActionButton tone="danger" onClick={() => setStep({ ...step, confirming: true })}>
            Push anyway…
          </ActionButton>
        </div>
      )}
    </div>
  );
}

/**
 * Pull `branch` from `from` with `mode`, then show the result. A rebase
 * that would leave merged branches looking unmerged opens a question with
 * `setStep` instead; `strandOk` is the user's answer to it.
 */
function runPull(write: GitWrite, mode: PullMode, branch: string, from: string, strandOk: boolean, setStep: (step: PushStep) => void) {
  const label = mode === "merge" ? `Pulling from ${from} with a merge` : mode === "rebase" ? `Pulling from ${from} with a rebase` : `Pulling from ${from}`;
  void write.run(label, "git_pull", { mode, strandOk }, parsePullOutcome).then((r) => {
    if (!r.ok) return;
    if (r.value.kind === "wouldStrand") setStep({ kind: "strands", branch, from, outcome: r.value });
    else write.setNotice(pullNotice(r.value), pullWarns(r.value) ? "warn" : "ok");
  });
}

/**
 * Pull the project's own checkout with a merge, then push its branch to
 * the same remote branch. `seen` is the status the user pressed Sync on:
 * the repository is read again first, because the pull acts on whatever
 * branch is checked out now. Pushes nothing when the pull did not finish.
 * Goes on after the user leaves the Git area, as every git action does.
 */
async function runSync(write: GitWrite, seen: { branch: string; upstream: string }, remotes: RemoteInfo[] | null, setStep: (step: PushStep) => void): Promise<void> {
  const { branch, upstream } = seen;
  const { run, setNotice } = write;
  setStep(null);
  const check = await run(`Syncing with ${upstream}: checking the branch`, "git_status", {}, parseGitStatus);
  if (!check.ok) return;
  const problem = syncChanged(check.value, seen) ?? (check.value === null ? null : syncBlocked(check.value, remotes));
  if (problem !== null) return setNotice(problem, "warn");
  if (check.cancelAsked) return setNotice("Sync was cancelled. Nothing was changed.", "warn");

  const pull = await run(`Syncing with ${upstream}: pulling`, "git_pull", { mode: "merge", strandOk: false }, parsePullOutcome);
  if (!pull.ok) return;
  const pulled = pull.value;
  const next = syncNext(pulled);
  if (next === "stop") return setNotice(syncStoppedNotice(pulled), "warn");
  if (next === "done") return setNotice(syncedNotice(pulled, upstream));
  if (pull.cancelAsked) return setNotice(`${syncPulledText(pulled)} Sync was cancelled, so nothing was pushed.`, "warn");

  const ask: PushAsk = { branch, remote: null, track: false, label: `Syncing with ${upstream}: pushing` };
  const errorIntro = `${syncPulledText(pulled)} The push did not finish:`;
  const pushed = await run(ask.label, "git_push", { branch, remote: null, track: false, expected: null }, parsePushOutcome, { errorIntro });
  if (!pushed.ok) return;
  if (pushed.value.kind === "pushed") return setNotice(syncedNotice(pulled, upstream));
  // The question says why the push stopped. The merge still happened, so say that too.
  if (pulled.kind === "merged") setNotice(pullNotice(pulled));
  setStep(questionFor(ask, pushed.value));
}

/** The header's Fetch, Pull, Sync and Push buttons. They are off while the folder is not trusted and while any git action runs. */
export function HeaderActions({ projectKey, status, tick }: { projectKey: string; status: GitStatus; tick: number }) {
  const write = useGitWrite();
  const flow = usePushFlow();
  const blocked = pullBlocked(status);
  const pushBlocked = status.branch === null ? "HEAD is not on a branch" : pushBlockText(status.pushBlock);
  const fetch = () => void write.run("Fetching", "git_fetch", { remote: null }, parseNothing);
  const from = status.upstream ?? "the upstream";
  const pullWith = (mode: PullMode) => runPull(write, mode, status.branch ?? "the current branch", from, false, flow.setStep);
  const pull = () => pullWith("fastForward");
  const remotesRead = useGitRead("git_remotes", { project: projectKey }, parseRemotes, projectKey, tick);
  const remotes = readValue(remotesRead);
  const unread = remotesRead.status === "failed" && remotes === null ? `Automatic could not read this repository's remotes: ${remotesRead.error}` : null;
  const syncOff = unread ?? syncBlocked(status, remotes);
  const sync = () => {
    if (status.branch !== null && status.upstream !== null) void runSync(write, { branch: status.branch, upstream: status.upstream }, remotes, flow.setStep);
  };
  const push = () => flow.push({ branch: status.branch, remote: null, track: false, label: pushingText(status) });
  return (
    <>
      <ActionButton small={false} onClick={fetch} title="Fetches every remote and removes remote branches that are gone there">
        Fetch
      </ActionButton>
      <span className="inline-flex items-center">
        <ActionButton small={false} className="rounded-r-none" onClick={pull} disabled={blocked !== null} title={blocked ?? "Fast-forward only"}>
          Pull
        </ActionButton>
        <RowMenu
          label="Pull options"
          className="rounded-l-none border-l-0"
          trigger={<ChevronDown size={13} aria-hidden="true" />}
          items={[
            { label: "Pull, fast-forward only", onSelect: pull, write: true, disabledReason: blocked ?? undefined },
            { label: "Pull with merge", onSelect: () => pullWith("merge"), write: true, disabledReason: blocked ?? undefined },
            { label: "Pull with rebase", onSelect: () => pullWith("rebase"), write: true, disabledReason: blocked ?? undefined },
          ]}
        />
      </span>
      <ActionButton small={false} onClick={sync} disabled={syncOff !== null} title={syncOff ?? "Pulls with a merge, then pushes"}>
        Sync
      </ActionButton>
      <ActionButton small={false} tone="primary" onClick={push} disabled={pushBlocked !== null} title={pushBlocked ?? undefined}>
        {pushLabel(status)}
      </ActionButton>
    </>
  );
}
