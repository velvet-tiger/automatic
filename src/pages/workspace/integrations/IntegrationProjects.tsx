import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { FolderGit2, Plus, X } from "lucide-react";
import { FooterSelect } from "../../../components/FooterSelect";
import { ErrorNote } from "../../../components/integrations/ErrorNote";
import { AccountStatusBadge } from "../../../components/integrations/AccountStatusBadge";
import { LIST_BOX, REMOVE_BUTTON, ROW_BUTTON, SECTION_LABEL } from "../../../components/integrations/styles";
import { accountToGive, needsAccount, type Integration, type IntegrationProjectUse } from "../../../lib/integrations";
import { dialogName } from "../../../lib/dialogName";
import { isArchived, projectKeyOf } from "../../../lib/projectIdentity";
import {
  changeProjectIntegrations,
  dismissIntegrationChangeError,
  isBusy,
  useIntegrationChange,
} from "../../../lib/projectIntegrationChanges";
import { UI2_PLAIN_PILL } from "../../../lib/ui2Classes";
import type { ProjectSummary } from "../projects/types";

const TAG = `shrink-0 px-1.5 py-0.5 rounded bg-surface text-text-muted text-[10px] font-medium ${UI2_PLAIN_PILL}`;

/** Takes the integration out of one project. Off while that project's integrations change. */
function RemoveFromProject({ projectKey, name, onRemove }: { projectKey: string; name: string; onRemove: () => void }) {
  const busy = isBusy(useIntegrationChange(projectKey));
  return (
    <button type="button" onClick={onRemove} disabled={busy} aria-label={`Remove from ${name}`} className={REMOVE_BUTTON}>
      <X size={11} /> Remove
    </button>
  );
}

/**
 * The Projects tab: the projects that use an integration, and the pickers
 * that add it to another. A read-only or archived project is listed, but it
 * cannot be changed from here.
 *
 * @param summaries Every registered project, or null until they have loaded.
 * @param summariesError Why the projects could not be loaded, or null.
 * @param onRetrySummaries Loads the projects again.
 * @param projectName Turns a project's key and name into the label to show.
 */
