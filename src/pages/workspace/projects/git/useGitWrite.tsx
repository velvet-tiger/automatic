import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { parseGitProgress, type GitProgress } from "./gitTypes";
import { repositoryArgs, useRepository } from "./repository";
import { errorText } from "./useGitRead";
import { BUSY_REASON, UNTRUSTED_REASON } from "./writeLogic";

/** The event fetch, pull and push report their progress on. */
export const GIT_PROGRESS_EVENT = "git-progress";

/**
 * A git action's outcome. A failure carries git's message, and any hook
 * output. `cancelAsked` says the user pressed Cancel but the action
 * finished first, so a flow with a next step must not start it.
 */
export type WriteResult<T> = { ok: true; value: T; cancelAsked: boolean } | { ok: false; error: string };

export interface RunOptions {
  /** Show a failure in the area's error line. Off for a control that shows its own, such as the commit box. */
  showError?: boolean;
  /** Shown above a failure's message, to say what an earlier step of the same flow already did. */
  errorIntro?: string;
  /**
   * Run even while this provider's folder is not trusted, because the
   * action runs in another folder whose trust the engine checks, as a
   * session's "Merge to main" runs where main is checked out.
   */
  trustCheckedElsewhere?: boolean;
}

/** The Git area's git actions, shared by its tabs. */
export interface GitWrite {
  /** Git actions may run: the folder is trusted and its git settings match. */
  canWrite: boolean;
  /** Why the action controls are off, for their tooltips. Null when they are on. */
  blockedReason: string | null;
  /** The action running now, such as "Committing". Null when none is. */
  running: string | null;
  /** The running fetch, pull or push's current step. Null before git reports one. */
  progress: GitProgress | null;
  /**
   * Run the git action `command` with `args`, then refresh every read.
   * Refused while another runs or while the folder is not trusted.
   * `label` names it while it runs.
   */
  run<T>(label: string, command: string, args: Record<string, unknown>, parse: (value: unknown) => T, options?: RunOptions): Promise<WriteResult<T>>;
  /** Stop the running action. */
  cancel(): void;
  /** The working tree has changes a switch would carry or a stash would save. */
  dirty: boolean;
  /** The last failure shown in the area, and a way to clear it. */
  error: string | null;
  clearError(): void;
  /** A short result to show, such as "Already up to date". Cleared by the next action. */
  notice: Notice | null;
  /** Show `text`, or clear the notice with null. `warn` for a result that changed nothing the user wanted. */
  setNotice(text: string | null, tone?: Notice["tone"]): void;
}

/** A result line: a plain success, or a warning. */
export interface Notice {
  text: string;
  tone: "ok" | "warn";
}

const READ_ONLY: GitWrite = {
  canWrite: false,
  blockedReason: UNTRUSTED_REASON,
  running: null,
  progress: null,
  run: () => Promise.resolve({ ok: false, error: UNTRUSTED_REASON }),
  cancel: () => {},
  dirty: false,
  error: null,
  clearError: () => {},
  notice: null,
  setNotice: () => {},
};

const GitWriteContext = createContext<GitWrite>(READ_ONLY);

/** The Git area's actions. Outside a provider every action is off. */
export function useGitWrite(): GitWrite {
  return useContext(GitWriteContext);
}

/**
 * Provides git actions for `project`, or with `session` for that agent
 * session's checkout, in the repository {@link useRepository} names. An
 * action's own `repository` argument wins over it. `canWrite` comes from the folder's trust; the engine
 * checks trust again on every action. `onChanged` runs after every action,
 * so the area reads the repository again.
 */
export function GitWriteProvider({
  project,
  session,
  canWrite,
  dirty = false,
  onChanged,
  children,
}: {
  project: string;
  /** The agent session whose checkout the actions run in. Every command run through this provider must take it. */
  session?: string;
  canWrite: boolean;
  /** See {@link GitWrite.dirty}. */
  dirty?: boolean;
  onChanged: () => void;
  children: ReactNode;
}) {
  const repository = useRepository();
  const [running, setRunning] = useState<string | null>(null);
  const [progress, setProgress] = useState<GitProgress | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNoticeState] = useState<Notice | null>(null);
  const setNotice = useCallback((text: string | null, tone: Notice["tone"] = "ok") => setNoticeState(text === null ? null : { text, tone }), []);
  // A ref, so two clicks in one frame cannot both start.
  const busy = useRef(false);
  const cancelAsked = useRef(false);

  // Progress events for this project count only while an action runs.
  useEffect(() => {
    let subscribed = true;
    let unlisten: UnlistenFn | null = null;
    listen<unknown>(GIT_PROGRESS_EVENT, ({ payload }) => {
      const update = parseGitProgress(payload, project);
      if (update !== null && busy.current) setProgress(update);
    })
      .then((fn) => {
        if (subscribed) unlisten = fn;
        else fn();
      })
      .catch((e: unknown) => console.warn("[git] could not listen for progress", e));
    return () => {
      subscribed = false;
      unlisten?.();
    };
  }, [project]);

  const run = useCallback(
    async <T,>(label: string, command: string, args: Record<string, unknown>, parse: (value: unknown) => T, options: RunOptions = {}): Promise<WriteResult<T>> => {
      const showError = options.showError ?? true;
      if (!canWrite && options.trustCheckedElsewhere !== true) return { ok: false, error: UNTRUSTED_REASON };
      if (busy.current) return { ok: false, error: BUSY_REASON };
      busy.current = true;
      cancelAsked.current = false;
      setRunning(label);
      setProgress(null);
      setError(null);
      setNoticeState(null);
      try {
        const target = { project, ...(session === undefined ? {} : { session }), ...repositoryArgs(repository) };
        const value = parse(await invoke<unknown>(command, { ...target, ...args }));
        return { ok: true, value, cancelAsked: cancelAsked.current };
      } catch (e) {
        const message = options.errorIntro === undefined ? errorText(e) : `${options.errorIntro}\n\n${errorText(e)}`;
        if (showError) setError(message);
        return { ok: false, error: message };
      } finally {
        busy.current = false;
        setRunning(null);
        setProgress(null);
        // A failed action can still change the repository, as a hook that
        // fails after git staged files can.
        onChanged();
      }
    },
    [canWrite, project, session, repository, onChanged],
  );

  const cancel = useCallback(() => {
    cancelAsked.current = true;
    void invoke("git_cancel", { project }).catch((e: unknown) => setError(errorText(e)));
  }, [project]);

  const value = useMemo<GitWrite>(
    () => ({
      canWrite,
      blockedReason: canWrite ? null : UNTRUSTED_REASON,
      running,
      progress,
      run,
      cancel,
      dirty,
      error,
      clearError: () => setError(null),
      notice,
      setNotice,
    }),
    [canWrite, running, progress, run, cancel, dirty, error, notice, setNotice],
  );
  return <GitWriteContext.Provider value={value}>{children}</GitWriteContext.Provider>;
}
