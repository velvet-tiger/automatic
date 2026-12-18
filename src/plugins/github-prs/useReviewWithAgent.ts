import { useState } from "react";
import {
  canStartWith,
  enabledAgentFor,
  knownPlan,
  setupFor,
  lastPickLayer,
  listAgents,
  listModels,
  PROMPT_PENDING_NOTICE,
  resolveStart,
  sendPrompt,
  startingChoice,
  startSession,
  trustWorktree,
  type FolderTrust,
  type PermissionMode,
  type ModelOption,
  type SessionWorktree,
} from "../../lib/agentSessions";
import { useSessionStartLayers } from "../../lib/sessionDefaultsSetting";
import { useAgentSessions } from "../../pages/utilities/agent-sessions/AgentSessionsProvider";
import { fitsExternalRef, reviewPrompt, reviewRef, reviewTitle } from "./logic";
import { createReviewWorktree, type ProjectTag, type PullDetail } from "./types";

/**
 * "Review with agent": make a worktree at the pull request's head, ask for
 * trust when its settings need it, start a session there with the new
 * session defaults, send the review prompt, and open the session. The
 * session is titled and tagged with the pull request (`reviewTitle`,
 * `reviewRef`), so the Pull Requests page can list it.
 *
 * The worktree is kept when a later step fails, so trying again reuses it.
 * The session always starts in Plan mode, which changes nothing without the
 * user, because the pull request's files may try to steer the agent. That
 * mode is not saved as the project's last pick.
 */
/**
 * The permission mode of every review session. Plan reads and reports
 * without changing files, for Claude and Codex alike.
 */
export const REVIEW_MODE: PermissionMode = "plan";

export function useReviewWithAgent(onOpenSession: (projectKey: string) => void) {
  const layers = useSessionStartLayers();
  const { open, refreshSessions } = useAgentSessions();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  /** The trust the user must review before the session starts. */
  const [review, setReview] = useState<FolderTrust | null>(null);
  /** The worktree made for a pull request, with the pull request it holds. */
  const [made, setMade] = useState<{ id: string; pull: PullDetail; tag: ProjectTag; worktree: SessionWorktree } | null>(
    null,
  );

  const idOf = (pull: PullDetail) => `${pull.repo}#${pull.number}@${pull.headRefOid}`;

  const startIn = async (pull: PullDetail, tag: ProjectTag, worktree: SessionWorktree) => {
    const agents = await listAgents();
    // An agent turned off in Settings > Coding agents gives way to the first one that is on.
    const start = resolveStart([lastPickLayer(tag.key), ...layers]);
    const agent = enabledAgentFor(agents, start.agent);
    if (agent === null) {
      throw new Error("Every coding agent is turned off. Turn one on in Settings > Coding agents.");
    }
    // The default plan belongs to the default agent; a removed one gives way to the Default plan.
    const plan = knownPlan(agents, agent, agent === start.agent ? (start.plan ?? null) : null);
    const setup = setupFor(agents, agent, plan);
    if (!setup || !canStartWith(setup)) {
      throw new Error(setup?.message ?? `The ${agent} CLI is not ready. Check Agent Sessions for the fix.`);
    }
    const models: ModelOption[] = await listModels(agent, plan).catch((e: unknown) => {
      console.warn(`[github-prs] could not list the ${agent} models`, e);
      return [];
    });
    const choice = startingChoice(tag.key, agent, models, layers);
    const mode: PermissionMode = REVIEW_MODE;
    const id = await startSession(
      tag.key,
      agent,
      choice,
      mode,
      { folder: worktree.folder, branch: worktree.branch },
      plan,
      // A reference over the backend's limit is left out, so the start
      // still works. The review branch still links the session to the pull request.
      { title: reviewTitle(pull), externalRef: fitsExternalRef(reviewRef(pull)) },
    );
    const problems: string[] = [];
    if (worktree.warnings.length > 0) problems.push(`The worktree was created, but: ${worktree.warnings.join(" ")}`);
    try {
      if ((await sendPrompt(id, reviewPrompt(pull), [])) === "pending") problems.push(PROMPT_PENDING_NOTICE);
    } catch (e: unknown) {
      problems.push(`The session started, but the review request was not sent: ${String(e)}`);
    }
    setNotice(problems.length > 0 ? problems.join("\n") : null);
    setMade(null);
    await refreshSessions();
    await open(id);
    onOpenSession(tag.key);
  };

  const run = async (action: () => Promise<void>) => {
    setError(null);
    setBusy(true);
    try {
      await action();
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  /** Start the review of `pull` in `tag`'s project. */
  const reviewWithAgent = (pull: PullDetail, tag: ProjectTag) =>
    run(async () => {
      const id = idOf(pull);
      const worktree =
        made && made.id === id && made.tag.key === tag.key
          ? made.worktree
          : await createReviewWorktree(tag, pull);
      setMade({ id, pull, tag, worktree });
      if (worktree.trust.trusted) {
        await startIn(pull, tag, worktree);
      } else {
        setReview(worktree.trust);
      }
    });

  /**
   * The user trusted the worktree: start the review of the pull request the
   * worktree was made for, never another one shown since.
   */
  const trustAndStart = () =>
    run(async () => {
      if (!made || !review) return;
      await trustWorktree(made.tag.key, made.worktree.folder, review.fingerprint);
      setReview(null);
      await startIn(made.pull, made.tag, made.worktree);
    });

  return {
    busy,
    error,
    notice,
    review,
    reviewWithAgent,
    trustAndStart,
    cancelTrust: () => setReview(null),
    clearMessages: () => {
      setError(null);
      setNotice(null);
    },
  };
}
