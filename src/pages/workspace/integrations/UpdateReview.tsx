import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ErrorNote } from "../../../components/integrations/ErrorNote";
import type { Integration, IntegrationUpdate } from "../../../lib/integrations";
import { NOTICE_PRIMARY_BUTTON } from "../projects/editor/panels/NoticeRow";

/** What a waiting update changes, and the button that approves it. */
export function UpdateReview({
  item,
  update,
  onChanged,
}: {
  item: Integration;
  update: IntegrationUpdate;
  onChanged: () => void | Promise<void>;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const approve = async () => {
    setBusy(true);
    setError(null);
    try {
      await invoke("approve_integration_update", { id: item.id, digest: update.digest });
    } catch (err: unknown) {
      setError(`The update was not approved: ${err}`);
    }
    // A refusal can mean a newer update arrived, so read the list either way.
    await onChanged();
    setBusy(false);
  };

  return (
    <section aria-label="Update to review" className="space-y-2.5 rounded-lg border border-warning/20 bg-warning/10 px-4 py-3">
      <p className="text-[12px] font-semibold text-warning ui2:text-warning-text">
        Review the update to {item.name} {update.version}
      </p>
      {update.changes.length > 0 && (
        <ul className="list-disc space-y-1 pl-4 text-[12px] leading-relaxed text-text-base">
          {update.changes.map((change) => (
            <li key={change}>{change}</li>
          ))}
        </ul>
      )}
      <p className="text-[12px] text-text-muted">Version {item.version} stays in use until you approve this one.</p>
      {error && <ErrorNote message={error} />}
      <button type="button" onClick={() => void approve()} disabled={busy} className={NOTICE_PRIMARY_BUTTON}>
        {busy ? "Approving…" : "Approve update"}
      </button>
    </section>
  );
}
