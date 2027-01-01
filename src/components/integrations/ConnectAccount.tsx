import { useEffect, useState } from "react";
import { ExternalLink, Globe, Loader2 } from "lucide-react";
import { adoptServer, cancelSignIn, connectAccount, connectTarget, useSignIns } from "../../lib/integrationSignIns";
import {
  freeAccountName,
  joinWords,
  LINEAR_ID,
  LINEAR_SIGN_IN_NOTE,
  projectsWaitingForAccount,
  requestedPermissions,
  serverHost,
  type Integration,
  type IntegrationConnection,
} from "../../lib/integrations";
import { UI2_BOX, UI2_TAB, UI2_TAB_OFF, UI2_TAB_ON, UI2_TABS } from "../../lib/ui2Classes";
import { FooterSelect } from "../FooterSelect";
import { smallInputClass } from "../KvField";
import { PRIMARY_BUTTON, QUIET_BUTTON } from "./styles";

type Method = "sign_in" | "existing_server";

const METHODS: { id: Method; label: string }[] = [
  { id: "sign_in", label: "Sign in" },
  { id: "existing_server", label: "Use an existing server" },
];

/** The name an account gets when the user leaves the field empty. */
const DEFAULT_ACCOUNT_NAME = "My account";

/** Where the account's sign-in is used, what it may do, and which projects get it. */
function ConsentFacts({
  item,
  existing,
  projectName,
}: {
  item: Integration;
  existing: boolean;
  projectName: (localKey: string | null, name: string) => string;
}) {
  const hosts = [...new Set(item.servers.filter((server) => server.needs_sign_in).map(serverHost))];
  const permissions = requestedPermissions(item);
  const waiting = projectsWaitingForAccount(item).map((use) => projectName(use.local_key, use.name));
  return (
    <div className="space-y-1.5 text-[12px] leading-relaxed text-text-muted">
      {hosts.length > 0 && (
        <p>
          Agents use this account at <span className="break-all text-text-base">{joinWords(hosts)}</span>.
        </p>
      )}
      {!existing && permissions === null && <p>It asks for every permission the server offers.</p>}
      {!existing && permissions !== null && (
        <div>
          <p>It asks for these permissions:</p>
          <ul className="list-disc pl-4 text-text-base">
            {permissions.map((permission) => (
              <li key={permission}>{permission}</li>
            ))}
          </ul>
        </div>
      )}
      {waiting.length > 0 && (
        <p className="break-words text-text-base">
          {joinWords(waiting)} {waiting.length === 1 ? "waits" : "wait"} for an account and will use this one.
        </p>
      )}
    </div>
  );
}

/**
 * Connects one account: a browser sign-in, or a server the user already has.
 * A sign-in that waits goes on when this box closes, and a box that opens for
 * the same integration shows it. The result shows in `SignInNotices`.
 *
 * @param projectName Turns a project's key and name into the label to show.
 * @param onConnected Called once an account was added and kept.
 * @param onClose Closes the box. Leave it out where the box always shows.
 */
export function ConnectAccount({
  item,
  projectName,
  onConnected,
  onClose,
}: {
  item: Integration;
  projectName: (localKey: string | null, name: string) => string;
  onConnected?: (account: IntegrationConnection) => void;
  onClose?: () => void;
}) {
  const [method, setMethod] = useState<Method>("sign_in");
  const [label, setLabel] = useState("");
  const [server, setServer] = useState("");
  const target = connectTarget(item.id);
  const waiting = useSignIns().running.find((attempt) => attempt.target === target);
  const busy = waiting !== undefined;

  const canAdopt = item.adoptable.length > 0;
  const wanted: Method = canAdopt ? method : "sign_in";
  const shownMethod: Method = waiting ? (waiting.method === "existing_server" ? "existing_server" : "sign_in") : wanted;
  const existing = shownMethod === "existing_server";
  const shownServer = waiting?.server ?? server;

  // The last free server can be taken elsewhere while the box is open.
  useEffect(() => {
    if (server && !item.adoptable.some((option) => option.server === server)) setServer("");
  }, [server, item.adoptable]);

  const connect = async () => {
    const base = label.trim() || (existing ? server : DEFAULT_ACCOUNT_NAME);
    // A name the user typed goes as it is, so a repeat is refused and not changed.
    const name = label.trim() || freeAccountName(base, item.connections);
    const connected = await (existing ? adoptServer(item, server, name) : connectAccount(item, name));
    if (connected === null) return;
    setLabel("");
    setServer("");
    onConnected?.(connected);
  };

  const waitingForBrowser = busy && !existing;
  const action = waiting?.cancelling
    ? "Cancelling…"
    : waitingForBrowser
      ? "Waiting for the browser…"
      : busy
        ? "Connecting…"
        : existing
          ? "Use this server"
          : "Connect";
  return (
    <div className={`rounded-lg border border-border-strong/40 bg-bg-input/40 p-4 space-y-3 ${UI2_BOX}`}>
      <p className="text-[13px] font-medium text-text-base">Connect your {item.name} account</p>
      {item.id === LINEAR_ID && <p className="text-[12px] leading-relaxed text-text-muted">{LINEAR_SIGN_IN_NOTE}</p>}
      {canAdopt && (
        <div role="tablist" aria-label="How to connect" className={`inline-flex gap-1 p-1 bg-bg-sidebar rounded-lg ${UI2_TABS}`}>
          {METHODS.map(({ id, label: name }) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={shownMethod === id}
              disabled={busy}
              onClick={() => setMethod(id)}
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
          value={shownServer}
          onChange={setServer}
          disabled={busy}
          options={[
            { value: "", label: "Choose a server…", disabled: true },
            // The server being connected leaves `adoptable` before the attempt ends.
            ...[...new Set([...item.adoptable.map((option) => option.server), ...(shownServer ? [shownServer] : [])])].map(
              (name) => ({ value: name, label: name }),
            ),
          ]}
        />
      )}
      <div className="flex">
        <input
          type="text"
          value={waiting?.label ?? label}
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
      <ConsentFacts item={item} existing={existing} projectName={projectName} />
      <div className="flex items-center gap-2">
        <button type="button" onClick={() => void connect()} disabled={busy || (existing && server === "")} className={PRIMARY_BUTTON}>
          {busy ? <Loader2 size={12} className="animate-spin" /> : !existing && <Globe size={12} />}
          {action}
          {!busy && !existing && <ExternalLink size={10} />}
        </button>
        {(waitingForBrowser || (onClose && !busy)) && (
          <button
            type="button"
            onClick={() => (waitingForBrowser ? void cancelSignIn(target) : onClose?.())}
            disabled={waiting?.cancelling}
            className={QUIET_BUTTON}
          >
            Cancel
          </button>
        )}
      </div>
    </div>
  );
}
