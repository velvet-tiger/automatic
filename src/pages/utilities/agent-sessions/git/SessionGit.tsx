import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { parseGitStatus, parseGitTrust, type GitStatus, type GitTrustState } from "../../../workspace/projects/git/gitTypes";
import { readValue, useGitRead } from "../../../workspace/projects/git/useGitRead";
import { GitWriteProvider } from "../../../workspace/projects/git/useGitWrite";
import { hasChanges } from "../../../workspace/projects/git/writeLogic";
import { useOptionalRail } from "../rail/RailContext";

/**
 * Direct git actions for one agent session, while the Git plugin is on.
 * They run in the worktree Automatic made for the session, else the
 * project folder; the backend picks the folder from the session's record.
 */
export interface SessionGit {
  projectKey: string;
  sessionId: string;
  /**
   * The repositories the session works on, when it works on several. Empty
   * for one checkout. With several, `status` and `trust` stay null: each
   * repository has its own, which its part of a panel reads.
   */
  repositories: readonly SessionGitRepository[];
  /** The session runs in its own folder of worktrees, whose branches can merge. False for a session in the project folder. */
  inSet: boolean;
  /** The checkout's status. Null while it is read, or when it is not a repository. */
  status: GitStatus | null;
  /** Why the status could not be read. Null when it was. */
  statusError: string | null;
  /** Whether git actions may run there, and what they would run. Null while it is read. */
  trust: GitTrustState | null;
  /** Read the status and trust again. */
  reread: () => void;
  /** Call after a git action that ran outside the session's own `GitWriteProvider`, so everything reads again. */
  changed: () => void;
  /** Goes up each time the session's git state should be read again, for reads of its own. */
  version: number;
  /**
   * Files that were already changed when the session started, from the
   * Next Step bar's last read. Null before the bar has read them.
   */
  beforeSession: readonly string[] | null;
  /** The branch the session's work merges into, from the Next Step bar's last read. Null before it. */
  mainBranch: string | null;
  /** Where the last git action started, so its result shows there only. */
  origin: SessionGitOrigin | null;
  /** Record that a git action starts at `origin`. */
  claim: (origin: SessionGitOrigin) => void;
  /** Open the project's Git area. Null where the view has no way to open it. */
  openGitArea: (() => void) | null;
  /**
   * Ask the agent to commit the session's changes. Null while the agent
   * cannot take a message, or before the session's changes are read.
   */
  askCommit: (() => void) | null;
  /**
   * Ask the agent to merge the session's branch into the main branch,
   * with `note` added when the merge preview knows something the agent
   * should hear. Null while the agent cannot take a message, or before
   * the session's changes are read.
   */
  askMerge: ((note: string | null) => void) | null;
}

/** One repository of a session that works on several, from the Next Step bar's last read. */
export interface SessionGitRepository {
  name: string;
  /** Files that were already changed when the session started. Null before the bar has read them. */
  beforeSession: readonly string[] | null;
  /** Files with changes of the session's that are not committed. */
  uncommitted: number;
}

const ONE_CHECKOUT: readonly SessionGitRepository[] = [];

/**
 * The places a session's git action can start: the Next Step bar, the
 * rail, or one git card in the chat, named by its own id so its result
 * shows on that card only.
 */
export type SessionGitOrigin = "bar" | "rail" | `chat:${string}`;

const SessionGitContext = createContext<SessionGit | null>(null);

/** The session's direct git actions, or null while the Git plugin is off. */
export function useOptionalSessionGit(): SessionGit | null {
  return useContext(SessionGitContext);
}

/**
 * Provides the session's direct git actions while `enabled`, which is the
 * Git plugin being on for a known project. Off, it reads nothing and
 * provides null, so every caller keeps its old behaviour. It always
 * renders the same tree, so turning it on does not remount the session.
 *
 * After each git action it reads the session's git state again, tells the
 * rail to read its git history again, and calls `onChanged`, which reads
 * the Next Step bar again. It also reads again when a turn ends.
 */
export function SessionGitProvider({
  enabled,
  projectKey,
  sessionId,
  repositories = ONE_CHECKOUT,
  inSet = false,
  turnActive,
  beforeSession = null,
  mainBranch = null,
  openGitArea,
  askCommit = null,
  askMerge = null,
  onChanged,
  children,
}: {
  enabled: boolean;
  projectKey: string;
  sessionId: string;
  /** See {@link SessionGit.repositories}. */
  repositories?: readonly SessionGitRepository[];
  /** See {@link SessionGit.inSet}. */
  inSet?: boolean;
  /** The agent is working on a turn. The state is read again when it ends. */
  turnActive: boolean;
  /** See {@link SessionGit.beforeSession}. */
  beforeSession?: readonly string[] | null;
  /** See {@link SessionGit.mainBranch}. */
  mainBranch?: string | null;
  openGitArea?: () => void;
  /** See {@link SessionGit.askCommit}. */
  askCommit?: (() => void) | null;
  /** See {@link SessionGit.askMerge}. */
  askMerge?: ((note: string | null) => void) | null;
  onChanged: () => void;
  children: ReactNode;
}) {
  const [version, setVersion] = useState(0);
  const reread = useCallback(() => setVersion((v) => v + 1), []);
  const [origin, claim] = useState<SessionGitOrigin | null>(null);
  const rail = useOptionalRail();
  const railRefresh = rail?.refresh;
  const changed = useCallback(() => {
    reread();
    railRefresh?.();
    onChanged();
  }, [reread, railRefresh, onChanged]);

  // The agent may commit or change files during a turn.
  const wasActive = useRef(turnActive);
  useEffect(() => {
    if (wasActive.current && !turnActive) reread();
    wasActive.current = turnActive;
  }, [turnActive, reread]);

  const args = { project: projectKey, session: sessionId };
  const identity = `${projectKey}\n${sessionId}`;
  const readsOne = enabled && repositories.length === 0;
  const statusRead = useGitRead(readsOne ? "git_status" : null, args, parseGitStatus, identity, version);
  const trustRead = useGitRead(readsOne ? "git_trust" : null, args, parseGitTrust, identity, version);
  const status = readsOne ? readValue(statusRead) : null;
  const trust = readsOne ? readValue(trustRead) : null;
  const statusError = readsOne && statusRead.status === "failed" ? statusRead.error : null;

  const value = useMemo<SessionGit | null>(
    () =>
      enabled
        ? { projectKey, sessionId, repositories, inSet, changed, status, statusError, trust, reread, version, beforeSession, mainBranch, origin, claim, openGitArea: openGitArea ?? null, askCommit, askMerge }
        : null,
    [enabled, projectKey, sessionId, repositories, inSet, changed, status, statusError, trust, reread, version, beforeSession, mainBranch, origin, openGitArea, askCommit, askMerge],
  );

  return (
    <SessionGitContext.Provider value={value}>
      <GitWriteProvider
        project={projectKey}
        session={sessionId}
        canWrite={enabled && trust?.trusted === true}
        dirty={status !== null && hasChanges(status)}
        onChanged={changed}
      >
        {children}
      </GitWriteProvider>
    </SessionGitContext.Provider>
  );
}
