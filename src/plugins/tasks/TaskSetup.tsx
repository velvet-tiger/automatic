import { useState } from "react";
import { Check } from "lucide-react";
import type { SessionSummary } from "../../lib/agentSessions";
import { toTaskError } from "./api";
import { BOX, BUTTON, PRIMARY_BUTTON, SECTION_LABEL } from "./parts";
import { ProjectPicker } from "./ProjectPicker";
import { StatusSettings } from "./StatusSettings";
import { TaskChanges } from "./TaskChanges";
import { chooseTracker } from "./tasksStore";
import type { KeyAccount, NamedId, TaskError, TaskTracker } from "./types";
import { useLinearAccounts } from "./useLinearAccounts";

/**
 * Where a project's tasks come from: a saved Linear account and a Linear
 * project. Keys are added and changed in Integrations.
 *
 * @param tracker the choice in use, or null when there is none
 * @param problem why the saved choice cannot be used, or null
 * @param onDone goes back to the tasks, or undefined when there are none to go back to
 */
export function TaskSetup({
  projectKey,
  projectName,
  tracker,
  problem,
  sessions = null,
  onDone,
  onOpenIntegrations,
}: {
  projectKey: string;
  projectName: string;
  tracker: TaskTracker | null;
  problem: TaskError | null;
  /** The project's sessions, or null while they are not known. */
  sessions?: readonly SessionSummary[] | null;
  onDone?: () => void;
  onOpenIntegrations: () => void;
}) {
  const { accounts, error: accountsError, reload } = useLinearAccounts();
  const [pickedAccount, setPickedAccount] = useState<string | null>(tracker?.account ?? null);
  const [project, setProject] = useState<NamedId | null>(tracker?.project ?? null);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<TaskError | null>(null);

  const saved = accounts?.accounts ?? [];
  // A removed account is no choice. A single account needs no choosing, unless the project came from another one.
  const picked = saved.find((account) => account.id === pickedAccount);
  const account = picked ?? (saved.length === 1 ? saved[0]! : null);
  const chosen = account !== null && (pickedAccount === null || picked !== undefined) ? project : null;

  const chooseAccount = (next: KeyAccount) => {
    if (next.id === account?.id) return;
    setPickedAccount(next.id);
    setProject(null);
  };
  const chooseProject = (next: NamedId) => {
    if (account !== null) setPickedAccount(account.id);
    setProject(next);
  };

  const save = async (next: TaskTracker | null) => {
    setSaving(true);
    setSaveError(null);
    try {
      await chooseTracker(projectKey, next);
      onDone?.();
    } catch (raised: unknown) {
      setSaveError(toTaskError(raised));
    }
    setSaving(false);
  };

  const existing = tracker !== null || problem !== null;
  return (
    <div className="h-full w-full overflow-y-auto custom-scrollbar bg-bg-base">
      <div className="mx-auto max-w-[680px] px-8 py-8 space-y-7 pb-24">
        <header className="space-y-1.5">
          <h2 className="text-[18px] font-semibold text-text-base">
            {existing ? "Task settings" : `Where are the tasks for ${projectName}?`}
          </h2>
          <p className="text-[13px] text-text-muted">
            Automatic shows this project's tasks here. They stay in Linear. Automatic changes only their status, when you ask or as you choose here.
          </p>
        </header>
        {problem !== null && <Problem error={problem} />}
        <div className={`${BOX} flex items-center gap-3 px-4 py-3 !border-brand`}>
          <span aria-hidden="true" className="flex h-8 w-8 items-center justify-center rounded-md bg-bg-base text-[13px] font-semibold text-text-base">
            L
          </span>
          <span>
            <span className="block text-[13px] text-text-base">Linear</span>
            <span className="text-[11px] text-text-muted">
              {accounts === null ? "" : saved.length === 0 ? "Connect Linear first" : "Connected with an API key"}
            </span>
          </span>
        </div>

        {accountsError !== null && <Problem error={accountsError} onRetry={() => void reload()} />}
        {accounts === null && accountsError === null && <p className="text-[12px] text-text-muted">Loading accounts…</p>}

        {accounts !== null && saved.length === 0 && (
          <div className="space-y-3">
            <p className="text-[13px] text-text-base">
              Add a Linear API key in Integrations, then come back to choose a project.
            </p>
            <button type="button" className={PRIMARY_BUTTON} onClick={onOpenIntegrations}>
              Open Integrations
            </button>
          </div>
        )}

        {saved.length > 0 && (
          <section className="space-y-2">
            <h3 className={SECTION_LABEL}>Account</h3>
            <div role="group" aria-label="Linear account" className={`${BOX} py-1`}>
              {saved.map((option) => {
                const on = option.id === account?.id;
                return (
                  <button
                    key={option.id}
                    type="button"
                    aria-pressed={on}
                    onClick={() => chooseAccount(option)}
                    className="flex w-full items-center gap-2 px-4 py-1.5 text-left text-[12px] text-text-base hover:bg-surface-hover"
                  >
                    <Check size={12} className={`shrink-0 text-brand ${on ? "" : "opacity-0"}`} aria-hidden="true" />
                    <span className="min-w-0 truncate">{option.label}</span>
                    <span className="min-w-0 truncate text-[11px] text-text-muted">
                      {option.workspace.name}, as {option.user.name}
                    </span>
                  </button>
                );
              })}
            </div>
            <button type="button" className="text-[12px] text-text-muted underline underline-offset-2 hover:text-text-base" onClick={onOpenIntegrations}>
              Manage API keys in Integrations
            </button>
          </section>
        )}

        {account !== null && (
          <section className="space-y-2">
            <h3 className={SECTION_LABEL}>Linear project</h3>
            {chosen !== null && <p className="text-[12px] text-text-base">Chosen: {chosen.name}</p>}
            <ProjectPicker key={account.id} account={account.id} chosen={chosen} onChoose={chooseProject} />
          </section>
        )}

        {/* They belong to the saved tracker, so they go while another one is chosen in the form. */}
        {tracker !== null && account?.id === tracker.account && chosen?.id === tracker.project.id && (
          <>
            <StatusSettings projectKey={projectKey} />
            {sessions !== null && <TaskChanges projectKey={projectKey} sessions={sessions} />}
          </>
        )}

        {saveError !== null && <Problem error={saveError} />}
        <div className="flex gap-2">
          {account !== null && (
            <button
              type="button"
              className={PRIMARY_BUTTON}
              disabled={saving || chosen === null}
              onClick={() => {
                if (chosen !== null) void save({ tracker: "linear", account: account.id, project: { id: chosen.id, name: chosen.name } });
              }}
            >
              {existing ? "Save" : "Show tasks"}
            </button>
          )}
          {onDone && (
            <button type="button" className={BUTTON} disabled={saving} onClick={onDone}>
              Cancel
            </button>
          )}
          {existing && (
            <button type="button" className={`${BUTTON} ml-auto`} disabled={saving} onClick={() => void save(null)}>
              Stop showing tasks
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

function Problem({ error, onRetry }: { error: TaskError; onRetry?: () => void }) {
  return (
    <div role="alert" className="flex items-center gap-3 rounded-lg border border-warning/40 bg-warning/10 px-4 py-2.5 text-[12px] text-text-base">
      <span className="min-w-0 flex-1 break-words">{error.message}</span>
      {onRetry && (
        <button type="button" className={BUTTON} onClick={onRetry}>
          Try again
        </button>
      )}
    </div>
  );
}
