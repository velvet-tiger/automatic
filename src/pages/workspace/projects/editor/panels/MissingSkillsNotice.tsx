import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { AffectedProject, MissingSkill, ProjectProblem, SkillRemoval, SkillRepair, SkillRestore } from "../../types";
import { removeSkillInSaveOrder } from "../../../../../lib/projectSaves";
import { renderInlineCode } from "./inlineCode";
import { NOTICE_DANGER_BUTTON, NOTICE_PRIMARY_BUTTON, NOTICE_SECONDARY_BUTTON, NoticeRow } from "./NoticeRow";

interface MissingSkillsNoticeProps {
  problem: ProjectProblem;
  /** local_key of the open project. */
  selectedKey: string;
  /** Read-only or archived. Restoring only reads the folder, so it stays on offer. */
  readOnly: boolean;
  syncing: boolean;
  /**
   * A repair ended, well or not. Shows its error, as this notice may be gone
   * after the refresh.
   */
  onRepaired: (projectKey: string, repair: SkillRepair) => Promise<void>;
}

/** A repair that waits for the user's answer. */
type Question =
  | { kind: "remove"; skillName: string }
  | ({ kind: "restore"; skillName: string } & ReplacedCopies);

/** The different copies of a skill that a restore would replace. */
interface ReplacedCopies {
  /** Other projects that hold one. */
  projects: AffectedProject[];
  /** This project's own agent folders that hold one, by path. */
  ownFolders: string[];
}

/** The project names skills the library no longer has. Offers a repair for each. */
export function MissingSkillsNotice({ problem, selectedKey, readOnly, syncing, onRepaired }: MissingSkillsNoticeProps) {
  /** The skill being repaired, or null. */
  const [busy, setBusy] = useState<string | null>(null);
  const [question, setQuestion] = useState<Question | null>(null);

  /** Run one repair. `work` returns how it ended, or null to wait for an answer. */
  const repair = async (skillName: string, verb: "restore" | "remove", work: () => Promise<SkillRepair | null>) => {
    setBusy(skillName);
    setQuestion(null);
    try {
      const ended = await work().catch((err: unknown) => ({
        removed: null,
        error: `Could not ${verb} "${skillName}": ${err}`,
      }));
      if (ended) await onRepaired(selectedKey, ended);
    } finally {
      setBusy(null);
    }
  };

  const restore = (skillName: string, acknowledged: ReplacedCopies) =>
    repair(skillName, "restore", async () => {
      const reply = await invoke<SkillRestore>("restore_missing_skill", {
        name: selectedKey,
        skillName,
        acknowledged: acknowledged.projects.map((project) => project.key),
        acknowledgedFolders: acknowledged.ownFolders,
      });
      if (reply.status === "needs_confirmation") {
        setQuestion({ kind: "restore", skillName, projects: reply.projects, ownFolders: reply.own_folders });
        return null;
      }
      return { removed: null, error: syncFailure(`"${skillName}" is back in your library`, reply.sync_error) };
    });

  const remove = (skillName: string) =>
    repair(skillName, "remove", async () => {
      const reply = await removeSkillInSaveOrder(selectedKey, skillName, () =>
        invoke<SkillRemoval>("remove_missing_skill", { name: selectedKey, skillName }),
      );
      return {
        removed: skillName,
        error: syncFailure(`"${skillName}" was removed from the project`, reply.sync_error),
      };
    });

  const answer = (asked: Question) =>
    void (asked.kind === "remove" ? remove(asked.skillName) : restore(asked.skillName, asked));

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
            question={question?.skillName === skill.name ? question : null}
            onRestore={() => void restore(skill.name, { projects: [], ownFolders: [] })}
            onAskRemove={() => setQuestion({ kind: "remove", skillName: skill.name })}
            onCancel={() => setQuestion(null)}
            onConfirm={answer}
          />
        ))}
      </ul>
    </NoticeRow>
  );
}

/** The message for a change that is saved but not synced, or null after a good sync. */
function syncFailure(done: string, syncError: string | null): string | null {
  return syncError === null ? null : `${done}, but the project could not be synced: ${syncError}`;
}

