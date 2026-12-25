import { X } from "lucide-react";
import { dismissSignInNotice, useSignIns } from "../../lib/integrationSignIns";
import { ErrorNote } from "./ErrorNote";

/**
 * What came of the sign-ins to the integrations in `ids`, or of every sign-in
 * when `ids` is left out. Put it where it stays when the sign-in box closes.
 */
export function SignInNotices({ ids }: { ids?: readonly string[] }) {
  const notices = useSignIns().notices.filter((notice) => ids === undefined || ids.includes(notice.integrationId));
  if (notices.length === 0) return null;
  return (
    <div className="space-y-2">
      {notices.map(({ id, tone, message }) =>
        tone === "error" ? (
          <ErrorNote key={id} message={message} onDismiss={() => dismissSignInNotice(id)} />
        ) : (
          <div
            key={id}
            role="status"
            className="flex items-start gap-2 rounded-lg border border-border-strong/40 bg-bg-input px-3 py-2 text-[12px] text-text-muted ui2:border-line"
          >
            <span className="min-w-0 flex-1 break-words">{message}</span>
            <button
              type="button"
              onClick={() => dismissSignInNotice(id)}
              aria-label="Dismiss"
              className="mt-0.5 shrink-0 opacity-70 hover:opacity-100"
            >
              <X size={12} />
            </button>
          </div>
        ),
      )}
    </div>
  );
}
