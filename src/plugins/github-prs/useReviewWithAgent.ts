import {
  canStartWith,
  DEFAULT_MODE,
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
  worktreeTrust,
  type PermissionMode,
  type ModelOption,
  type SessionWorktree,
} from "../../lib/agentSessions";
import { useSessionStartLayers } from "../../lib/sessionDefaultsSetting";
import { useAgentSessions } from "../../pages/utilities/agent-sessions/AgentSessionsProvider";
import { fitsExternalRef, fixPrompt, fixTitle, reviewPrompt, reviewRef, reviewTitle } from "./logic";
import { reviewRun, updateReviewRun, useReviewRun, type ReviewRun, type ReviewStep } from "./reviewStore";
import { createReviewWorktree, type ProjectTag, type PullDetail, type PullPurpose } from "./types";

/**
 * "Review with agent": make a worktree at the pull request's head, ask for
 * trust when its settings need it, start a session there with the new
 * session defaults, send the review prompt, and open the session. The
 * session is titled and tagged with the pull request (`reviewTitle`,
 * `reviewRef`), so the Pull Requests page can list it.
 *
 * The run's state lives in the review store under `key` (see
 * `reviewKey`), so it outlives the pane: a run still going, or a trust
 * review still waiting, shows again when the pane comes back. The
 * worktree is kept when a later step fails, so trying again reuses it.
 * The session always starts in Plan mode, which changes nothing without the
 * user, because the pull request's files may try to steer the agent. That
 * mode is not saved as the project's last pick.
 *
 * With `purpose` "fix", the same steps back "Fix with agent": the worktree
 * is the pull request's fix worktree, and the session is titled
 * `fixTitle` and asked to merge the base branch, resolve the conflicts and
 * push (`fixPrompt`). It must change files, so it starts in Ask or Accept
 * edits (`fixMode`): every command still needs the user's approval.
 */
/**
 * The permission mode of every review session. Plan reads and reports
 * without changing files, for Claude and Codex alike.
 */
export const REVIEW_MODE: PermissionMode = "plan";

/**
 * The permission mode of a fix session: Ask, or Accept edits when that is
 * the new session default. The worktree holds the pull request's files,
 * which may try to steer the agent, so the agent must ask before it runs
 * any command, the project's checks and the push included. Plan cannot
 * resolve conflicts, and Auto and Allow all would run commands unasked.
 */
export function fixMode(defaultMode: PermissionMode): PermissionMode {
  return defaultMode === "acceptEdits" ? "acceptEdits" : DEFAULT_MODE;
}

export function useReviewWithAgent(
  key: string,
  onOpenSession: (projectKey: string) => void,
  purpose: PullPurpose = "review",
) {
  const layers = useSessionStartLayers();
  const { open, refreshSessions } = useAgentSessions();
  const state = useReviewRun(key);
  const set = (patch: Partial<ReviewRun>) => updateReviewRun(key, patch);

  const idOf = (pull: PullDetail) => `${pull.repo}#${pull.number}@${pull.headRefOid}`;

  const startIn = async (pull: PullDetail, tag: ProjectTag, worktree: SessionWorktree) => {
    set({ step: "starting" });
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
    const mode: PermissionMode = purpose === "fix" ? fixMode(start.permission_mode) : REVIEW_MODE;
    const id = await startSession(
      tag.key,
      agent,
      choice,
      mode,
      { folder: worktree.folder, branch: worktree.branch },
      plan,
      // A reference over the backend's limit is left out, so the start
      // still works. The review branch still links the session to the pull request.
      { title: purpose === "fix" ? fixTitle(pull) : reviewTitle(pull), externalRef: fitsExternalRef(reviewRef(pull)) },
    );
    const problems: string[] = [];
    if (worktree.warnings.length > 0) problems.push(`The worktree was created, but: ${worktree.warnings.join(" ")}`);
    try {
      const prompt = purpose === "fix" ? fixPrompt(pull) : reviewPrompt(pull);
      if ((await sendPrompt(id, prompt, [])) === "pending") problems.push(PROMPT_PENDING_NOTICE);
    } catch (e: unknown) {
      const what = purpose === "fix" ? "fix request" : "review request";
      problems.push(`The session started, but the ${what} was not sent: ${String(e)}`);
    }
    set({ notice: problems.length > 0 ? problems.join("\n") : null, made: null });
    await refreshSessions();
    await open(id);
    onOpenSession(tag.key);
  };

  /**
   * `worktree` with its trust read again, or null when it can no longer be
   * used, such as after its folder was removed. A new one is then made.
   */
  const stillUsable = async (tag: ProjectTag, worktree: SessionWorktree): Promise<SessionWorktree | null> => {
    try {
      return { ...worktree, trust: await worktreeTrust(tag.key, worktree.folder) };
    } catch (e: unknown) {
      // Only a reason to make the worktree again, which reports its own errors.
      console.warn(`[github-prs] the review worktree ${worktree.folder} cannot be used again`, e);
      return null;
    }
  };

  /** Run `action`, which starts on `step`, unless a run of this pull request is going. */
  const run = async (step: ReviewStep, action: () => Promise<void>) => {
    // The store, not this render, says whether a run is going: the pane
    // may have mounted again since it started.
    if (reviewRun(key).step !== null) return;
    set({ error: null, step });
    try {
      await action();
    } catch (e: unknown) {
      set({ error: e instanceof Error ? e.message : String(e) });
    } finally {
      set({ step: null });
    }
  };

  /** Start the review, or fix, of `pull` in `tag`'s project. */
  const reviewWithAgent = (pull: PullDetail, tag: ProjectTag) => {
    const id = idOf(pull);
    const made = reviewRun(key).made;
    // A worktree already made for this head is used again, not fetched again.
    const reuse = made !== null && made.id === id && made.tag.key === tag.key ? made.worktree : null;
    return run(reuse ? "starting" : "fetching", async () => {
      let worktree = reuse ? await stillUsable(tag, reuse) : null;
      if (worktree === null) {
        set({ step: "fetching", made: null });
        worktree = await createReviewWorktree(tag, pull, purpose);
      }
      set({ made: { id, pull, tag, worktree } });
      if (worktree.trust.trusted) {
        await startIn(pull, tag, worktree);
      } else {
        set({ review: worktree.trust });
      }
    });
  };

  /**
   * The user trusted the worktree: start the review of the pull request the
   * worktree was made for, never another one shown since.
   */
  const trustAndStart = () =>
    run("starting", async () => {
      const { made, review } = reviewRun(key);
      if (!made || !review) return;
      try {
        // Read again after a refusal, it may have been trusted elsewhere since.
        if (!review.trusted) await trustWorktree(made.tag.key, made.worktree.folder, review);
      } catch (e: unknown) {
        // Show the folder as it is now. With the old review every retry
        // would be refused the same way.
        const now = await stillUsable(made.tag, made.worktree);
        if (now) set({ review: now.trust, made: { ...made, worktree: now } });
        throw e;
      }
      set({ review: null });
      await startIn(made.pull, made.tag, made.worktree);
    });

  return {
    busy: state.step !== null,
    step: state.step,
    error: state.error,
    notice: state.notice,
    review: state.review,
    reviewWithAgent,
    trustAndStart,
    cancelTrust: () => set({ review: null }),
    clearMessages: () => set({ error: null, notice: null }),
  };
}