interface MissingSkillRowProps {
  skill: MissingSkill;
  readOnly: boolean;
  disabled: boolean;
  /** This skill is being repaired. */
  busy: boolean;
  /** What waits for an answer about this skill, or null. */
  question: Question | null;
  onRestore: () => void;
  onAskRemove: () => void;
  onCancel: () => void;
  onConfirm: (question: Question) => void;
}

function MissingSkillRow({
  skill, readOnly, disabled, busy, question, onRestore, onAskRemove, onCancel, onConfirm,
}: MissingSkillRowProps) {
  const canRemove = !readOnly && skill.profiles.length === 0 && skill.integrations.length === 0;
  const verb = question?.kind === "restore" ? "Restore" : "Remove";
  return (
    <li className="flex flex-wrap items-center gap-x-3 gap-y-1">
      <div className="flex-1 min-w-0 basis-64">
        <span className="font-mono text-text-base break-all">{skill.name}</span>
        <div>{skillNote(skill, readOnly)}</div>
      </div>
      {question ? (
        <div role="group" aria-label={`${verb} ${skill.name}?`} className="flex flex-wrap items-center gap-2 basis-full">
          <span className="flex-1 min-w-0 basis-64 text-text-base break-words">
            {question.kind === "restore" ? restoreWarning(question) : removalWarning(skill)}
          </span>
          <button type="button" onClick={() => onConfirm(question)} disabled={disabled} className={NOTICE_DANGER_BUTTON}>
            {verb}
          </button>
          <button type="button" onClick={onCancel} className={NOTICE_SECONDARY_BUTTON}>
            Cancel
          </button>
        </div>
      ) : (
        <div className="flex items-center gap-2 shrink-0">
          {canRestore(skill) && (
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

function canRestore({ has_copy, restore_blocked }: MissingSkill): boolean {
  return has_copy && !restore_blocked;
}

/** Where the skill can come back from, and who decides whether it stays. */
function skillNote(skill: MissingSkill, readOnly: boolean): string {
  const copy = copyNote(skill);
  const providers = [
    ...(skill.profiles.length > 0 ? [`It comes from the profile ${quoted(skill.profiles)}. To remove it, edit that profile.`] : []),
    ...(skill.integrations.length > 0
      ? [`It comes from the integration ${quoted(skill.integrations)}. To remove it, detach that integration.`]
      : []),
  ];
  if (providers.length > 0) return [copy, ...providers].join(" ");
  return readOnly ? `${copy} Automatic cannot remove it while the project is read-only or archived.` : copy;
}

function copyNote({ has_copy, restore_blocked }: MissingSkill): string {
  if (!has_copy) return "This project has no copy that can be restored.";
  return restore_blocked
    ? `This project has a copy, but it cannot be restored. ${restore_blocked}`
    : "This project has a copy. Restore puts it back in your library.";
}

function quoted(names: string[]): string {
  return names.map((name) => `"${name}"`).join(", ");
}

/** What the user confirms before a removal. */
function removalWarning(skill: MissingSkill): string {
  const ask = `Remove "${skill.name}" from this project?`;
  if (!skill.removal_deletes) return ask;
  // A restore replaces the agents' own copies, so it is no way to keep those.
  const restore = canRestore(skill) ? " Restore keeps only the copy in .agents/skills." : "";
  return `${ask} Automatic then deletes the project's copies of it, which may be the last ones. Copy the files you want to keep somewhere else first.${restore}`;
}

/** What the user confirms before a restore that replaces different copies. */
function restoreWarning({ skillName, projects, ownFolders }: { skillName: string } & ReplacedCopies): string {
  const parts: string[] = [];
  if (ownFolders.length > 0) {
    parts.push(
      ownFolders.length === 1
        ? `This project's own copy of "${skillName}" in ${quoted(ownFolders)} is different from the one that Restore uses. Restoring deletes it and puts the restored skill there.`
        : `This project's own copies of "${skillName}" in ${quoted(ownFolders)} are different from the one that Restore uses. Restoring deletes them and puts the restored skill there.`,
    );
  }
  if (projects.length > 0) {
    const names = quoted(projects.map((project) => project.name));
    parts.push(
      projects.length === 1
        ? `The project ${names} has a different copy of "${skillName}". Restoring replaces it with the restored skill.`
        : `The projects ${names} have different copies of "${skillName}". Restoring replaces them with the restored skill.`,
    );
  }
  return `${parts.join(" ")} Restore anyway?`;
}
