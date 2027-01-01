import { useState } from "react";
import { ChevronLeft, ChevronRight, Inbox, Minus } from "lucide-react";
import DismissButton from "./DismissButton";
import { LimitedMarkdown } from "../../../components/MarkdownPreview";
import { actionText, plainText, untrustedNotice, type Approval } from "../../../lib/orchestrators";

/** One version of an item: a re-asked question offers its options again. */
export function itemVersion(approval: Approval): string {
  return `${approval.key}\u0000${approval.updatedAt}`;
}

/** What the panel shows, and which item it is on. */
export interface WaitingView {
  mode: "item" | "list" | "minimised";
  /** The item shown, or null for the first one. */
  key: string | null;
  /** Where that item was, so the next one takes its place once it is gone. */
  index: number;
}

export const FIRST_ITEM: WaitingView = { mode: "item", key: null, index: 0 };

/** The position in `approvals` of the item `view` is on. */
export function shownIndex(approvals: Approval[], view: WaitingView): number {
  const found = approvals.findIndex((a) => a.key === view.key);
  return found >= 0 ? found : Math.max(0, Math.min(view.index, approvals.length - 1));
}

/** The most options that stay in view while the background text scrolls. More than this scroll with it. */
const PINNED_OPTIONS = 3;

const ICON_BUTTON =
  "h-7 min-w-7 px-1.5 flex items-center justify-center gap-1 rounded-md text-[12px] text-text-muted hover:text-text-base hover:bg-hovered disabled:opacity-40 disabled:cursor-default";

/**
 * What an orchestrator waits on the user for, shown right above the chat's
 * message box. It shows one item at a time, in a panel that grows with it up
 * to 60% of the window. The arrows move between items, and the count opens a
 * list of them all. Minimised, it is one line, so the chat can be read.
 * `view` is kept by the caller, so it lasts while the chat pane changes.
 *
 * An item with options offers one row per option, with what picking it means
 * when the orchestrator said so. A pick goes to the orchestrator as a checked
 * answer (the item and the option), not as typed text. The engine removes an
 * answered item from the ledger, so at the next ledger refresh the item after
 * it takes its place. Until then the options lock and the picked one stays
 * marked. `sent` (item version to picked option) is also kept by the caller.
 * An item answered by a typed message stays until the orchestrator resolves
 * it. An item with an action, which Automatic words, has an Approve button.
 * Dismiss removes an item by hand, from the item or its row in the list. A
 * paused orchestrator cannot take an answer, so its options are off.
 *
 * While projects in scope have untrusted folders the user has not ignored,
 * the panel starts with a row that opens the trust review: a start refused
 * for an untrusted folder reaches the user as the run's own escalation text,
 * which is never parsed, so the row is shown for the orchestrator rather than
 * for one item. An ignored folder adds no row.
 */
