import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ExternalLink, Globe, Loader2 } from "lucide-react";
import { freeAccountName, type Integration, type IntegrationConnection } from "../../lib/integrations";
import { UI2_BOX, UI2_TAB, UI2_TAB_OFF, UI2_TAB_ON, UI2_TABS } from "../../lib/ui2Classes";
import { FooterSelect } from "../FooterSelect";
import { smallInputClass } from "../KvField";
import { ErrorNote } from "./ErrorNote";
import { PRIMARY_BUTTON, QUIET_BUTTON } from "./styles";

type Method = "sign_in" | "existing_server";

const METHODS: { id: Method; label: string }[] = [
  { id: "sign_in", label: "Sign in" },
  { id: "existing_server", label: "Use an existing server" },
];

/** The name an account gets when the user leaves the field empty. */
const DEFAULT_ACCOUNT_NAME = "My account";

/**
 * Connects one account: a browser sign-in, or a server the user already has.
 *
 * The engine cannot stop a sign-in that has started. Cancel stops waiting for
 * it, and if the sign-in still completes, the account it added is removed.
 *
 * @param onChanged Called after every attempt, failed ones included, because
 *   an attempt can add the account and then fail to update the projects.
 * @param onConnected Called once an account was added and kept.
 * @param onClose Closes the box. Leave it out where the box always shows.
 */
export function ConnectAccount({
  item,
  onChanged,
  onConnected,
  onClose,
}: {
  item: Integration;
  onChanged: () => void | Promise<void>;
  onConnected?: (account: IntegrationConnection) => void;
  onClose?: () => void;
}) {
  const [method, setMethod] = useState<Method>("sign_in");
  const [label, setLabel] = useState("");
  const [server, setServer] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [cancelled, setCancelled] = useState(false);
  /** The attempt the screen is waiting for. A cancelled attempt no longer matches. */
  const attempt = useRef(0);

  const canAdopt = item.adoptable.length > 0;
  const shownMethod: Method = canAdopt ? method : "sign_in";
  const existing = shownMethod === "existing_server";

  // The last free server can be taken elsewhere while the box is open.
  useEffect(() => {
    if (server && !item.adoptable.some((option) => option.server === server)) setServer("");
  }, [server, item.adoptable]);

  const removeUnwanted = async (account: IntegrationConnection) => {
    try {
      await invoke("disconnect_integration", { connectionId: account.id });
    } catch (err: unknown) {
      setError(`The sign-in finished after you cancelled it, and the account could not be removed: ${err}`);
    }
  };

  const connect = async () => {
    const mine = ++attempt.current;
    const base = label.trim() || (existing ? server : DEFAULT_ACCOUNT_NAME);
    // A name the user typed goes as it is, so a repeat is refused and not changed.
    const name = label.trim() || freeAccountName(base, item.connections);
    setBusy(true);
    setError(null);
    setCancelled(false);
    let connected: IntegrationConnection | null = null;
    try {
      connected = existing
        ? await invoke<IntegrationConnection>("adopt_integration_server", { id: item.id, server, label: name })
        : await invoke<IntegrationConnection>("connect_integration", { id: item.id, label: name });
      if (attempt.current !== mine) await removeUnwanted(connected);
    } catch (err: unknown) {
      // A cancelled sign-in is expected to fail, so there is nothing to report.
      if (attempt.current === mine) setError(`Your ${item.name} account could not be connected: ${err}`);
    }
    await onChanged();
    if (attempt.current !== mine) return;
    setBusy(false);
    if (connected === null) return;
    setLabel("");
    setServer("");
    onConnected?.(connected);
  };

  const cancel = () => {
    if (!busy) {
      onClose?.();
      return;
    }
    attempt.current++;
    setBusy(false);
    setCancelled(true);
  };

  const waitingForBrowser = busy && !existing;
  return (
    <div className={`rounded-lg border border-border-strong/40 bg-bg-input/40 p-4 space-y-3 ${UI2_BOX}`}>
      <p className="text-[13px] font-medium text-text-base">Connect your {item.name} account</p>
      {canAdopt && (
        <div role="tablist" aria-label="How to connect" className={`inline-flex gap-1 p-1 bg-bg-sidebar rounded-lg ${UI2_TABS}`}>
          {METHODS.map(({ id, label: name }) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={shownMethod === id}
              disabled={busy}
              onClick={() => {
                setMethod(id);
                setError(null);
                setCancelled(false);
              }}
              className={`px-3 py-1.5 rounded-md text-[12px] font-medium transition-colors ${UI2_TAB} ${
                shownMethod === id
                  ? `bg-bg-base text-text-base shadow-sm ${UI2_TAB_ON} ui2:shadow-none`
                  : `text-text-muted hover:text-text-base ${UI2_TAB_OFF}`
              }`}
            >
              {name}
            </button>
          ))}
        </div>
      )}
      {existing && (
        <FooterSelect
          size="field"
          label="MCP server to use"
          value={server}
          onChange={setServer}
          disabled={busy}
          options={[
            { value: "", label: "Choose a server…", disabled: true },
            ...item.adoptable.map((option) => ({ value: option.server, label: option.server })),
          ]}
        />
      )}
      <div className="flex">
        <input
          type="text"
          value={label}
          onChange={(e) => setLabel(e.target.value)}
          disabled={busy}
          aria-label="Account name"
          placeholder="Account name, for example Work"
          className={smallInputClass.replace("font-mono", "")}
        />
      </div>
      <p className="text-[12px] leading-relaxed text-text-muted">
        {existing
          ? "Automatic uses the sign-in this server already has. The server stays in your MCP servers."
          : `${item.name} opens in your browser. Automatic keeps the sign-in in your system keychain. It is not written to project files.`}
      </p>
      {error && <ErrorNote message={error} />}
      {cancelled && (
        <p role="status" className="text-[12px] text-text-muted">
          Sign-in cancelled. No account was added.
        </p>
      )}
      <div className="flex items-center gap-2">
        <button type="button" onClick={() => void connect()} disabled={busy || (existing && server === "")} className={PRIMARY_BUTTON}>
          {busy ? <Loader2 size={12} className="animate-spin" /> : !existing && <Globe size={12} />}
          {waitingForBrowser ? "Waiting for the browser…" : busy ? "Connecting…" : existing ? "Use this server" : "Connect"}
          {!busy && !existing && <ExternalLink size={10} />}
        </button>
        {(waitingForBrowser || (onClose && !busy)) && (
          <button type="button" onClick={cancel} className={QUIET_BUTTON}>
            Cancel
          </button>
        )}
      </div>
    </div>
  );
}
