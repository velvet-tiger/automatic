import { uiText } from "../../../../lib/i18n";
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AlertCircle, Loader2, Sparkles } from "lucide-react";
import { parseAmendInfo, parseCommitResult, type AmendInfo, type GitStatus } from "./gitTypes";
import { errorText } from "./useGitRead";
import { useGitWrite } from "./useGitWrite";
import { OptionBox } from "./writeParts";
import { canCommit, commitLabel } from "./writeLogic";

/**
 * The commit box: a message, "Change the last commit", "Write message with
 * AI" when agent features are on, and the commit button. Commits run the
 * repository's hooks and signing; when a hook fails its output shows here.
 * With `session`, it reads that agent session's checkout; the provider
 * runs the commit there. `onCommitted` runs after a commit succeeds.
 * `autoWrite` writes a message with AI once, when it turns on with changes
 * staged and agent features on. Text the user typed first is kept.
 */
export function CommitBox({
  projectKey,
  session,
  status,
  autoWrite = false,
  onCommitted,
}: {
  projectKey: string;
  session?: string;
  status: GitStatus;
  autoWrite?: boolean;
  onCommitted?: () => void;
}) {
  const target = session === undefined ? { project: projectKey } : { project: projectKey, session };
  const write = useGitWrite();
  const [message, setMessage] = useState("");
  const [amend, setAmend] = useState(false);
  const [amendInfo, setAmendInfo] = useState<AmendInfo | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [aiEnabled, setAiEnabled] = useState(false);
  const [writing, setWriting] = useState(false);
  const staged = status.staged.length;
  const busy = write.running !== null || writing;

  useEffect(() => {
    let current = true;
    invoke<boolean>("agent_features_enabled")
      .then((on) => current && setAiEnabled(on === true))
      .catch(() => current && setAiEnabled(false));
    return () => {
      current = false;
    };
  }, []);

  const toggleAmend = async (on: boolean) => {
    setAmend(on);
    setAmendInfo(null);
    if (!on) return;
    try {
      const info = parseAmendInfo(await invoke<unknown>("git_amend_info", target));
      setAmendInfo(info);
      if (info !== null && message.trim() === "") setMessage(info.message);
    } catch (e) {
      setFailure(`Could not read the last commit: ${errorText(e)}`);
    }
  };

  const commit = async () => {
    setFailure(null);
    const result = await write.run(amend ? "Changing the last commit" : "Committing", "git_commit", { message, amend }, parseCommitResult, { showError: false });
    if (result.ok) {
      setMessage("");
      setAmend(false);
      setAmendInfo(null);
      onCommitted?.();
    } else {
      setFailure(result.error);
    }
  };

  /** Write a message for the staged changes. `keepTyped` leaves a message the user already typed. */
  const writeWithAi = async (keepTyped = false) => {
    setWriting(true);
    setFailure(null);
    try {
      const text = await invoke<unknown>("git_ai_commit_message", target);
      if (typeof text !== "string") throw new Error("The AI reply was not text.");
      setMessage((current) => (keepTyped && current.trim() !== "" ? current : text));
    } catch (e) {
      setFailure(`Could not write a message: ${errorText(e)}`);
    } finally {
      setWriting(false);
    }
  };

  const autoWritten = useRef(false);
  useEffect(() => {
    if (!autoWrite || autoWritten.current || !aiEnabled || staged === 0 || busy || !write.canWrite || message.trim() !== "") return;
    autoWritten.current = true;
    void writeWithAi(true);
  });

  const noHead = status.head === null;
  return (
    <div role="group" aria-label={uiText("Commit")} className="mt-3 rounded-lg border border-border-strong/40 bg-bg-input p-3">
      <textarea
        value={message}
        onChange={(e) => setMessage(e.target.value)}
        placeholder={uiText("Describe the change")}
        aria-label={uiText("Commit message")}
        disabled={!write.canWrite}
        title={write.blockedReason ?? undefined}
        className="w-full min-h-[64px] resize-y rounded-md border border-border-strong/50 bg-bg-sidebar p-2 text-[12px] text-text-base placeholder:text-text-muted focus:outline-none focus:border-brand/60 disabled:opacity-50"
      />
      <div className="mt-2 flex items-center gap-2 flex-wrap">
        <OptionBox label={uiText("Change the last commit")} checked={amend} disabled={!write.canWrite || noHead || busy} onChange={(on) => void toggleAmend(on)} />
        <span className="flex-1" />
        {aiEnabled && (
          <button
            type="button"
            onClick={() => void writeWithAi()}
            disabled={!write.canWrite || busy || staged === 0}
            title={write.blockedReason ?? (staged === 0 ? uiText("Stage some changes first") : uiText("Writes a message from the staged changes"))}
            className="inline-flex items-center gap-1 h-7 px-2.5 rounded-md border border-border-strong/50 text-[12px] text-text-base hover:bg-surface-hover disabled:opacity-40 disabled:cursor-not-allowed"
          >
            {writing ? <Loader2 size={12} className="animate-spin" aria-hidden="true" /> : <Sparkles size={12} aria-hidden="true" />}
            {uiText("Write message with AI")}
          </button>
        )}
        <button
          type="button"
          onClick={() => void commit()}
          disabled={!canCommit({ message, staged, amend, busy, canWrite: write.canWrite })}
          title={write.blockedReason ?? (staged === 0 && !amend ? uiText("Stage some changes first") : undefined)}
          className="inline-flex items-center gap-1 h-7 px-3 rounded-md bg-brand hover:bg-brand-hover text-[12px] text-white disabled:opacity-40 disabled:cursor-not-allowed"
        >
          {write.running !== null && <Loader2 size={12} className="animate-spin" aria-hidden="true" />}
          {commitLabel(staged, amend)}
        </button>
      </div>
      {amend && amendInfo?.onRemote === true && (
        <p role="note" className="mt-2 flex items-start gap-1.5 text-[11px] text-warning">
          <AlertCircle size={12} className="mt-0.5 shrink-0" aria-hidden="true" />
          {uiText("The last commit is already on")} {amendInfo.remotes.join(", ")}{uiText(". Changing it rewrites history others may have, and the next push needs force.")}
        </p>
      )}
      {failure !== null && (
        <pre role="alert" aria-label={uiText("Commit failed")} className="mt-2 max-h-48 overflow-auto custom-scrollbar whitespace-pre-wrap break-words rounded bg-danger/10 px-2 py-1.5 font-mono text-[11px] text-text-base">
          {failure}
        </pre>
      )}
      <p className="mt-2 text-[11px] text-text-muted">{uiText("Commits run this repository's hooks and signing, like your terminal. If a hook fails, its output shows here.")}</p>
    </div>
  );
}
