import { useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Loader2 } from "lucide-react";
import { needsSignInAgain, type IntegrationConnection } from "../../lib/integrations";
import { QUIET_BUTTON, ROW_BUTTON } from "./styles";

/**
 * The button that renews an account's sign-in, for an account that needs it.
 * Shows nothing for any other account.
 *
 * Cancel stops waiting. The engine cannot stop the sign-in itself, so one the
 * user still completes in the browser counts, and the list then shows it.
 *
 * @param onChanged Called after every attempt, so the status shown is current.
 * @param onError Receives why an attempt failed, and null when a new one starts.
 */
export function SignInAgain({
  account,
  onChanged,
  onError,
}: {
  account: IntegrationConnection;
  onChanged: () => void | Promise<void>;
  onError: (message: string | null) => void;
}) {
  const [waiting, setWaiting] = useState(false);
  /** The attempt the button is waiting for. A cancelled attempt no longer matches. */
  const attempt = useRef(0);

  if (!waiting && !needsSignInAgain(account.status)) return null;

  const signIn = async () => {
    const mine = ++attempt.current;
    setWaiting(true);
    onError(null);
    try {
      await invoke("sign_in_integration", { connectionId: account.id });
    } catch (err: unknown) {
      // A cancelled sign-in is expected to fail, so there is nothing to report.
      if (attempt.current === mine) onError(`The ${account.label} account could not be signed in: ${err}`);
    }
    await onChanged();
    if (attempt.current === mine) setWaiting(false);
  };

  const cancel = () => {
    attempt.current++;
    setWaiting(false);
  };

  if (!waiting) {
    return (
      <button type="button" onClick={() => void signIn()} aria-label={`Sign in again to ${account.label}`} className={ROW_BUTTON}>
        Sign in again
      </button>
    );
  }
  return (
    <>
      <span role="status" className="flex items-center gap-1.5 whitespace-nowrap text-[12px] text-text-muted">
        <Loader2 size={12} className="animate-spin" /> Waiting for the browser…
      </span>
      <button type="button" onClick={cancel} className={QUIET_BUTTON}>
        Cancel
      </button>
    </>
  );
}
