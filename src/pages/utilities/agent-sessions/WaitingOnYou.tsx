import { uiText } from "../../../lib/i18n";
import { useState } from "react";
import { Inbox, X } from "lucide-react";
import { actionText, plainText, untrustedNotice, type Approval } from "../../../lib/orchestrators";

/** One version of an item: a re-asked question offers its options again. */
export function itemVersion(approval: Approval): string {
  return `${approval.key}\u0000${approval.updatedAt}`;
}

/**
 * What an orchestrator waits on the user for, shown right above the chat's
 * message box. Each item shows its question, with its detail folded away.
 * An item with options offers one button per option. A pick goes to the
 * orchestrator as a checked answer (the item and the option), not as typed
 * text. The engine removes an answered item from the ledger, so it leaves
 * the strip at the next ledger refresh. Until then the options lock and the
 * picked one stays marked. `sent` (item version to picked option) is kept
 * by the caller, so it lasts while the chat pane changes. An item answered
 * by a typed message stays until the orchestrator resolves it. An item
 * with an action, which Automatic words, keeps its
 * Approve button. Dismiss removes an item by hand. A paused orchestrator
 * cannot take an answer, so its options are off. While projects in scope
 * have untrusted folders the user has not ignored, the strip starts with a
 * row that opens the trust review: a start refused for an untrusted folder
 * reaches the user as the run's own escalation text, which is never parsed,
 * so the row is shown for the orchestrator rather than for one item. An
 * ignored folder adds no row.
 */
export default function WaitingOnYou({
  approvals,
  paused,
  sent,
  onChoose,
  onApprove,
  onDismiss,
  onOpenSession,
  untrusted = 0,
  onReviewTrust,
}: {
  approvals: Approval[];
  paused: boolean;
  /** The option picked for each item version. */
  sent: Record<string, string>;
  /** Send `option` for `approval`. Rejects when it could not be sent. */
  onChoose: (approval: Approval, option: string) => Promise<void>;
  onApprove: (key: string) => void;
  onDismiss: (key: string) => void;
  onOpenSession?: (sessionId: string) => void;
  /** How many projects in scope have untrusted folders the user has not ignored. */
  untrusted?: number;
  /** Open the review of those folders. */
  onReviewTrust?: () => void;
}) {
  const [sending, setSending] = useState<string | null>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const trustRow = untrusted > 0 && onReviewTrust !== undefined;
  if (approvals.length === 0 && !trustRow) return null;

  const choose = async (approval: Approval, option: string) => {
    const version = itemVersion(approval);
    setSending(version);
    setErrors((current) => ({ ...current, [version]: "" }));
    try {
      await onChoose(approval, option);
    } catch (e: unknown) {
      setErrors((current) => ({ ...current, [version]: plainText(String(e)) }));
    } finally {
      setSending(null);
    }
  };

  return (
    <section
      aria-label={uiText("Waiting on you")}
      className="mb-2 rounded-md border border-warning/40 bg-warning/5 text-[12px] overflow-hidden"
    >
      <h2 className="flex items-center gap-1.5 px-3 pt-2 text-[10px] font-semibold uppercase tracking-wider text-warning">
        <Inbox size={11} aria-hidden="true" />
        {uiText("Waiting on you")}
      </h2>
      <ul className="max-h-56 overflow-y-auto custom-scrollbar divide-y divide-border-strong/30">
        {trustRow && (
          <li className="px-3 py-2 flex items-start gap-2">
            <span className="flex-1 min-w-0 text-text-base">{untrustedNotice(untrusted)}</span>
            <button
              type="button"
              onClick={onReviewTrust}
              className="shrink-0 text-[11px] text-brand hover:underline"
            >
              {uiText("Review and trust")}
            </button>
          </li>
        )}
        {approvals.map((a) => {
          const version = itemVersion(a);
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
                    {uiText("Open session")}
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
                    {uiText("Approve")}
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => onDismiss(a.key)}
                  aria-label={uiText("Dismiss: {0}", a.summary)}
                  title={uiText("Dismiss")}
                  className="shrink-0 p-0.5 rounded text-text-muted hover:text-text-base hover:bg-bg-sidebar"
                >
                  <X size={12} />
                </button>
              </div>
              {a.action && <p className="text-text-muted">{actionText(a.action)}</p>}
              {a.detail && (
                <details className="text-text-muted">
                  <summary className="cursor-pointer select-none hover:text-text-base">{uiText("Details")}</summary>
                  <p className="mt-1 whitespace-pre-wrap break-words">{a.detail}</p>
                </details>
              )}
              {options.length > 0 && (
                <>
                  <div className="flex flex-wrap items-center gap-1.5">
                    {options.map((option) => (
                      <button
                        key={option}
                        type="button"
                        onClick={() => void choose(a, option)}
                        disabled={paused || picked !== null || sending === version}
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
                    {picked !== null && <span className="text-text-muted">{uiText("Sent")}</span>}
                  </div>
                  {paused && picked === null && (
                    <p className="text-[11px] text-text-muted">{uiText("Resume the orchestrator to answer.")}</p>
                  )}
                </>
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
