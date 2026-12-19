import { createContext, useCallback, useContext, useMemo, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { errorText } from "./useGitRead";
import { UNTRUSTED_REASON } from "./writeLogic";

/** A git action's outcome. A failure carries git's message, and any hook output. */
export type WriteResult<T> = { ok: true; value: T } | { ok: false; error: string };

export interface RunOptions {
  /** Show a failure in the area's error line. Off for a control that shows its own, such as the commit box. */
  showError?: boolean;
}

/** The Git area's git actions, shared by its tabs. */
export interface GitWrite {
  /** Git actions may run: the folder is trusted and its git settings match. */
  canWrite: boolean;
  /** Why the action controls are off, for their tooltips. Null when they are on. */
  blockedReason: string | null;
  /** The action running now, such as "Committing". Null when none is. */
  running: string | null;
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
}

const READ_ONLY: GitWrite = {
  canWrite: false,
  blockedReason: UNTRUSTED_REASON,
  running: null,
  run: () => Promise.resolve({ ok: false, error: UNTRUSTED_REASON }),
  cancel: () => {},
  dirty: false,
  error: null,
  clearError: () => {},
};

const GitWriteContext = createContext<GitWrite>(READ_ONLY);

/** The Git area's actions. Outside a provider every action is off. */
export function useGitWrite(): GitWrite {
  return useContext(GitWriteContext);
}

/**
 * Provides git actions for `project`. `canWrite` comes from the folder's
 * trust; the engine checks trust again on every action. `onChanged` runs
 * after every action, so the area reads the repository again.
 */
export function GitWriteProvider({
  project,
  canWrite,
  dirty = false,
  onChanged,
  children,
}: {
  project: string;
  canWrite: boolean;
  /** See {@link GitWrite.dirty}. */
  dirty?: boolean;
  onChanged: () => void;
  children: ReactNode;
}) {
  const [running, setRunning] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  // A ref, so two clicks in one frame cannot both start.
  const busy = useRef(false);

  const run = useCallback(
    async <T,>(label: string, command: string, args: Record<string, unknown>, parse: (value: unknown) => T, options: RunOptions = {}): Promise<WriteResult<T>> => {
      const showError = options.showError ?? true;
      if (!canWrite) return { ok: false, error: UNTRUSTED_REASON };
      if (busy.current) return { ok: false, error: "Another git action is running. Wait for it to finish." };
      busy.current = true;
      setRunning(label);
      setError(null);
      try {
        const value = parse(await invoke<unknown>(command, { project, ...args }));
        return { ok: true, value };
      } catch (e) {
        const message = errorText(e);
        if (showError) setError(message);
        return { ok: false, error: message };
      } finally {
        busy.current = false;
        setRunning(null);
        // A failed action can still change the repository, as a hook that
        // fails after git staged files can.
        onChanged();
      }
    },
    [canWrite, project, onChanged],
  );

  const cancel = useCallback(() => {
    void invoke("git_cancel", { project }).catch((e: unknown) => setError(errorText(e)));
  }, [project]);

  const value = useMemo<GitWrite>(
    () => ({
      canWrite,
      blockedReason: canWrite ? null : UNTRUSTED_REASON,
      running,
      run,
      cancel,
      dirty,
      error,
      clearError: () => setError(null),
    }),
    [canWrite, running, run, cancel, dirty, error],
  );
  return <GitWriteContext.Provider value={value}>{children}</GitWriteContext.Provider>;
}
