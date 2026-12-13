import { useState } from "react";
import { Inbox, X } from "lucide-react";
import { actionText, plainText, type Approval } from "../../../lib/orchestrators";

/** The message a picked option sends the orchestrator. */
export function choiceMessage(approval: Approval, option: string): string {
  return `Re: ${approval.summary.trim()}: ${option}`;
}

/** Identifies one version of an item, so a re-asked question offers its options again. */
function versionOf(approval: Approval): string {
  return `${approval.key}\u0000${approval.updatedAt}`;
}

/**
 * What an orchestrator waits on the user for, shown right above the chat's
 * message box. Each item shows its question, with its detail folded away.
 * An item with options offers one button per option: a click sends the
 * orchestrator "Re: <summary>: <option>", and the buttons then show Sent.
 * The orchestrator removes the item once it has acted on the answer. An
 * item with an action, which Automatic words, keeps its Approve button.
 * Dismiss removes an item by hand.
 */
export default function WaitingOnYou({
  approvals,
  onChoose,
  onApprove,
  onDismiss,
  onOpenSession,
}: {
  approvals: Approval[];
  /** Send the orchestrator `message`. Rejects when it could not be sent. */
  onChoose: (message: string) => Promise<void>;
  onApprove: (key: string) => void;
  onDismiss: (key: string) => void;
  onOpenSession?: (sessionId: string) => void;
}) {
  // The option sent for each item version, and the error of a failed send.
  const [sent, setSent] = useState<Record<string, string>>({});
  const [sending, setSending] = useState<string | null>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});
  if (approvals.length === 0) return null;

  const choose = async (approval: Approval, option: string) => {
    const version = versionOf(approval);
    setSending(version);
    setErrors((current) => ({ ...current, [version]: "" }));
    try {
      await onChoose(choiceMessage(approval, option));
      setSent((current) => ({ ...current, [version]: option }));
    } catch (e: unknown) {
      setErrors((current) => ({ ...current, [version]: plainText(String(e)) }));
    } finally {
      setSending(null);
    }
  };

  return (
    <section
      aria-label="Waiting on you"
      className="mb-2 rounded-md border border-warning/40 bg-warning/5 text-[12px] overflow-hidden"
    >
      <h2 className="flex items-center gap-1.5 px-3 pt-2 text-[10px] font-semibold uppercase tracking-wider text-warning">
        <Inbox size={11} aria-hidden="true" />
        Waiting on you
      </h2>
      <ul className="max-h-56 overflow-y-auto custom-scrollbar divide-y divide-border-strong/30">
        {approvals.map((a) => {
          const version = versionOf(a);
          const picked = sent[version] ?? null;
          const options = a.options ?? [];
          const sessionId = a.sessionId;
          return (
            <li key={a.key} className="px-3 py-2 space-y-1.5">
              <div className="flex items-start gap-2">
                <span className="flex-1 min-w-0 text-text-base break-words">{plainText(a.summary)}</span>
                {sessionId && onOpenSession && (
                  <button
                    type="button"
                    onClick={() => onOpenSession(sessionId)}
                    className="shrink-0 text-[11px] text-brand hover:underline"
                  >
                    Open session
                  </button>
                )}
                {a.action && (
                  <button
                    type="button"
                    onClick={() => onApprove(a.key)}
                    aria-label={actionText(a.action)}
                    title={actionText(a.action)}
                    className="shrink-0 px-2 py-0.5 rounded-md text-[11px] font-medium bg-brand hover:bg-brand-hover text-white transition-colors"
                  >
                    Approve
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => onDismiss(a.key)}
                  aria-label={`Dismiss: ${a.summary}`}
                  title="Dismiss"
                  className="shrink-0 p-0.5 rounded text-text-muted hover:text-text-base hover:bg-bg-sidebar"
                >
                  <X size={12} />
                </button>
              </div>
              {a.action && <p className="text-text-muted">{actionText(a.action)}</p>}
              {a.detail && (
                <details className="text-text-muted">
                  <summary className="cursor-pointer select-none hover:text-text-base">Details</summary>
                  <p className="mt-1 whitespace-pre-wrap break-words">{a.detail}</p>
                </details>
              )}
              {options.length > 0 && (
                <div className="flex flex-wrap items-center gap-1.5">
                  {options.map((option) => (
                    <button
                      key={option}
                      type="button"
                      onClick={() => void choose(a, option)}
                      disabled={picked !== null || sending === version}
                      aria-pressed={picked === option}
                      className={`px-2.5 py-1 rounded-md border text-[12px] transition-colors disabled:cursor-not-allowed ${
                        picked === option
                          ? "border-brand bg-brand/10 text-text-base"
                          : "border-border-strong/40 bg-bg-input text-text-base hover:bg-bg-sidebar disabled:opacity-50"
                      }`}
                    >
                      {option}
                    </button>
                  ))}
                  {picked !== null && <span className="text-text-muted">Sent</span>}
                </div>
              )}
              {errors[version] && (
                <p role="alert" className="text-danger">
                  {errors[version]}
                </p>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
