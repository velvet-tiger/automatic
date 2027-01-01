import { useCallback, useState, type ReactNode } from "react";
import { AlertCircle, CheckCircle2, GitBranch, Loader2 } from "lucide-react";
import { parseGitStatus, parseGitTrust } from "../../../workspace/projects/git/gitTypes";
import { branchText } from "../../../workspace/projects/git/logic";
import { PushFlowProvider, PushPanel, usePushFlow } from "../../../workspace/projects/git/NetworkActions";
import { RepositoryProvider } from "../../../workspace/projects/git/repository";
import { TrustNotice } from "../../../workspace/projects/git/TrustNotice";
import { readValue, useGitRead } from "../../../workspace/projects/git/useGitRead";
import { GitWriteProvider, useGitWrite } from "../../../workspace/projects/git/useGitWrite";
import { pushingText, pushLabel } from "../../../workspace/projects/git/writeLogic";
import { Act, Actions } from "../rail/ui";
import type { SessionGit, SessionGitOrigin } from "./SessionGit";
import { SessionCommitBox, SessionGitResult, SessionMergePanel } from "./SessionGitPanels";
import { railGitBlocks, sessionPush, type GitTask } from "./sessionGitLogic";

/**
 * Commit, Commit manually…, Merge… and one Push per repository, for a
 * session that works on several. Commit and Merge cover them all. A push
 * sends one repository's branch to its own remote. Merge is left out for a
 * session in the project folder, which has no branch of its own to merge.
 */
export function RepositoriesGitActions({ git, origin, primary, extra }: { git: SessionGit; origin: SessionGitOrigin; primary: GitTask; extra?: ReactNode }) {
  const write = useGitWrite();
  const [open, setOpen] = useState<"commit" | "merge" | null>(null);
  const toggle = (panel: "commit" | "merge") => setOpen((current) => (current === panel ? null : panel));
  const close = () => setOpen(null);
  const { askCommit, askMerge } = git;
  const running = write.running === null ? null : `Wait for "${write.running}" to finish`;
  const nothing = git.repositories.every((r) => r.uncommitted === 0) ? "Nothing to commit" : null;
  const askBlock = nothing ?? (askCommit === null ? "The agent cannot take a message right now" : null);
  return (
    <div className="space-y-1.5">
      <Actions>
        <Act
          asksAgent
          primary={primary === "commit"}
          onClick={() => {
            close();
            askCommit?.();
          }}
          disabled={askBlock !== null}
          title={askBlock ?? "Asks the agent to commit this session's changes in each repository"}
        >
          Commit
        </Act>
        <Act onClick={() => toggle("commit")} disabled={running !== null} title={running ?? undefined} aria-expanded={open === "commit"}>
          Commit manually…
        </Act>
        {git.inSet && (
          <Act primary={primary === "merge"} onClick={() => toggle("merge")} disabled={running !== null} title={running ?? undefined} aria-expanded={open === "merge"}>
            Merge to {git.mainBranch ?? "main branches"}…
          </Act>
        )}
        {extra}
      </Actions>
      <div className="px-2 space-y-1.5">
        {open === "commit" && (
          <SessionCommitBox
            origin={origin}
            onAsk={
              askCommit === null
                ? undefined
                : () => {
                    close();
                    askCommit();
                  }
            }
            onDone={close}
          />
        )}
        {open === "merge" && (
          <SessionMergePanel
            origin={origin}
            onAsk={
              askMerge === null
                ? undefined
                : (note) => {
                    close();
                    askMerge(note);
                  }
            }
            onDone={close}
          />
        )}
        <SessionGitResult origin={origin} />
        <ul aria-label="Repositories" className="divide-y divide-border-strong/40 rounded-md border border-border-strong/40">
          {git.repositories.map(({ name }) => (
            <RepositoryProvider key={name} name={name}>
              <RepositoryPush git={git} name={name} primary={primary === "push"} />
            </RepositoryProvider>
          ))}
        </ul>
      </div>
    </div>
  );
}

/** One repository's branch and its Push, with its own trust and results. */
function RepositoryPush({ git, name, primary }: { git: SessionGit; name: string; primary: boolean }) {
  const { projectKey, sessionId, version, changed } = git;
  const args = { project: projectKey, session: sessionId };
  const identity = `${projectKey}\n${sessionId}`;
  const statusRead = useGitRead("git_status", args, parseGitStatus, identity, version);
  const trustRead = useGitRead("git_trust", args, parseGitTrust, identity, version);
  const status = readValue(statusRead);
  const trust = readValue(trustRead);
  const onChanged = useCallback(() => changed(), [changed]);
  const failed = statusRead.status === "failed" ? statusRead.error : trustRead.status === "failed" ? trustRead.error : null;
  return (
    <li aria-label={name} className="space-y-1.5 px-2 py-1.5 text-[11px]">
      <GitWriteProvider project={projectKey} session={sessionId} canWrite={trust?.trusted === true} onChanged={onChanged}>
        <PushFlowProvider>
          <PushRow name={name} status={status} trusted={trust?.trusted ?? null} primary={primary} />
          {failed !== null && <p className="text-danger">Could not read {name}: {failed}</p>}
          {trust !== null && !trust.trusted && (
            <TrustNotice project={projectKey} session={sessionId} trust={trust} onTrusted={git.reread} area={name} className="" />
          )}
          <PushPanel projectKey={projectKey} session={sessionId} className="" />
          <PushResult />
        </PushFlowProvider>
      </GitWriteProvider>
    </li>
  );
}

function PushRow({ name, status, trusted, primary }: { name: string; status: ReturnType<typeof parseGitStatus>; trusted: boolean | null; primary: boolean }) {
  const write = useGitWrite();
  const flow = usePushFlow();
  const block = railGitBlocks({ trusted, running: write.running, status, mergeBlock: null }).push;
  const push = () => {
    if (status === null) return;
    flow.push({ ...sessionPush(status), remote: null, label: `${pushingText(status)} in ${name}` });
  };
  return (
    <div className="flex items-center gap-2">
      <span className="font-mono text-text-base">{name}</span>
      {status !== null && (
        <span className="inline-flex min-w-0 items-center gap-1 text-text-muted">
          <GitBranch size={11} className="shrink-0" aria-hidden="true" />
          <span className="truncate font-mono">{branchText(status)}</span>
        </span>
      )}
      <span className="flex-1" />
      <Act primary={primary} onClick={push} disabled={block !== null} title={block ?? undefined} aria-label={`Push ${name}`}>
        {status === null ? "Push" : pushLabel(status)}
      </Act>
    </div>
  );
}

/** What the repository's own push is doing, or did. */
function PushResult() {
  const write = useGitWrite();
  if (write.running !== null) {
    return (
      <p role="status" className="flex items-center gap-1.5 text-text-muted">
        <Loader2 size={11} className="animate-spin" aria-hidden="true" />
        {write.running}…
      </p>
    );
  }
  if (write.error !== null) {
    return (
      <p role="alert" className="flex items-start gap-1.5 text-text-base">
        <AlertCircle size={12} className="mt-0.5 shrink-0 text-danger" aria-hidden="true" />
        <span className="min-w-0 whitespace-pre-wrap break-words">{write.error}</span>
      </p>
    );
  }
  if (write.notice === null) return null;
  return (
    <p role="status" className="flex items-start gap-1.5 text-text-base">
      <CheckCircle2 size={12} className="mt-0.5 shrink-0 text-success" aria-hidden="true" />
      <span className="min-w-0 break-words">{write.notice.text}</span>
    </p>
  );
}
