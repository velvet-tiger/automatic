import { useCallback, useEffect, useRef, useState } from "react";
import { checkAttachments, savedDraft, saveDraft, sessionDraftKey, type Draft, type QueuedMessage } from "../../../lib/agentSessions";
import { appendToMessage } from "../../../lib/contextRail";
import { addAttachments, type ComposerAttachment } from "./attachments";

/** `draft` with a message that was not sent put back after its text. */
function withMessage(draft: Draft, message: QueuedMessage): Draft {
  return {
    text: message.text === "" ? draft.text : appendToMessage(draft.text, message.text),
    files: [...draft.files, ...message.attachments.filter((path) => !draft.files.includes(path))],
  };
}

/**
 * The unsent message of an open session, kept in storage so it is still
 * there when the user leaves the chat and comes back. A message held for the
 * end of the turn is saved with it, because only the open chat can send it:
 * after a return it is in the message box.
 *
 * `changeDraft` also works after the chat closed, when it changes the saved
 * message. Use it for the result of a send, which can arrive that late.
 */
export function useSessionDraft(sessionId: string) {
  const key = sessionDraftKey(sessionId);
  const [opened] = useState(() => savedDraft(key));
  const [input, setInput] = useState(opened.text);
  const [attachments, setAttachments] = useState<ComposerAttachment[]>(() => addAttachments([], opened.files));
  const [queued, setQueued] = useState<QueuedMessage | null>(null);

  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  useEffect(() => {
    const draft = { text: input, files: attachments.map((a) => a.path) };
    saveDraft(key, queued === null ? draft : withMessage(draft, queued));
  }, [key, input, attachments, queued]);

  // A kept file can be moved or deleted while the chat is closed. Sending would refuse it.
  useEffect(() => {
    for (const path of opened.files) {
      checkAttachments([path]).catch((e: unknown) => {
        console.warn(`[agent-sessions] dropped a kept file that can no longer be attached: ${path}`, e);
        if (mounted.current) setAttachments((current) => current.filter((a) => a.path !== path));
      });
    }
  }, [opened]);

  const changeDraft = useCallback(
    (change: (current: Draft) => Draft) => {
      if (!mounted.current) {
        saveDraft(key, change(savedDraft(key)));
        return;
      }
      setInput((text) => change({ text, files: [] }).text);
      setAttachments((current) => addAttachments([], change({ text: "", files: current.map((a) => a.path) }).files));
    },
    [key],
  );

  /** Put a message that was not sent back in the message box. */
  const restore = useCallback((message: QueuedMessage) => changeDraft((d) => withMessage(d, message)), [changeDraft]);

  return { input, setInput, attachments, setAttachments, queued, setQueued, changeDraft, restore };
}
