import { uiText } from "../../../../lib/i18n";
import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  afterSync,
  attentionNotices,
  CONFIG_APPLIES_NOTE,
  listNames,
  noticeSummary,
  splitDrift,
  SYNC_PENDING_NOTE,
  type SyncOutcome,
} from "../../../../lib/contextRail";
import type { ProjectNotice } from "../../../workspace/projects/types";
import { checkErrorText } from "../../../workspace/projects/helpers";
import { useRail } from "./RailContext";
import { Act, Actions, Item, List, Muted, Note } from "./ui";

/** Why the panel offers no sync for an archived project. */
const ARCHIVED_NOTE = "This project is archived, so Automatic does not sync it. Unarchive it in the project's settings.";

/**
 * What is wrong with the project's agent config: drift, failed checks,
 * problems, and items waiting for approval. Drift is split by what settles
 * it. "Sync now" rewrites the files a sync can fix. Files edited outside
 * Automatic need a choice in the project, so they get "Review" instead.
 * After a sync the panel checks again and says what is left. The running
 * session keeps the config it started with, so the chip then reads
 * "Restart to apply" until the session starts again.
 */
export function SyncPanel({ onDone }: { onDone?: () => void }) {
  const rail = useRail();
  const { project, notices, recheck, reloadProject } = rail.project;
  const [syncing, setSyncing] = useState(false);
  const [outcome, setOutcome] = useState<SyncOutcome | null>(null);
  const items = attentionNotices(notices);
  const driftNotice = items.find((n) => n.source.kind === "drift");
  const split = driftNotice?.source.kind === "drift" ? splitDrift(driftNotice.source.report) : null;
  const readOnly = project?.local_read_only === true || Boolean(project?.read_only_owner);
  const archived = project?.local_archived === true;

  const sync = async () => {
    setSyncing(true);
    setOutcome(null);
    try {
      await invoke("sync_project", { name: rail.projectKey });
    } catch (e: unknown) {
      setOutcome({ tone: "error", text: `Could not sync the project: ${checkErrorText(e)}` });
      setSyncing(false);
      return;
    }
    rail.markSynced();
    const [check] = await Promise.all([recheck(), reloadProject()]);
    setSyncing(false);
    const left = afterSync(check);
    if (left) {
      setOutcome(left);
      return;
    }
    rail.notify("Synced. Resume the session or start a new one to use it.");
    onDone?.();
  };

  if (items.length === 0) {
    return (
      <>
        {archived ? (
          <Muted>{ARCHIVED_NOTE}</Muted>
        ) : rail.syncPending ? (
          <Note>{SYNC_PENDING_NOTE}</Note>
        ) : (
          <Muted>{uiText("The project and its agent files are in step.")}</Muted>
        )}
        {outcome && <Note tone={outcome.tone}>{outcome.text}</Note>}
      </>
    );
  }

  return (
    <>
      <List label={uiText("Sync problems")}>
        {items.map((notice) =>
          notice.source.kind === "drift" && split ? (
            <DriftRows key={notice.id} notice={notice} split={split} onReview={() => rail.openProject("summary")} />
          ) : (
            <NoticeRow key={notice.id} notice={notice} onReview={() => rail.openProject("summary")} />
          ),
        )}
      </List>
      {split && split.needsChoice.length > 0 && (
        <Muted>
          {uiText("A sync does not change files edited outside Automatic. Review them in the project to keep or replace them.")}
        </Muted>
      )}
      {split && split.syncable.length > 0 && (
        <>
          <Note>{CONFIG_APPLIES_NOTE}</Note>
          {readOnly ? (
            <Muted>{uiText("This project is read-only on this computer, so Automatic does not write its files.")}</Muted>
          ) : archived ? (
            <Muted>{ARCHIVED_NOTE}</Muted>
          ) : (
            <Actions>
              <Act primary onClick={() => void sync()} disabled={syncing}>
                {syncing ? uiText("Syncing") : uiText("Sync now")}
              </Act>
            </Actions>
          )}
        </>
      )}
      {outcome && <Note tone={outcome.tone}>{outcome.text}</Note>}
    </>
  );
}

/** A non-drift notice, with a link to the project where it is settled. */
function NoticeRow({ notice, onReview }: { notice: ProjectNotice; onReview: () => void }) {
  const { title, detail } = noticeSummary(notice);
  return (
    <Item title={title} detail={detail}>
      <Act onClick={onReview}>{uiText("Review")}</Act>
    </Item>
  );
}

/** The drift notice as one row per remedy: files a sync rewrites, and files that need a choice. */
function DriftRows({
  notice,
  split,
  onReview,
}: {
  notice: ProjectNotice;
  split: { syncable: string[]; needsChoice: string[] };
  onReview: () => void;
}) {
  if (split.syncable.length === 0 && split.needsChoice.length === 0) {
    const { title, detail } = noticeSummary(notice);
    return <Item title={title} detail={detail} />;
  }
  return (
    <>
      {split.syncable.length > 0 && (
        <Item title={uiText("Agent files differ from the project")} detail={listNames(split.syncable)} />
      )}
      {split.needsChoice.length > 0 && (
        <Item title={uiText("Changed outside Automatic")} detail={listNames(split.needsChoice)}>
          <Act onClick={onReview}>{uiText("Review")}</Act>
        </Item>
      )}
    </>
  );
}
