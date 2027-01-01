import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { Pencil, Plus, X } from "lucide-react";
import { AccountStatusBadge } from "../../../components/integrations/AccountStatusBadge";
import { ConnectAccount } from "../../../components/integrations/ConnectAccount";
import { ErrorNote } from "../../../components/integrations/ErrorNote";
import { SignInAgain } from "../../../components/integrations/SignInAgain";
import { SignInNotices } from "../../../components/integrations/SignInNotices";
import { LIST_BOX, QUIET_BUTTON, REMOVE_BUTTON, ROW_BUTTON, SECTION_LABEL } from "../../../components/integrations/styles";
import { smallInputClass } from "../../../components/KvField";
import { dialogName } from "../../../lib/dialogName";
import { connectTarget, renewTarget, useSignIns } from "../../../lib/integrationSignIns";
import {
  isHealthy,
  joinWords,
  LINEAR_ID,
  LINEAR_SIGN_IN_NOTE,
  needsAccount,
  type Integration,
  type IntegrationConnection,
} from "../../../lib/integrations";

function accountDetail(account: IntegrationConnection): string {
  if (!isHealthy(account.status) && account.status.message) return account.status.message;
  return account.adopted ? `Uses your MCP server ${account.server}` : "Signed in with the browser";
}

/** What disconnecting `account` does, with the projects that lose it by name. */
function disconnectQuestion(item: Integration, account: IntegrationConnection, projects: readonly string[]): string {
  const name = dialogName(item.name);
  const lines = [`Disconnect the ${dialogName(account.label)} account from ${name}?`];
  if (projects.length === 0) lines.push("No project uses this account.");
  else {
    const one = projects.length === 1;
    // The engine gives the first account to every project that waits for one.
    const next =
      item.connections.length > 1
        ? `Agents there cannot use ${name} until you choose another account.`
        : `Agents there cannot use ${name} after this. The next ${name} account you connect goes to ${one ? "this project" : "these projects"}.`;
    lines.push(`${joinWords(projects.map(dialogName))} ${one ? "uses" : "use"} this account. ${next}`);
  }
  if (account.adopted) lines.push(`The MCP server ${dialogName(account.server)} stays, but it is signed out.`);
  return lines.join("\n\n");
}

/**
 * The Accounts tab: every connected account, with rename, sign in again and
 * disconnect, and the box that connects another.
 *
 * @param projectName Turns a project's key and name into the label to show.
 */
