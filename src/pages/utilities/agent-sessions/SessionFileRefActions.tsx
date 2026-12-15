import { useMemo, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { FileRefActionsContext, type FileRefActions } from "../../../components/FileRef";
import { useInstalledEditors } from "../../../lib/useInstalledEditors";

/** Why an action failed, or null once it worked. Commands reject with a sentence. */
function failureOf(action: Promise<unknown>): Promise<string | null> {
  return action.then(
    () => null,
    (err: unknown) => (err instanceof Error ? err.message : String(err)),
  );
}

/**
 * Make the file chips in one session's chat clickable. The backend finds each
 * file in the session's folder, from the saved record, and refuses a file
 * outside it. A click shows the file in the file manager; a right-click
 * offers the installed editors and Copy path.
 */
export default function SessionFileRefActions({ sessionId, children }: {
  sessionId: string;
  children: ReactNode;
}) {
  const { editors, iconPaths } = useInstalledEditors();
  const actions = useMemo<FileRefActions>(() => ({
    editors,
    iconPaths,
    reveal: (ref) => failureOf(invoke("agent_session_reveal_file", { sessionId, path: ref.path })),
    openInEditor: (ref, editorId) =>
      failureOf(invoke("agent_session_open_file", { sessionId, path: ref.path, line: ref.line ?? null, editorId })),
    copyPath: (ref) =>
      failureOf(
        invoke<string>("agent_session_resolve_file", { sessionId, path: ref.path })
          .then((absolute) => navigator.clipboard.writeText(absolute)),
      ),
  }), [editors, iconPaths, sessionId]);
  return <FileRefActionsContext.Provider value={actions}>{children}</FileRefActionsContext.Provider>;
}
