import { useEffect, useRef, useState } from "react";
import { Loader2 } from "lucide-react";
import { toTaskError } from "../../plugins/tasks/api";
import { UI2_BOX } from "../../lib/ui2Classes";
import { smallInputClass } from "../KvField";
import { ErrorNote } from "./ErrorNote";
import { PRIMARY_BUTTON, QUIET_BUTTON } from "./styles";

/**
 * Asks for a Linear API key. The key is only ever in the password field: the
 * field is uncontrolled, so React state, props and the page's HTML never hold
 * it. It is emptied after a save, on Cancel and when the form goes away. A
 * refused key stays, so the user can try again after a network fault.
 *
 * @param action The label of the button that saves.
 * @param onSubmit Checks and saves the key. Rejects when it is not saved.
 * @param onClose Closes the form, after a save too.
 */
export function LinearKeyForm({
  action,
  onSubmit,
  onClose,
}: {
  action: string;
  onSubmit: (apiKey: string) => Promise<void>;
  onClose: () => void;
}) {
  const field = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const input = field.current;
    return () => {
      if (input) input.value = "";
    };
  }, []);

  const close = () => {
    if (field.current) field.current.value = "";
    onClose();
  };

  const submit = async () => {
    const input = field.current;
    if (busy || input === null) return;
    if (input.value.trim() === "") {
      setError("Enter a Linear API key.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await onSubmit(input.value);
    } catch (raised: unknown) {
      setError(toTaskError(raised).message);
      setBusy(false);
      return;
    }
    input.value = "";
    onClose();
  };

  return (
    <form
      className={`w-full space-y-3 rounded-lg border border-border-strong/40 bg-bg-input/40 p-4 ${UI2_BOX}`}
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || busy) return;
        // Without this the drawer closes too.
        e.stopPropagation();
        close();
      }}
    >
      <label className="block space-y-1.5">
        <span className="block text-[13px] font-medium text-text-base">Linear API key</span>
        <span className="flex">
          <input
            ref={field}
            type="password"
            autoFocus
            autoComplete="off"
            spellCheck={false}
            placeholder="lin_api_…"
            readOnly={busy}
            className={smallInputClass}
          />
        </span>
      </label>
      <p className="text-[12px] leading-relaxed text-text-muted">
        In Linear, open Settings, then Security &amp; access, and create a personal API key. Read access is enough.
        Automatic keeps the key in your system keychain.
      </p>
      {error !== null && <ErrorNote message={error} />}
      <div className="flex items-center gap-2">
        <button type="submit" disabled={busy} className={PRIMARY_BUTTON}>
          {busy && <Loader2 size={12} className="animate-spin" />}
          {busy ? "Checking with Linear…" : action}
        </button>
        <button type="button" disabled={busy} onClick={close} className={QUIET_BUTTON}>
          Cancel
        </button>
      </div>
    </form>
  );
}
