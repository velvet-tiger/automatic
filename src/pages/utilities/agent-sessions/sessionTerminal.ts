import type { SessionCommand } from "../../../components/terminal/TerminalContext";
import type { SessionSummary } from "../../../lib/agentSessions";

/**
 * Where a session's terminal tab opens and what it is called. `folder` is
 * the session's working folder: its worktree when it has one, else the
 * project folder.
 */
export function sessionTerminal(session: SessionSummary): Pick<SessionCommand, "sessionId" | "folder" | "title"> {
  return { sessionId: session.id, folder: session.folder, title: session.title?.trim() || "Session" };
}
