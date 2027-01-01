import { useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { Plus, X } from "lucide-react";
import { dialogName } from "../../lib/dialogName";
import { joinWords } from "../../lib/integrations";
import { addKey, toTaskError } from "../../plugins/tasks/api";
import { removeAccount, replaceAccountKey } from "../../plugins/tasks/tasksStore";
import type { KeyAccount, RemovedKeyAccount } from "../../plugins/tasks/types";
import type { LinearAccounts } from "../../plugins/tasks/useLinearAccounts";
import { ErrorNote } from "./ErrorNote";
import { LinearKeyForm } from "./LinearKeyForm";
import { LIST_BOX, REMOVE_BUTTON, ROW_BUTTON, SECTION_LABEL } from "./styles";

const LOST_PROJECTS = "Projects that use it stop showing tasks until you choose another account.";

/** A name for use between double quotes, which one of its own could end early. */
const quoted = (name: string) => `"${dialogName(name).replace(/["\u201C-\u201F\u00AB\u00BB\uFF02]/g, "'")}"`;

/** What removing an account does. A damaged one, which is null, has no name to show. */
function removeQuestion(account: KeyAccount | null): string {
  return account === null
    ? `Remove this damaged Linear account?\n\nAutomatic cannot read its name. It deletes the saved key and cannot get it back. ${LOST_PROJECTS}`
    : `Remove the API key for ${quoted(account.label)}?\n\nAutomatic deletes it from your keychain and cannot get it back. ${LOST_PROJECTS}`;
}

function removedNotice({ projects, warning }: RemovedKeyAccount): string | null {
  if (warning !== null) return warning;
  if (projects.length === 0) return null;
  return projects.length === 1
    ? `This project needs another account: ${joinWords(projects)}.`
    : `These projects need another account: ${projects.join(", ")}.`;
}

/**
 * The Linear API keys that Tasks reads with: add, replace and remove. They are
 * separate from the browser sign-in that agents use, and do not depend on the
 * Tasks plugin or on Linear's integration.
 *
 * @param keys The saved accounts, as the page read them.
 */
export function LinearKeys({ keys }: { keys: LinearAccounts }) {
  const { accounts, error: readError, reload } = keys;
  /** "add", or the id of the account that gets another key. */
  const [form, setForm] = useState<string | null>(null);
  const [removing, setRemoving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const open = (next: string) => {
    setError(null);
    setNotice(null);
    setForm(next);
  };

  const remove = async (id: string, account: KeyAccount | null) => {
    setError(null);
    setNotice(null);
    const confirmed = await ask(removeQuestion(account), { title: "Remove API key", kind: "warning" });
    if (!confirmed) return;
    setRemoving(true);
    try {
      setNotice(removedNotice(await removeAccount(id)));
    } catch (raised: unknown) {
      setError(toTaskError(raised).message);
    }
    await reload();
    setRemoving(false);
  };

  const removeButton = (id: string, account: KeyAccount | null) => (
    <button
      type="button"
      disabled={removing}
      onClick={() => void remove(id, account)}
      aria-label={account === null ? "Remove damaged account" : `Remove ${account.label}`}
      className={REMOVE_BUTTON}
    >
      <X size={11} /> Remove
    </button>
  );

  const saved = accounts?.accounts ?? [];
  const damaged = accounts?.damaged ?? [];
  const none = saved.length === 0 && damaged.length === 0;
  return (
    <section aria-label="API keys for Tasks" className="space-y-3">
      <div>
        <span className={SECTION_LABEL}>API keys for Tasks</span>
        <p className="text-[13px] leading-relaxed text-text-muted">
          Tasks reads your Linear tasks with a personal API key. Agents do not use it.
        </p>
      </div>
      {readError !== null && <ErrorNote message={readError.message} onRetry={() => void reload()} />}
      {error !== null && <ErrorNote message={error} onDismiss={() => setError(null)} />}
      {notice !== null && (
        <p role="status" className="break-words text-[12px] text-text-base">
          {notice}
        </p>
      )}
      {accounts === null && readError === null && <p className="text-[13px] text-text-muted">Loading API keys…</p>}
      {accounts !== null && none && readError === null && <p className="text-[13px] text-text-muted">No API key yet.</p>}
      {!none && (
        <ul className={LIST_BOX}>
          {saved.map((account) => (
            <li key={account.id} className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2 px-3 py-2">
              <div className="min-w-0 flex-1 basis-48">
                <span className="block truncate text-[13px] text-text-base">{account.label}</span>
                <p className="truncate text-[11px] text-text-muted">
                  {account.workspace.name}, as {account.user.name}
                </p>
              </div>
              <div className="flex shrink-0 items-center gap-1">
                <button
                  type="button"
                  disabled={removing || form === account.id}
                  onClick={() => open(account.id)}
                  aria-label={`Replace key for ${account.label}`}
                  className={ROW_BUTTON}
                >
                  Replace key
                </button>
                {removeButton(account.id, account)}
              </div>
              {form === account.id && (
                <LinearKeyForm
                  action="Save key"
                  onSubmit={async (apiKey) => {
                    await replaceAccountKey(account, apiKey);
                    await reload();
                  }}
                  onClose={() => setForm(null)}
                />
              )}
            </li>
          ))}
          {damaged.map(({ id }) => (
            <li key={id} className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2 px-3 py-2">
              <div className="min-w-0 flex-1 basis-48">
                <span className="block text-[13px] text-text-base">Damaged account</span>
                <p className="text-[11px] text-text-muted">
                  Automatic cannot read its details. Remove it, then add the key again.
                </p>
              </div>
              {removeButton(id, null)}
            </li>
          ))}
        </ul>
      )}
      {form === "add" && (
        <LinearKeyForm
          key="add"
          action="Add key"
          onSubmit={async (apiKey) => {
            await addKey(apiKey);
            await reload();
          }}
          onClose={() => setForm(null)}
        />
      )}
      {accounts !== null && form !== "add" && (
        <button type="button" disabled={removing} onClick={() => open("add")} className={`flex items-center gap-1 ${ROW_BUTTON}`}>
          <Plus size={12} /> Add API key
        </button>
      )}
    </section>
  );
}
