import { uiText } from "../../../../lib/i18n";
import { useId, type ReactNode } from "react";
import { GitBranch } from "lucide-react";
import type { CodeBlockRenderer } from "../../../../components/MarkdownPreview";
import { isRunnableShellLang, shellBlockCommand } from "../../../../lib/terminal";
import { PushFlowProvider } from "../../../workspace/projects/git/NetworkActions";
import { useOptionalSessionGit, type SessionGit } from "./SessionGit";
import { SessionGitActions } from "./SessionGitActions";
import { gitTaskMarker, parsePushCommand, pushMatchesSession, type GitTask } from "./sessionGitLogic";

/** What each git step does, for the card's label and the note shown without the Git plugin. */
const TASK_TEXT: Record<GitTask, string> = {
  commit: "Commit the session's changes",
  merge: "Merge this branch into the main branch",
  push: "Push this branch",
};

/**
 * Draws a fenced block in an agent's reply as a git card while the
 * session's direct git actions are on (the Git plugin). Use it as the
 * chat's `renderCodeBlock` for the one reply whose card keeps its buttons.
 * It is a plain function, so it is stable and never re-renders the
 * transcript.
 */
export const renderSessionCodeBlock: CodeBlockRenderer = ({ lang, code }, fallback) => (
  <SessionCodeBlock lang={lang} code={code} fallback={fallback} live />
);

/**
 * Draws a git card block as a one-line note, for every other reply. The
 * Next Step bar and the rail carry the live buttons, so an older card
 * would repeat them and act on git state that has since changed.
 */
export const renderPastSessionCodeBlock: CodeBlockRenderer = ({ lang, code }, fallback) => (
  <SessionCodeBlock lang={lang} code={code} fallback={fallback} live={false} />
);

/**
 * An `automatic-git` block becomes a card for its step. It becomes a
 * one-line note instead when `live` is false, or with no direct git
 * actions (the plugin is off, or the view has none), so the marker never
 * shows as code. When `live`, a shell block that is exactly a push of the
 * session's own branch also becomes a Push card. Every other block, and a
 * push block while the status is read, keeps `fallback`.
 */
export function SessionCodeBlock({ lang, code, fallback, live }: { lang: string; code: string; fallback: ReactNode; live: boolean }) {
  const git = useOptionalSessionGit();
  const task = gitTaskMarker(lang, code);
  if (task !== null) return git === null || !live ? <GitTaskNote task={task} /> : <GitTaskCard git={git} task={task} command={null} />;
  if (!live || git === null || git.status === null || !isRunnableShellLang(lang)) return fallback;
  const block = shellBlockCommand(lang, code);
  if (block.kind !== "line") return fallback;
  const push = parsePushCommand(block.command);
  if (push === null || !pushMatchesSession(push, git.status)) return fallback;
  return <GitTaskCard git={git} task="push" command={block.command} />;
}

/**
 * The session's Commit, Merge and Push buttons, with `task` in the brand
 * colour. `command` is the shell command the card stands in for, shown so
 * the user sees what the agent wrote. Each card shows its own results.
 */
function GitTaskCard({ git, task, command }: { git: SessionGit; task: GitTask; command: string | null }) {
  const id = useId();
  const branch = git.status?.branch ?? null;
  return (
    <div role="group" aria-label={`Git: ${TASK_TEXT[task]}`} className="mt-2 mb-4 bg-bg-input border border-border-strong/40 rounded-md px-2 pt-2 pb-1">
      <div className="flex items-center gap-1.5 px-2 select-none text-[10px] text-text-muted uppercase tracking-wider">
        <GitBranch size={12} aria-hidden="true" />
        <span>Git</span>
        {branch !== null && <span className="font-mono normal-case tracking-normal truncate">{branch}</span>}
      </div>
      <p className="px-2 pt-1.5 text-[12px] text-text-base">
        {TASK_TEXT[task]}.
        {command !== null && (
          <span className="text-text-muted">
            {" "}
            {uiText("The agent wrote")} <code className="font-mono text-[11px]">{command}</code>{uiText(". Push runs it through Automatic's checks.")}
          </span>
        )}
      </p>
      <PushFlowProvider>
        <SessionGitActions git={git} origin={`chat:${id}`} primary={task} />
      </PushFlowProvider>
    </div>
  );
}

/** The step, as a line of text, where the chat has no git buttons. */
function GitTaskNote({ task }: { task: GitTask }) {
  return (
    <p className="my-2 flex items-center gap-1.5 text-[13px] text-text-muted">
      <GitBranch size={13} aria-hidden="true" />
      {uiText("Git step:")} {TASK_TEXT[task].toLowerCase()}.
    </p>
  );
}