export function IntegrationAccounts({
  item,
  checkingNames,
  projectName,
  onChanged,
}: {
  item: Integration;
  checkingNames: ReadonlySet<string>;
  projectName: (localKey: string | null, name: string) => string;
  onChanged: () => Promise<void>;
}) {
  const [adding, setAdding] = useState(false);
  const [renaming, setRenaming] = useState<{ id: string; label: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { running } = useSignIns();

  const run = async (action: () => Promise<unknown>, failure: string): Promise<boolean> => {
    setBusy(true);
    setError(null);
    let done = true;
    try {
      await action();
    } catch (err: unknown) {
      done = false;
      setError(`${failure}: ${err}`);
    }
    await onChanged();
    setBusy(false);
    return done;
  };

  const disconnect = async (account: IntegrationConnection) => {
    const projects = item.projects
      .filter((project) => project.connection_id === account.id)
      .map((project) => projectName(project.local_key, project.name));
    const confirmed = await ask(disconnectQuestion(item, account, projects), {
      title: "Disconnect account",
      kind: "warning",
    });
    if (!confirmed) return;
    await run(
      () => invoke("disconnect_integration", { connectionId: account.id }),
      `The ${account.label} account could not be disconnected`,
    );
  };

  const saveName = async (account: IntegrationConnection) => {
    const label = renaming?.label.trim() ?? "";
    if (label === "" || label === account.label) {
      setRenaming(null);
      return;
    }
    const saved = await run(
      () => invoke("rename_integration_connection", { connectionId: account.id, label }),
      "The account could not be renamed",
    );
    if (saved) setRenaming(null);
  };

  if (!needsAccount(item)) {
    return <p className="text-[13px] text-text-muted">{item.name} works without an account.</p>;
  }

  const none = item.connections.length === 0;
  const connecting = running.some((attempt) => attempt.target === connectTarget(item.id));
  const boxShown = adding || none || connecting;
  // Linear's drawer also holds the API keys of Tasks, which are other accounts.
  const linear = item.id === LINEAR_ID;
  return (
    <section>
      <span className={SECTION_LABEL}>
        {linear ? "Browser sign-in for agents" : "Accounts"} ({item.connections.length})
      </span>
      {linear && !boxShown && <p className="mb-3 text-[13px] leading-relaxed text-text-muted">{LINEAR_SIGN_IN_NOTE}</p>}
      <div className="mb-3 space-y-2 empty:hidden">
        {error && <ErrorNote message={error} onDismiss={() => setError(null)} />}
        <SignInNotices ids={[item.id]} />
      </div>
      {none && <p className="text-[13px] text-text-muted">No account is connected.</p>}
      {!none && (
        <ul className={LIST_BOX}>
          {item.connections.map((account) => (
            <li key={account.id} className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2 px-3 py-2">
              {renaming?.id === account.id ? (
                <form
                  className="flex min-w-0 flex-1 items-center gap-2"
                  onSubmit={(e) => {
                    e.preventDefault();
                    void saveName(account);
                  }}
                >
                  <input
                    type="text"
                    autoFocus
                    aria-label="Account name"
                    value={renaming.label}
                    disabled={busy}
                    onChange={(e) => setRenaming({ id: account.id, label: e.target.value })}
                    onKeyDown={(e) => {
                      if (e.key !== "Escape") return;
                      // Without this the drawer closes too.
                      e.stopPropagation();
                      setRenaming(null);
                    }}
                    className={`min-w-0 ${smallInputClass.replace("font-mono", "")}`}
                  />
                  <button type="submit" disabled={busy || renaming.label.trim() === ""} className={ROW_BUTTON}>
                    Save
                  </button>
                  <button type="button" onClick={() => setRenaming(null)} disabled={busy} className={QUIET_BUTTON}>
                    Cancel
                  </button>
                </form>
              ) : (
                <>
                  <div className="min-w-0 flex-1 basis-48">
                    <div className="group flex items-center gap-2">
                      <span className="truncate text-[13px] text-text-base">{account.label}</span>
                      <button
                        type="button"
                        onClick={() => setRenaming({ id: account.id, label: account.label })}
                        disabled={busy}
                        aria-label={`Rename ${account.label}`}
                        title="Rename"
                        className="shrink-0 rounded p-0.5 text-text-muted opacity-60 transition-opacity hover:text-text-base hover:opacity-100 focus-visible:opacity-100"
                      >
                        <Pencil size={11} />
                      </button>
                      <AccountStatusBadge item={item} status={account.status} checking={checkingNames.has(account.server)} />
                    </div>
                    <p className="truncate text-[11px] text-text-muted" title={accountDetail(account)}>
                      {accountDetail(account)}
                    </p>
                  </div>
                  <div className="flex shrink-0 items-center gap-1">
                    <SignInAgain item={item} account={account} />
                    <button
                      type="button"
                      onClick={() => void disconnect(account)}
                      // A sign-in that ends after this would store its token for an account that is gone.
                      disabled={busy || running.some((attempt) => attempt.target === renewTarget(account.id))}
                      aria-label={`Disconnect ${account.label}`}
                      className={REMOVE_BUTTON}
                    >
                      <X size={11} /> Disconnect
                    </button>
                  </div>
                </>
              )}
            </li>
          ))}
        </ul>
      )}
      <div className="mt-3">
        {boxShown ? (
          <ConnectAccount
            item={item}
            projectName={projectName}
            onConnected={() => setAdding(false)}
            onClose={none ? undefined : () => setAdding(false)}
          />
        ) : (
          <button type="button" onClick={() => setAdding(true)} className={`flex items-center gap-1 ${ROW_BUTTON}`}>
            <Plus size={12} /> Connect another account
          </button>
        )}
      </div>
    </section>
  );
}
