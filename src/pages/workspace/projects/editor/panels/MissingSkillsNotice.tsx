import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { MissingSkill, ProjectProblem } from "../../types";
import { renderInlineCode } from "./inlineCode";
import { NOTICE_DANGER_BUTTON, NOTICE_PRIMARY_BUTTON, NOTICE_SECONDARY_BUTTON, NoticeRow } from "./NoticeRow";

interface MissingSkillsNoticeProps {
  problem: ProjectProblem;
  /** local_key of the open project. */
  selectedKey: string;
  /** Read-only or archived. Restoring only reads the folder, so it stays on offer. */
  readOnly: boolean;
  syncing: boolean;
  onRepaired: (projectKey: string) => Promise<void>;
}

/** The project names skills the library no longer has. Offers a repair for each. */
export function MissingSkillsNotice({ problem, selectedKey, readOnly, syncing, onRepaired }: MissingSkillsNoticeProps) {
  /** The skill being repaired, or null. */
  const [busy, setBusy] = useState<string | null>(null);
  /** The skill whose removal waits for the user's answer, or null. */
  const [confirming, setConfirming] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const repair = async (skillName: string, verb: "restore" | "remove") => {
    setBusy(skillName);
    setConfirming(null);
    setError(null);
    try {
      await invoke(verb === "restore" ? "restore_missing_skill" : "remove_missing_skill", {
        name: selectedKey,
        skillName,
      });
      await onRepaired(selectedKey);
    } catch (err) {
      setError(`Could not ${verb} "${skillName}": ${err}`);
    } finally {
      setBusy(null);
    }
  };

  return (
    <NoticeRow severity="problem" title={problem.title}>
      <div>{renderInlineCode(problem.description)}</div>
      <ul aria-label="Missing skills" className="mt-1.5 space-y-1.5">
        {(problem.missing_skills ?? []).map((skill) => (
          <MissingSkillRow
            key={skill.name}
            skill={skill}
            readOnly={readOnly}
            disabled={busy !== null || syncing}
            busy={busy === skill.name}
            confirming={confirming === skill.name}
            onRestore={() => void repair(skill.name, "restore")}
            onAskRemove={() => setConfirming(skill.name)}
            onCancelRemove={() => setConfirming(null)}
            onRemove={() => void repair(skill.name, "remove")}
          />
        ))}
      </ul>
      {error && (
        <p role="alert" className="mt-1 text-danger">
          {error}
        </p>
      )}
    </NoticeRow>
  );
}

interface MissingSkillRowProps {
  skill: MissingSkill;
  readOnly: boolean;
  disabled: boolean;
  /** This skill is being repaired. */
  busy: boolean;
  confirming: boolean;
  onRestore: () => void;
  onAskRemove: () => void;
  onCancelRemove: () => void;
  onRemove: () => void;
}

function MissingSkillRow({
  skill, readOnly, disabled, busy, confirming, onRestore, onAskRemove, onCancelRemove, onRemove,
}: MissingSkillRowProps) {
  const canRemove = !readOnly && skill.profiles.length === 0;
  return (
    <li className="flex flex-wrap items-center gap-x-3 gap-y-1">
      <div className="flex-1 min-w-0 basis-64">
        <span className="font-mono text-text-base break-all">{skill.name}</span>
        <div>{skillNote(skill, readOnly)}</div>
      </div>
      {confirming ? (
        <div role="group" aria-label={`Remove ${skill.name}?`} className="flex flex-wrap items-center gap-2 basis-full">
          <span className="flex-1 min-w-0 basis-64 text-text-base">{removalWarning(skill)}</span>
          <button type="button" onClick={onRemove} disabled={disabled} className={NOTICE_DANGER_BUTTON}>
            Remove
          </button>
          <button type="button" onClick={onCancelRemove} className={NOTICE_SECONDARY_BUTTON}>
            Cancel
          </button>
        </div>
      ) : (
        <div className="flex items-center gap-2 shrink-0">
          {skill.has_copy && (
            <button
              type="button"
              onClick={onRestore}
              disabled={disabled}
              aria-label={`Restore ${skill.name}`}
              className={NOTICE_PRIMARY_BUTTON}
            >
              {busy ? "Working…" : "Restore"}
            </button>
          )}
          {canRemove && (
            <button
              type="button"
              onClick={onAskRemove}
              disabled={disabled}
              aria-label={`Remove ${skill.name} from project`}
              className={NOTICE_SECONDARY_BUTTON}
            >
              Remove from project
            </button>
          )}
        </div>
      )}
    </li>
  );
}

/** Where the skill can come back from, and who decides whether it stays. */
function skillNote({ has_copy, profiles }: MissingSkill, readOnly: boolean): string {
  const copy = has_copy
    ? "This project has a copy. Restore puts it back in your library."
    : "This project has no copy to restore.";
  if (profiles.length > 0) {
    const names = profiles.map((name) => `"${name}"`).join(", ");
    return `${copy} It comes from the profile ${names}. To remove it, edit that profile.`;
  }
  return readOnly ? `${copy} Automatic cannot remove it while the project is read-only or archived.` : copy;
}

/** What the user confirms before a removal. */
function removalWarning({ name, has_copy }: MissingSkill): string {
  return has_copy
    ? `Remove "${name}" from this project? This also deletes the project's copy, which may be the last one. Restore it first if you want to keep it.`
    : `Remove "${name}" from this project's skills?`;
}
