import type { ReactNode } from "react";
import {
  ServerCog,
  AlertCircle,
  Archive,
  Briefcase,
  CirclePlus,
  CircleSlash,
  ArrowLeftRight,
  Cpu,
  FolderGit2,
  FolderInput,
  FoldVertical,
  GitCommitHorizontal,
  GitMerge,
  Play,
  Upload,
  Power,
  RefreshCw,
  ShieldCheck,
  Square,
  Workflow,
  type LucideIcon,
} from "lucide-react";
import { noticeLayout, type GitNoticeDetail, type NoticeEntry, type NoticeTopic, type SessionGitAction } from "../../../lib/agentSessions";
import type { EngineLinks } from "./EngineMessageCard";

const TOPIC_ICON: Record<NoticeTopic, LucideIcon> = {
  git: GitCommitHorizontal,
  gitStopped: AlertCircle,
  worktree: FolderGit2,
  problem: AlertCircle,
  launch: AlertCircle,
  permission: ShieldCheck,
  model: Cpu,
  agent: ArrowLeftRight,
  project: FolderInput,
  workType: Briefcase,
  stopped: Square,
  resumed: Play,
  ended: Power,
  compacted: FoldVertical,
  retry: RefreshCw,
  orchestrator: Workflow,
  archive: Archive,
  sessionStarted: CirclePlus,
  server: ServerCog,
  sessionDeclined: CircleSlash,
  sessionKept: CircleSlash,
};

/** A branch, commit or other git name, drawn as a small mono chip. */
export function GitChip({ children, muted = false }: { children: ReactNode; muted?: boolean }) {
  return (
    <span
      className={`inline-block max-w-full truncate align-middle font-mono text-[10.5px] leading-[16px] px-1.5 rounded bg-bg-sidebar border border-border-strong/40 ${muted ? "text-text-muted" : "text-text-base"}`}
    >
      {children}
    </span>
  );
}

const GIT_LABEL: Record<SessionGitAction, string> = {
  commit: "Committed",
  amend: "Amended",
  merge: "Merged",
  push: "Pushed",
};

/** The label of a card for a git action that did not finish. */
const GIT_STOPPED_LABEL: Record<SessionGitAction, string> = {
  commit: "Not committed",
  amend: "Not amended",
  merge: "Not merged",
  push: "Not pushed",
};

/** The icon of a git card, by action. */
const GIT_ICON: Record<SessionGitAction, LucideIcon> = {
  commit: GitCommitHorizontal,
  amend: GitCommitHorizontal,
  merge: GitMerge,
  push: Upload,
};

/** What a git card says after its label: the branches as chips. */
function GitBody({ git }: { git: GitNoticeDetail }) {
  const branch = git.branch === null ? "this session's branch" : <GitChip>{git.branch}</GitChip>;
  if (git.action === "merge") {
    return (
      <>
        {branch} into {git.into === null ? "the main branch" : <GitChip>{git.into}</GitChip>}
      </>
    );
  }
  if (git.action === "push") {
    return git.into === null ? (
      branch
    ) : (
      <>
        {branch} to <GitChip>{git.into}</GitChip>
      </>
    );
  }
  const what = git.action === "amend" ? "Changed the last commit" : null;
  if (git.branch === null) return <>{what}</>;
  return (
    <>
      {what === null ? "on" : `${what} on`} <GitChip>{git.branch}</GitChip>
    </>
  );
}

/** The uppercase label of a card. */
function cardLabel(entry: NoticeEntry): string {
  switch (entry.topic) {
    case "git":
      return GIT_LABEL[entry.git.action];
    case "gitStopped":
      return GIT_STOPPED_LABEL[entry.action];
    case "problem":
      return "Error";
    case "launch":
      return "Note";
    case "sessionStarted":
      return "Session started";
    case "sessionKept":
      return "Session kept";
    default:
      return "Worktree";
  }
}