export function IntegrationProjects({
  item,
  summaries,
  summariesError,
  onRetrySummaries,
  projectName,
  onChanged,
}: {
  item: Integration;
  summaries: readonly ProjectSummary[] | null;
  summariesError: string | null;
  onRetrySummaries: () => Promise<void>;
  projectName: (localKey: string | null, name: string) => string;
  onChanged: () => Promise<void>;
}) {
  const [target, setTarget] = useState("");
  const [account, setAccount] = useState("");
  /** The project changed last from here, whose failure is shown. */
  const [changed, setChanged] = useState("");
  const { error } = useIntegrationChange(changed);

  const byKey = new Map((summaries ?? []).map((summary) => [projectKeyOf(summary), summary]));
  const used = new Set(item.projects.map((project) => project.local_key));
  const others = (summaries ?? [])
    .filter((summary) => !used.has(projectKeyOf(summary)) && !isArchived(summary) && summary.read_only !== true)
    .sort((a, b) => a.name.localeCompare(b.name));
  // A project added while the picker was open can no longer be chosen.
  const chosen = others.some((summary) => projectKeyOf(summary) === target) ? target : "";
  const busy = isBusy(useIntegrationChange(chosen));
  const chooseAccount = item.connections.length > 1;
  const chosenAccount = item.connections.some((c) => c.id === account) ? account : "";

  const run = async (projectKey: string, action: () => Promise<unknown>, failure: string) => {
    setChanged(projectKey);
    const done = await changeProjectIntegrations(projectKey, item.name, failure, action);
    // Another project may have been changed meanwhile, and a failure must show.
    if (!done) setChanged(projectKey);
    await onChanged();
    return done;
  };

  const add = async () => {
    const done = await run(
      chosen,
      () =>
        invoke("attach_integration_to_project", {
          projectName: chosen,
          id: item.id,
          connectionId: chooseAccount ? chosenAccount : (item.connections[0]?.id ?? null),
        }),
      `${item.name} could not be added to the project`,
    );
    if (!done) return;
    setTarget("");
    setAccount("");
  };

  const remove = async (use: IntegrationProjectUse, localKey: string) => {
    const confirmed = await ask(
      `Remove ${dialogName(item.name)} from ${dialogName(projectName(use.local_key, use.name))}? Automatic removes what it set up there. Your account stays connected.`,
      { title: "Remove from project", kind: "warning" },
    );
    if (!confirmed) return;
    await run(
      localKey,
      () => invoke("detach_integration_from_project", { projectName: localKey, id: item.id }),
      `${item.name} could not be removed from the project`,
    );
  };

  return (
    <section>
      <span className={SECTION_LABEL}>
        <span className="flex items-center gap-1.5">
          <FolderGit2 size={12} /> Used in projects ({item.projects.length})
        </span>
      </span>
      {error && (
        <div className="mb-3">
          <ErrorNote message={error} onDismiss={() => dismissIntegrationChangeError(changed)} />
        </div>
      )}
      {item.projects.length === 0 ? (
        <p className="text-[13px] text-text-muted">No project uses {item.name} yet.</p>
      ) : (
        <ul className={LIST_BOX}>
          {item.projects.map((use) => {
            const summary = use.local_key === null ? undefined : byKey.get(use.local_key);
            const connection = item.connections.find((c) => c.id === use.connection_id);
            const name = projectName(use.local_key, use.name);
            const archived = summary !== undefined && isArchived(summary);
            const readOnly = summary?.read_only === true;
            const key = use.local_key;
            return (
              <li key={key ?? use.name} className="flex items-center justify-between gap-3 px-3 py-2">
                <div className="min-w-0">
                  <div className="flex min-w-0 items-center gap-2">
                    <span className="truncate text-[13px] text-text-base">{name}</span>
                    {readOnly && <span className={TAG}>Read-only</span>}
                    {archived && <span className={TAG}>Archived</span>}
                    {!connection && <AccountStatusBadge item={item} status={undefined} />}
                  </div>
                  {connection && <p className="truncate text-[11px] text-text-muted">Uses the {connection.label} account</p>}
                  {!connection && needsAccount(item) && item.connections.length > 0 && (
                    <p className="truncate text-[11px] text-text-muted">Choose an account in the project</p>
                  )}
                </div>
                {key !== null && !archived && !readOnly && (
                  <RemoveFromProject projectKey={key} name={name} onRemove={() => void remove(use, key)} />
                )}
              </li>
            );
          })}
        </ul>
      )}
      {summariesError && (
        <div className="mt-2">
          <ErrorNote message={summariesError} onRetry={() => void onRetrySummaries()} />
        </div>
      )}
      {!(summaries === null && summariesError) && (
        <div className="mt-2 flex flex-wrap items-center gap-2">
          <FooterSelect
            size="field"
            className="flex-1 basis-48"
            label="Project to add this integration to"
            value={chosen}
            onChange={setTarget}
            disabled={busy || others.length === 0}
            options={[
              {
                value: "",
                label: summaries === null ? "Loading projects…" : others.length === 0 ? "No other projects to add it to" : "Add to project…",
              },
              ...others.map((summary) => ({
                value: projectKeyOf(summary),
                label: projectName(projectKeyOf(summary), summary.name),
              })),
            ]}
          />
          {chooseAccount && (
            <FooterSelect
              size="field"
              className="flex-1 basis-40"
              label="Account the project uses"
              value={chosenAccount}
              onChange={setAccount}
              disabled={busy || others.length === 0}
              options={[
                { value: "", label: "Choose an account…" },
                ...item.connections.map((c) => ({ value: c.id, label: c.label })),
              ]}
            />
          )}
          {chosen !== "" && !chooseAccount && accountToGive(item) && (
            <span className="max-w-48 truncate text-[12px] text-text-muted">{accountToGive(item)}</span>
          )}
          <button
            type="button"
            onClick={() => void add()}
            disabled={busy || chosen === "" || (chooseAccount && chosenAccount === "")}
            className={`flex items-center gap-1 ${ROW_BUTTON}`}
          >
            <Plus size={12} /> Add
          </button>
        </div>
      )}
    </section>
  );
}
