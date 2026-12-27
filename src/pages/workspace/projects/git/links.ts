import type { SessionRepository } from "../../../../lib/agentSessions";
import type { AgentRequest } from "./useAskAgent";

/**
 * Where the Git area can send the user outside itself. Each link is
 * missing while its feature is off.
 */

/** A session the Git area can link a branch to. */
export interface SessionLink {
  id: string;
  /** The folder the session runs in. */
  folder: string;
  /** The branch of the worktree Automatic made for the session, if any. */
  worktreeBranch: string | null;
  /** The repositories it works on, when it works on several. Each has its own folder and branch. */
  repositories?: readonly SessionRepository[];
  updatedAt: string;
}

export interface GitLinks {
  /** The project's sessions. Missing while agents are off. */
  sessions?: readonly SessionLink[];
  /** Open one session. Missing while agents are off. */
  openSession?: (sessionId: string) => void;
  /** Open the project's Pull Requests area. Missing while the GitHub plugin is off. */
  openPulls?: () => void;
  /**
   * Start an agent session in the project's folder with a first message,
   * then open it. Resolves with a note when the message is still waiting,
   * and rejects with the reason it could not start. Missing while agents
   * are off.
   */
  askAgent?: (request: AgentRequest) => Promise<string | null>;
}

function sameFolder(a: string, b: string): boolean {
  const trim = (p: string) => p.replace(/[\\/]+$/, "");
  return trim(a) === trim(b);
}

/**
 * The session working on `branch` in `worktree`: one whose worktree branch
 * is `branch`, else one that runs in `worktree`. The most recently updated
 * wins. Null when there is none.
 */
export function sessionForBranch(sessions: readonly SessionLink[], branch: string, worktree: string | null): SessionLink | null {
  const matches = sessions.filter((s) => s.worktreeBranch === branch || (worktree !== null && sameFolder(s.folder, worktree)));
  if (matches.length === 0) return null;
  return [...matches].sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))[0]!;
}

/** Opens the session working on `branch` in `worktree`. Null when there is none, or while agents are off. */
export function branchSessionOpener(links: GitLinks, branch: string, worktree: string | null): (() => void) | null {
  const { sessions, openSession } = links;
  if (sessions === undefined || openSession === undefined) return null;
  const session = sessionForBranch(sessions, branch, worktree);
  return session === null ? null : () => openSession(session.id);
}

/**
 * `links` for the repository `name` of a project folder that holds several.
 * Only sessions that work in it are linked, since two repositories can have
 * a branch of the same name, and a request to the agent says which
 * repository it is about.
 */
export function linksForRepository(links: GitLinks, name: string): GitLinks {
  const { sessions, askAgent } = links;
  return {
    ...links,
    ...(sessions === undefined ? {} : { sessions: sessions.flatMap((s) => sessionInRepository(s, name)) }),
    ...(askAgent === undefined
      ? {}
      : { askAgent: (request) => askAgent({ ...request, prompt: `This is about the git repository in the folder ${JSON.stringify(name)} of this project. Run git there.\n\n${request.prompt}` }) }),
  };
}

/**
 * `session` as a session of the repository `name` alone, or nothing when it
 * does not work there. A session in the project folder lists every
 * repository, but has no worktree of its own in them, so it links none.
 */
function sessionInRepository(session: SessionLink, name: string): SessionLink[] {
  const own = session.repositories?.find((r) => r.name === name);
  if (own?.branch) return [{ ...session, folder: own.folder, worktreeBranch: own.branch }];
  return worksInRepository(session, name) ? [session] : [];
}

/** Whether `session` runs in a worktree of the repository `name`. */
function worksInRepository(session: SessionLink, name: string): boolean {
  return session.folder.replace(/\\/g, "/").includes(`/.automatic/worktrees/${name}/`);
}
