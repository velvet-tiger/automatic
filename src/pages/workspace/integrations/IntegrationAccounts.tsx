import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { Pencil, Plus, X } from "lucide-react";
import { AccountStatusBadge } from "../../../components/integrations/AccountStatusBadge";
import { ConnectAccount } from "../../../components/integrations/ConnectAccount";
import { ErrorNote } from "../../../components/integrations/ErrorNote";
import { SignInAgain } from "../../../components/integrations/SignInAgain";
import { LIST_BOX, QUIET_BUTTON, REMOVE_BUTTON, ROW_BUTTON, SECTION_LABEL } from "../../../components/integrations/styles";
import { smallInputClass } from "../../../components/KvField";
import { isHealthy, joinWords, needsAccount, type Integration, type IntegrationConnection } from "../../../lib/integrations";

function accountDetail(account: IntegrationConnection): string {
  if (!isHealthy(account.status) && account.status.message) return account.status.message;
  return account.adopted ? `Uses your MCP server ${account.server}` : "Signed in with the browser";
}

/** What disconnecting `account` does, with the projects that lose it by name. */
function disconnectQuestion(item: Integration, account: IntegrationConnection, projects: readonly string[]): string {
  const lines = [`Disconnect the ${account.label} account from ${item.name}?`];
  if (projects.length === 0) lines.push("No project uses this account.");
  else {
    lines.push(
      `${joinWords(projects)} ${projects.length === 1 ? "uses" : "use"} this account. ` +
        `Agents there cannot use ${item.name} until you choose another account.`,
    );
  }
  if (account.adopted) lines.push(`The MCP server ${account.server} stays, but it is signed out.`);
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
  return (
    <section>
      <span className={SECTION_LABEL}>Accounts ({item.connections.length})</span>
      {error && (
        <div className="mb-3">
          <ErrorNote message={error} onDismiss={() => setError(null)} />
        </div>
      )}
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
                    <SignInAgain account={account} onChanged={onChanged} onError={setError} />
                    <button
                      type="button"
                      onClick={() => void disconnect(account)}
                      disabled={busy}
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
        {adding || none ? (
          <ConnectAccount
            item={item}
            onChanged={onChanged}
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
