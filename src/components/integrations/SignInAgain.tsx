import { Loader2 } from "lucide-react";
import { cancelSignIn, renewSignIn, renewTarget, useSignIns } from "../../lib/integrationSignIns";
import { needsSignInAgain, type Integration, type IntegrationConnection } from "../../lib/integrations";
import { QUIET_BUTTON, ROW_BUTTON } from "./styles";

/**
 * The button that renews an account's sign-in, for an account that needs it.
 * Shows nothing for any other account. A failure shows in `SignInNotices`.
 */
export function SignInAgain({ item, account }: { item: Integration; account: IntegrationConnection }) {
  const target = renewTarget(account.id);
  const waiting = useSignIns().running.find((attempt) => attempt.target === target);

  if (waiting) {
    return (
      <>
        <span role="status" className="flex items-center gap-1.5 whitespace-nowrap text-[12px] text-text-muted">
          <Loader2 size={12} className="animate-spin" /> {waiting.cancelling ? "Cancelling…" : "Waiting for the browser…"}
        </span>
        <button type="button" onClick={() => void cancelSignIn(target)} disabled={waiting.cancelling} className={QUIET_BUTTON}>
          Cancel
        </button>
      </>
    );
  }
  if (!needsSignInAgain(account.status)) return null;
  return (
    <button
      type="button"
      onClick={() => void renewSignIn(item, account)}
      aria-label={`Sign in again to ${account.label}`}
      className={ROW_BUTTON}
    >
      Sign in again
    </button>
  );
}