export default function WaitingOnYou({
  approvals,
  paused,
  sent,
  view,
  onView,
  onChoose,
  onApprove,
  onDismiss,
  onOpenSession,
  sessionLabel,
  untrusted = 0,
  onReviewTrust,
}: {
  approvals: Approval[];
  paused: boolean;
  /** The option picked for each item version. */
  sent: Record<string, string>;
  view: WaitingView;
  onView: (view: WaitingView) => void;
  /** Send `option` for `approval`. Rejects when it could not be sent. */
  onChoose: (approval: Approval, option: string) => Promise<void>;
  onApprove: (key: string) => void;
  onDismiss: (key: string) => void;
  onOpenSession?: (sessionId: string) => void;
  /** What to call the session an item is about, or null when it is not known. */
  sessionLabel?: (sessionId: string) => string | null;
  /** How many projects in scope have untrusted folders the user has not ignored. */
  untrusted?: number;
  /** Open the review of those folders. */
  onReviewTrust?: () => void;
}) {
  const [sending, setSending] = useState<string | null>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const trustRow = untrusted > 0 && onReviewTrust !== undefined;
  if (approvals.length === 0 && !trustRow) return null;

  const index = shownIndex(approvals, view);
  const item: Approval | undefined = approvals[index];
  const show = (at: number) => onView({ mode: "item", key: approvals[at].key, index: at });
  // Keeps the place of the item on screen, so the next one follows it.
  const setMode = (mode: WaitingView["mode"]) => onView({ mode, key: item?.key ?? null, index });

  const choose = async (approval: Approval, option: string) => {
    const version = itemVersion(approval);
    show(index);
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

  if (view.mode === "minimised" && item) {
    return (
      <section aria-label="Waiting on you" className="mb-2">
        <button
          type="button"
          onClick={() => show(index)}
          className="w-full flex items-center gap-2.5 px-3.5 py-2.5 rounded-lg border border-warning/40 bg-warning/5 hover:bg-warning/10 text-left text-[13px] transition-colors"
        >
          <Inbox size={14} className="shrink-0 text-warning" aria-hidden="true" />
          <span className="shrink-0 font-semibold text-warning-text">{approvals.length} waiting on you</span>
          <span className="flex-1 min-w-0 truncate text-text-base">{plainText(item.summary)}</span>
          <span className="shrink-0 text-brand">Show</span>
        </button>
      </section>
    );
  }

  const listing = view.mode === "list" && approvals.length > 1;
  return (
    <section
      aria-label="Waiting on you"
      className="mb-2 max-h-[60vh] flex flex-col rounded-lg border border-warning/40 bg-warning/5 text-[13px] overflow-hidden"
    >
      <div className="shrink-0 flex items-center gap-1 pl-4 pr-2 py-1.5 border-b border-warning/20">
        <h2 className="flex-1 flex items-center gap-2 font-semibold text-warning-text">
          <Inbox size={14} className="text-warning" aria-hidden="true" />
          Waiting on you
        </h2>
        {approvals.length > 1 && !listing && (
          <>
            <button type="button" aria-label="Previous item" disabled={index === 0} onClick={() => show(index - 1)} className={ICON_BUTTON}>
              <ChevronLeft size={14} />
            </button>
            <button type="button" title="Show all" onClick={() => setMode("list")} className={ICON_BUTTON}>
              {index + 1} of {approvals.length}
            </button>
            <button
              type="button"
              aria-label="Next item"
              disabled={index === approvals.length - 1}
              onClick={() => show(index + 1)}
              className={ICON_BUTTON}
            >
              <ChevronRight size={14} />
            </button>
          </>
        )}
        {item && (
          <button type="button" onClick={() => setMode("minimised")} className={ICON_BUTTON}>
            <Minus size={13} aria-hidden="true" />
            Minimise
          </button>
        )}
      </div>
      {trustRow && (
        <div className="shrink-0 px-4 py-2 flex items-start gap-3 text-[12px] border-b border-warning/20 last:border-b-0">
          <span className="flex-1 min-w-0 text-text-base">{untrustedNotice(untrusted)}</span>
          <button type="button" onClick={onReviewTrust} className="shrink-0 text-brand hover:underline">
            Review and trust
          </button>
        </div>
      )}
      {listing ? (
        <ul className="min-h-0 overflow-y-auto custom-scrollbar p-1.5">
          {approvals.map((a, at) => {
            const answered = itemVersion(a) in sent;
            const about = a.sessionId ? sessionLabel?.(a.sessionId) : null;
            return (
              <li key={a.key} className="flex items-start gap-1 pr-2.5 rounded-md hover:bg-hovered">
                <button
                  type="button"
                  onClick={() => show(at)}
                  className="flex-1 min-w-0 flex items-baseline gap-3 px-2.5 py-2 text-left"
                >
                  <span className="flex-1 min-w-0">
                    <span className="block text-text-base break-words">{plainText(a.summary)}</span>
                    {about && <span className="block text-[12px] text-text-muted truncate">{plainText(about)}</span>}
                  </span>
                  <span className={`shrink-0 text-[12px] ${answered ? "text-text-muted" : "text-brand"}`}>{answered ? "Sent" : "Show"}</span>
                </button>
                <span className="flex py-2">
                  <DismissButton label={`Dismiss: ${a.summary}`} onClick={() => onDismiss(a.key)} />
                </span>
              </li>
            );
          })}
        </ul>
      ) : (
        item && (
          <WaitingItem
            key={itemVersion(item)}
            approval={item}
            paused={paused}
            picked={sent[itemVersion(item)] ?? null}
            busy={sending !== null}
            error={errors[itemVersion(item)] || null}
            about={item.sessionId ? (sessionLabel?.(item.sessionId) ?? null) : null}
            onChoose={(option) => void choose(item, option)}
            onApprove={() => onApprove(item.key)}
            onDismiss={() => onDismiss(item.key)}
            onOpenSession={onOpenSession}
          />
        )
      )}
    </section>
  );
}

/**
 * One item: its question, its background, and how to answer it. With few
 * options, only the background scrolls, so the answers stay in view. With
 * many, or in a short window, the background and answers scroll together, so
 * neither can push the other out of reach.
 */
function WaitingItem({
  approval,
  paused,
  picked,
  busy,
  error,
  about,
  onChoose,
  onApprove,
  onDismiss,
  onOpenSession,
}: {
  approval: Approval;
  paused: boolean;
  /** The option already sent, or null. */
  picked: string | null;
  /** An answer is on its way. */
  busy: boolean;
  error: string | null;
  /** What to call the session the item is about. */
  about: string | null;
  onChoose: (option: string) => void;
  onApprove: () => void;
  onDismiss: () => void;
  onOpenSession?: (sessionId: string) => void;
}) {
  const { action, detail, sessionId } = approval;
  const options = approval.options ?? [];
  const pinned = options.length <= PINNED_OPTIONS;
  const answerable = options.length > 0 || Boolean(action) || error !== null;
  return (
    <>
      <div className="shrink-0 px-4 pt-3 pb-2">
        <h3 className="text-[15px] leading-snug font-semibold text-text-base break-words">{plainText(approval.summary)}</h3>
        <div className="mt-1 flex items-center gap-3 text-[12px]">
          {about && <span className="min-w-0 truncate text-text-muted">{plainText(about)}</span>}
          {sessionId && onOpenSession && (
            <button type="button" onClick={() => onOpenSession(sessionId)} className="shrink-0 text-brand hover:underline">
              Open session
            </button>
          )}
          <button
            type="button"
            onClick={onDismiss}
            aria-label={`Dismiss: ${approval.summary}`}
            className="shrink-0 px-2.5 py-1 rounded-md border border-border-strong/60 bg-bg-input font-medium text-text-base hover:bg-surface-hover transition-colors"
          >
            Dismiss
          </button>
        </div>
      </div>
      <div
        data-testid="waiting-item-body"
        className={`min-h-0 custom-scrollbar ${
          pinned ? "flex flex-col [@media(max-height:760px)]:block [@media(max-height:760px)]:overflow-y-auto" : "overflow-y-auto"
        }`}
      >
        {detail && (
          <div
            className={`px-4 pb-2 custom-scrollbar ${
              pinned ? "min-h-0 overflow-y-auto [@media(max-height:760px)]:overflow-visible" : ""
            }`}
          >
            <LimitedMarkdown content={detail} className="text-[13px] text-text-muted" />
          </div>
        )}
        {answerable && (
          <div
            className={`px-4 pt-2.5 pb-3.5 space-y-1.5 border-t border-border-strong/30 ${
              pinned ? "shrink-0 max-h-[32vh] overflow-y-auto custom-scrollbar [@media(max-height:760px)]:max-h-none" : ""
            }`}
          >
            {action && (
              <>
                <p className="text-text-muted">{actionText(action)}</p>
                <button
                  type="button"
                  onClick={onApprove}
                  aria-label={actionText(action)}
                  className="px-3.5 py-1.5 rounded-md font-medium bg-brand hover:bg-brand-hover text-brand-text transition-colors"
                >
                  Approve
                </button>
              </>
            )}
            {options.map((option) => {
              const note = approval.optionNotes?.[option];
              return (
                <button
                  key={option}
                  type="button"
                  onClick={() => onChoose(option)}
                  disabled={paused || picked !== null || busy}
                  aria-label={option}
                  aria-description={note}
                  aria-pressed={picked === option}
                  className={`w-full flex items-center gap-3 px-3 py-2 rounded-lg border text-left transition-colors disabled:cursor-not-allowed ${
                    picked === option
                      ? "border-brand bg-brand/10"
                      : "border-border-strong/60 bg-bg-input hover:border-text-subtle hover:bg-surface-hover disabled:opacity-50 disabled:hover:border-border-strong/60 disabled:hover:bg-bg-input"
                  }`}
                >
                  <span className="flex-1 min-w-0 break-words">
                    <span className="block font-medium text-text-base">{option}</span>
                    {note && <span className="block text-[12px] text-text-muted">{plainText(note)}</span>}
                  </span>
                  {picked === option && <span className="shrink-0 text-[12px] text-text-muted">Sent</span>}
                </button>
              );
            })}
            {options.length > 0 && paused && picked === null && (
              <p className="text-[12px] text-text-muted">Resume the orchestrator to answer.</p>
            )}
            {error && (
              <p role="alert" className="text-[12px] text-danger">
                {error}
              </p>
            )}
          </div>
        )}
      </div>
    </>
  );
}
