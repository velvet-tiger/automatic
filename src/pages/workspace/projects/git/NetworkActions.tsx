import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";
import { FooterSelect } from "../../../../components/FooterSelect";
import { parseNothing, parsePullOutcome, parsePushOutcome, type GitStatus, type PushOutcome } from "./gitTypes";
import { shortHash } from "./logic";
import { useGitWrite } from "./useGitWrite";
import { ActionButton } from "./writeParts";
import { commitsText, LOCAL_PUSH_REASON, pullBlocked, pullNotice, pushedNotice, pushingText, pushLabel } from "./writeLogic";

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

/** Where a push stands when it needs the user: a remote to choose, or a refusal to answer. */
type PushStep =
  | { kind: "choose"; ask: PushAsk; remotes: string[]; remote: string }
  | { kind: "rejected"; ask: PushAsk; outcome: Extract<PushOutcome, { kind: "rejected" }>; confirming: boolean }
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
        else if (outcome.kind === "chooseRemote") setStep({ kind: "choose", ask, remotes: outcome.remotes, remote: outcome.remotes[0] ?? "" });
        else setStep({ kind: "rejected", ask: { ...ask, remote: outcome.remote }, outcome, confirming: false });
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

/** The question a push is waiting on: which remote, or whether to replace what the remote has. */
export function PushPanel() {
  const flow = usePushFlow();
  const { step, setStep } = flow;
  if (step === null) return null;
  if (step.kind === "choose") {
    const branch = step.ask.branch ?? "this branch";
    return (
      <div role="alertdialog" aria-label="Choose a remote" className="mx-4 mt-3 space-y-2 rounded-lg border border-border-strong/40 bg-bg-sidebar px-3 py-2 text-[12px]">
        <p className="text-text-base">
          This repository has more than one remote and none is the default. Which one should <span className="font-mono">{branch}</span> go to? It will track the branch there.
        </p>
        <div className="flex items-center gap-2 justify-end">
          <RemotePicker remotes={step.remotes} value={step.remote} onChange={(remote) => setStep({ ...step, remote })} />
          <button type="button" onClick={() => setStep(null)} className={PLAIN_BUTTON}>
            Cancel
          </button>
          <ActionButton tone="primary" onClick={() => flow.push({ ...step.ask, remote: step.remote, track: true })} disabled={step.remote === ""}>
            Push
          </ActionButton>
        </div>
      </div>
    );
  }
  const { outcome } = step;
  const where = `${outcome.remote}/${outcome.target}`;
  const more = outcome.total - outcome.commits.length;
  return (
    <div role="alertdialog" aria-label="Push refused" className="mx-4 mt-3 space-y-2 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-[12px] text-text-base">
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
                <span className="min-w-0 flex-1 truncate">{c.subject}</span>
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

/** The header's Fetch, Pull and Push buttons. They are off while the folder is not trusted and while any git action runs. */
export function HeaderActions({ status }: { status: GitStatus }) {
  const write = useGitWrite();
  const flow = usePushFlow();
  const blocked = pullBlocked(status);
  const pushBlocked = status.branch === null ? "HEAD is not on a branch" : status.pushRemoteLocal ? LOCAL_PUSH_REASON : null;
  const fetch = () => void write.run("Fetching", "git_fetch", { remote: null }, parseNothing);
  const pull = () =>
    void write.run(`Pulling from ${status.upstream ?? "the upstream"}`, "git_pull", {}, parsePullOutcome).then((r) => {
      if (r.ok) write.setNotice(pullNotice(r.value), r.value.kind === "diverged" ? "warn" : "ok");
    });
  const push = () => flow.push({ branch: status.branch, remote: null, track: false, label: pushingText(status) });
  return (
    <>
      <ActionButton small={false} onClick={fetch} title="Fetches every remote and removes remote branches that are gone there">
        Fetch
      </ActionButton>
      <ActionButton small={false} onClick={pull} disabled={blocked !== null} title={blocked ?? "Fast-forward only"}>
        Pull
      </ActionButton>
      <ActionButton small={false} tone="primary" onClick={push} disabled={pushBlocked !== null} title={pushBlocked ?? undefined}>
        {pushLabel(status)}
      </ActionButton>
    </>
  );
}
