import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { attentionNotices, CONFIG_APPLIES_NOTE, noticeSummary } from "../../../../lib/contextRail";
import { checkErrorText } from "../../../workspace/projects/helpers";
import { useRail } from "./RailContext";
import { Act, Actions, Item, List, Muted, Note } from "./ui";

/**
 * What is wrong with the project's agent config: drift, failed checks,
 * problems, and items waiting for approval. "Sync now" writes the project's
 * config to disk again. The session keeps the config it started with.
 */
export function SyncPanel({ onDone }: { onDone?: () => void }) {
  const rail = useRail();
  const { project, notices, recheck, reloadProject } = rail.project;
  const [syncing, setSyncing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const items = attentionNotices(notices);
  const hasDrift = items.some((n) => n.source.kind === "drift");
  const readOnly = project?.local_read_only === true || Boolean(project?.read_only_owner);

  const sync = async () => {
    setSyncing(true);
    setError(null);
    try {
      await invoke("sync_project", { name: rail.projectKey });
      await Promise.all([recheck(), reloadProject()]);
      rail.notify("Synced. The session uses it when you resume it or start a new one.");
      onDone?.();
    } catch (e: unknown) {
      setError(`Could not sync the project: ${checkErrorText(e)}`);
    } finally {
      setSyncing(false);
    }
  };

  if (items.length === 0) return <Muted>The project and its agent files are in step.</Muted>;

  return (
    <>
      <List label="Sync problems">
        {items.map((notice) => {
          const { title, detail } = noticeSummary(notice);
          return (
            <Item key={notice.id} title={title} detail={detail}>
              {notice.source.kind !== "drift" && (
                <Act onClick={() => rail.openProject("summary")}>Review</Act>
              )}
            </Item>
          );
        })}
      </List>
      {hasDrift && (
        <>
          <Note tone="warn">{CONFIG_APPLIES_NOTE}</Note>
          {readOnly ? (
            <Muted>This project is read-only on this computer, so Automatic does not write its files.</Muted>
          ) : (
            <Actions>
              <Act primary onClick={() => void sync()} disabled={syncing}>
                {syncing ? "Syncing" : "Sync now"}
              </Act>
            </Actions>
          )}
        </>
      )}
      {error && <Note tone="error">{error}</Note>}
    </>
  );
}
