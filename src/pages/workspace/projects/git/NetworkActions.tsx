import { uiText } from "../../../../lib/i18n";
import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";
import { ChevronDown } from "lucide-react";
import { FooterSelect } from "../../../../components/FooterSelect";
import { parseNothing, parsePullOutcome, parsePushOutcome, parseRemotes, type GitStatus, type PullMode, type PullOutcome, type PushOutcome } from "./gitTypes";
import { shortHash } from "./logic";
import { readValue, useGitRead } from "./useGitRead";
import { useGitWrite, type GitWrite } from "./useGitWrite";
import { ActionButton, RowMenu } from "./writeParts";
import { commitsText, pullBlocked, pullNotice, pullWarns, pushBlockText, pushedNotice, pushingText, pushLabel, strandText } from "./writeLogic";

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
      <div role="alertdialog" aria-label={uiText("Choose a remote")} className={`${className} space-y-2 rounded-lg border border-border-strong/40 bg-bg-sidebar px-3 py-2 text-[12px]`}>
        <p className="text-text-base">
          {uiText("This repository has more than one remote and none is the default. Which one should")} <span className="font-mono">{branch}</span> {uiText("go to? It will track the branch there.")}
        </p>
        {known !== null && left.length > 0 && (
          <p className="text-[11px] text-text-muted">
            {uiText("Not offered:")} {left.map((name) => `${name} (${blocked.get(name) ?? "Automatic could not read it."})`).join(" ")}
          </p>
        )}
        {read.status === "failed" && <p className="text-[11px] text-danger">{uiText("Could not read the remotes:")} {read.error}</p>}
        <div className="flex items-center gap-2 justify-end">
          {pushable.length > 0 && <RemotePicker remotes={pushable} value={remote} onChange={(next) => setStep({ ...step, remote: next })} />}
          <button type="button" onClick={() => setStep(null)} className={PLAIN_BUTTON}>
            {uiText("Cancel")}
          </button>
          <ActionButton tone="primary" onClick={() => flow.push({ ...step.ask, remote, track: true })} disabled={remote === ""}>
            {uiText("Push")}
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
      <div role="alertdialog" aria-label={uiText("Rebase would unmerge branches")} className={`${className} space-y-2 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-[12px] text-text-base`}>
        <p>
          <b>{uiText("The rebase did not start.")}</b> {strandText(outcome.branches, outcome.total, step.branch)}
        </p>
        <div className="flex justify-end gap-2">
          <button type="button" onClick={() => setStep(null)} className={PLAIN_BUTTON}>
            {uiText("Cancel")}
          </button>
          <button type="button" onClick={() => again("merge", false)} className={PLAIN_BUTTON}>
            {uiText("Pull with merge")}
          </button>
          <ActionButton tone="danger" onClick={() => again("rebase", true)}>
            {uiText("Rebase anyway")}
          </ActionButton>
        </div>
      </div>
    );
  }
  const { outcome } = step;
  const where = `${outcome.remote}/${outcome.target}`;
  const more = outcome.total - outcome.commits.length;
  return (
    <div role="alertdialog" aria-label={uiText("Push refused")} className={`${className} space-y-2 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-[12px] text-text-base`}>
      <p>
        <b>{uiText("The push was refused.")}</b> <span className="font-mono">{where}</span> {uiText("has")} {commitsText(outcome.total)} {uiText("that this branch does not have. Pull them first, or push anyway to replace them.")}
      </p>
      {step.confirming ? (
        <>
          <p>{uiText("Pushing anyway removes these commits from")} {where}:</p>
          <ul aria-label={uiText("Commits that would be removed")} className="rounded-md border border-border-strong/40 bg-bg-input">
            {outcome.commits.map((c) => (
              <li key={c.hash} className="flex gap-2 px-2 py-1 border-b border-border-strong/40 last:border-b-0">
                <span className="font-mono text-text-muted">{shortHash(c.hash)}</span>
                <span className="min-w-0 flex-1 truncate">{c.subject}</span>
                <span className="text-text-muted">{c.author}</span>
              </li>
            ))}
            {more > 0 && <li className="px-2 py-1 text-text-muted">{uiText("and")} {commitsText(more)} {uiText("more")}</li>}
          </ul>
          <p className="text-[11px] text-text-muted">{uiText("It replaces them only if")} {where} {uiText("has not changed since Automatic checked it.")}</p>
          <div className="flex justify-end gap-2">
            <button type="button" onClick={() => setStep(null)} className={PLAIN_BUTTON}>
              {uiText("Cancel")}
            </button>
            <ActionButton tone="danger" onClick={() => flow.replace(step.ask, outcome.expected)}>
              {uiText("Push anyway")}
            </ActionButton>
          </div>
        </>
      ) : (
        <div className="flex justify-end gap-2">
          <button type="button" onClick={() => setStep(null)} className={PLAIN_BUTTON}>
            {uiText("Close")}
          </button>
          <ActionButton tone="danger" onClick={() => setStep({ ...step, confirming: true })}>
            {uiText("Push anyway…")}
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

/** The header's Fetch, Pull and Push buttons. They are off while the folder is not trusted and while any git action runs. */
export function HeaderActions({ status }: { status: GitStatus }) {
  const write = useGitWrite();
  const flow = usePushFlow();
  const blocked = pullBlocked(status);
  const pushBlocked = status.branch === null ? "HEAD is not on a branch" : pushBlockText(status.pushBlock);
  const fetch = () => void write.run("Fetching", "git_fetch", { remote: null }, parseNothing);
  const from = status.upstream ?? "the upstream";
  const pullWith = (mode: PullMode) => runPull(write, mode, status.branch ?? "the current branch", from, false, flow.setStep);
  const pull = () => pullWith("fastForward");
  const push = () => flow.push({ branch: status.branch, remote: null, track: false, label: pushingText(status) });
  return (
    <>
      <ActionButton small={false} onClick={fetch} title={uiText("Fetches every remote and removes remote branches that are gone there")}>
        {uiText("Fetch")}
      </ActionButton>
      <span className="inline-flex items-center">
        <ActionButton small={false} className="rounded-r-none" onClick={pull} disabled={blocked !== null} title={blocked ?? uiText("Fast-forward only")}>
          {uiText("Pull")}
        </ActionButton>
        <RowMenu
          label={uiText("Pull options")}
          className="rounded-l-none border-l-0"
          trigger={<ChevronDown size={13} aria-hidden="true" />}
          items={[
            { label: uiText("Pull, fast-forward only"), onSelect: pull, write: true, disabledReason: blocked ?? undefined },
            { label: uiText("Pull with merge"), onSelect: () => pullWith("merge"), write: true, disabledReason: blocked ?? undefined },
            { label: uiText("Pull with rebase"), onSelect: () => pullWith("rebase"), write: true, disabledReason: blocked ?? undefined },
          ]}
        />
      </span>
      <ActionButton small={false} tone="primary" onClick={push} disabled={pushBlocked !== null} title={pushBlocked ?? undefined}>
        {pushLabel(status)}
      </ActionButton>
    </>
  );
}
