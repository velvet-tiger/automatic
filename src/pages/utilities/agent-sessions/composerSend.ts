import {
  COMPACT_COMMAND,
  compactInstructionsRefusal,
  isCompactCommand,
  PROMPT_PENDING_NOTICE,
  type AgentId,
  type MergePress,
  type PromptStatus,
} from "../../../lib/agentSessions";
import { EMPTY_BANG_COMMAND, MULTILINE_BANG_COMMAND, parseBangCommand } from "../../../lib/terminal";

/** What sending from an open session's message box can do. */
export interface ComposerSendDeps {
  /** The agent the session runs now. */
  agent: AgentId;
  sendPrompt: (text: string, attachments: string[], press?: MergePress) => Promise<PromptStatus>;
  compact: () => Promise<PromptStatus>;
  /** Run `command` at once in a new terminal tab in the session's folder, resolving to why it could not start, or null.
   * Null when the app has no terminal panel. */
  runInTerminal: ((command: string) => Promise<string | null>) | null;
  /** Show `message` under the chat, or clear it with null. */
  setError: (message: string | null) => void;
}

/**
 * Whether a message from the message box goes to the agent as a prompt.
 * A `!` command runs in the terminal and `/compact` compacts, so neither
 * is a prompt, and neither waits for a turn to end.
 */
export function isAgentPrompt(text: string, attachmentCount: number): boolean {
  if (parseBangCommand(text, attachmentCount).kind !== "none") return false;
  const trimmed = text.trim();
  return !(attachmentCount === 0 && (trimmed === COMPACT_COMMAND || trimmed.startsWith(`${COMPACT_COMMAND} `)));
}

/**
 * Send a message from an open session's message box, or act on it:
 * `!command` runs in the session's terminal and `/compact` compacts the
 * conversation. Neither reaches the agent as a message. Returns true when
 * the message box should clear. `press` marks one of Automatic's own requests
 * to merge.
 */
export async function sendFromComposer(text: string, attachments: string[], deps: ComposerSendDeps, press?: MergePress): Promise<boolean> {
  deps.setError(null);
  const bang = parseBangCommand(text, attachments.length);
  if (bang.kind === "empty" || bang.kind === "multiline") {
    deps.setError(bang.kind === "empty" ? EMPTY_BANG_COMMAND : MULTILINE_BANG_COMMAND);
    return false;
  }
  if (bang.kind === "command") {
    if (deps.runInTerminal === null) {
      deps.setError("The terminal panel is not available here.");
      return false;
    }
    const refusal = await deps.runInTerminal(bang.command);
    if (refusal !== null) {
      deps.setError(refusal);
      return false;
    }
    return true;
  }
  const refusal = compactInstructionsRefusal(deps.agent, text);
  if (refusal !== null) {
    deps.setError(refusal);
    return false;
  }
  try {
    // `/compact` compacts the conversation, whichever agent
    // runs. It is not sent as a message.
    if (isCompactCommand(text, attachments.length)) {
      if ((await deps.compact()) === "pending") deps.setError(PROMPT_PENDING_NOTICE);
      return true;
    }
    // A pending message may still arrive, so it is not offered
    // for sending again.
    if ((await (press === undefined ? deps.sendPrompt(text, attachments) : deps.sendPrompt(text, attachments, press))) === "pending") {
      deps.setError(PROMPT_PENDING_NOTICE);
    }
    return true;
  } catch (e: unknown) {
    deps.setError(String(e));
    return false;
  }
}