/** The left edge and background of a card, then the colour of its label. */
function cardTone(entry: NoticeEntry): { edge: string; label: string } {
  switch (entry.topic) {
    case "problem":
      return { edge: "border-l-danger bg-danger/5", label: "text-danger" };
    case "gitStopped":
    case "sessionKept":
    case "launch":
      return { edge: "border-l-warning bg-warning/5", label: "text-warning" };
    case "git":
    case "sessionStarted":
      return { edge: "border-l-brand bg-bg-input", label: "text-brand" };
    default:
      return { edge: "border-l-border-strong bg-bg-input", label: "text-text-muted" };
  }
}

/**
 * A card for a notice about the work or a problem: a coloured left edge,
 * an uppercase label and the details. Git notices show their branches,
 * hash and note as chips and text; the others show their text as written.
 * A started or kept session has a button that opens it, until it is deleted.
 */
function NoticeCard({ entry, links }: { entry: NoticeEntry; links?: EngineLinks }) {
  const Icon = entry.topic === "git" ? GIT_ICON[entry.git.action] : TOPIC_ICON[entry.topic];
  const problem = entry.topic === "problem";
  const tone = cardTone(entry);
  return (
    <div
      role="note"
      aria-label={entry.topic === "git" ? entry.text : undefined}
      className={`flex items-start gap-2.5 rounded-md border border-border-strong/40 border-l-[3px] ${tone.edge} px-2.5 py-1.5 text-[12px]`}
    >
      <span className={`shrink-0 flex items-center gap-1.5 pt-px text-[10px] uppercase tracking-wider select-none ${tone.label}`}>
        <Icon size={12} />
        {cardLabel(entry)}
      </span>
      {entry.topic === "git" ? (
        <span className="flex min-w-0 flex-1 flex-wrap items-center gap-x-1.5 gap-y-1 text-text-base" aria-hidden>
          {entry.git.repository !== undefined && <GitChip>{entry.git.repository}</GitChip>}
          <GitBody git={entry.git} />
          {entry.git.hash !== null && <GitChip muted>{entry.git.hash}</GitChip>}
          {entry.git.note !== null && <span className="basis-full text-text-muted">{entry.git.note}</span>}
        </span>
      ) : (
        <span className={`min-w-0 flex-1 whitespace-pre-wrap break-words ${problem ? "text-danger" : "text-text-base"}`}>{entry.text}</span>
      )}
      {(entry.topic === "sessionStarted" || entry.topic === "sessionKept") && links?.exists(entry.sessionId) && (
        <button type="button" onClick={() => links.open(entry.sessionId)} className="shrink-0 text-[11px] text-brand hover:underline">
          Open session
        </button>
      )}
    </div>
  );
}

/** A divider for a change to the session: a short pill centred on a rule. */
function NoticeDivider({ entry }: { entry: NoticeEntry }) {
  const Icon = TOPIC_ICON[entry.topic];
  return (
    <div role="note" className="flex items-center gap-2.5 text-[11px] text-text-muted">
      <span aria-hidden className="h-px min-w-6 flex-1 bg-border-strong/40" />
      <span className="flex min-w-0 max-w-[85%] items-center gap-1.5 rounded-xl border border-border-strong/40 bg-bg-input px-2.5 py-0.5">
        <Icon size={11} className="shrink-0" />
        <span className="min-w-0 break-words text-center">{entry.text}</span>
      </span>
      <span aria-hidden className="h-px min-w-6 flex-1 bg-border-strong/40" />
    </div>
  );
}

/**
 * A line Automatic adds to the chat. Results of the work and problems are
 * cards; changes to the session are dividers. See `noticeLayout`.
 * `links` opens a session a notice is about; without it there is no button.
 */
export default function NoticeLine({ entry, links }: { entry: NoticeEntry; links?: EngineLinks }) {
  return noticeLayout(entry.topic) === "card" ? <NoticeCard entry={entry} links={links} /> : <NoticeDivider entry={entry} />;
}
