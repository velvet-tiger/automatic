import { useEffect, useRef, useState, type ReactNode } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { Plus } from "lucide-react";
import { FooterSelect } from "../../components/FooterSelect";
import { effortLabel } from "../../lib/agentSessions";
import { saveDefaultWorkType, useSessionDefaults, useSessionDefaultsSettled } from "../../lib/sessionDefaultsSetting";
import {
  deleteWorkType,
  GENERAL_WORK_TYPE,
  restoreWorkType,
  saveWorkType,
  startingWorkType,
  useWorkTypes,
  WORK_TYPE_EFFORTS,
  type WorkType,
} from "../../lib/workTypes";
import { UI2_BOX, UI2_BUTTON, UI2_FIELD, UI2_PAGE_INTRO, UI2_PAGE_TITLE } from "../../lib/ui2Classes";

/** How long typing pauses before a change is saved. */
const SAVE_DELAY_MS = 600;

/**
 * Changes that could not be saved, by type id, with the reason. Kept here so
 * they are still there when the user comes back to the type or the page.
 */
const failedDrafts = new Map<string, { draft: WorkType; error: string }>();

/**
 * The newest save of each type, until the list holds what it saved. An editor
 * opened again before that starts from here, not from the older list. `done`
 * never rejects. `saved` is true once the save has succeeded.
 */
const recentSaves = new Map<string, { draft: WorkType; saved: boolean; done: Promise<void> }>();

const KEEP = "keep";
const EFFORT_OPTIONS = [
  { value: KEEP, label: "No change" },
  ...WORK_TYPE_EFFORTS.map((effort) => ({ value: effort as string, label: effortLabel(effort) })),
];
const FOLDER_OPTIONS = [
  { value: KEEP, label: "No change" },
  { value: "project", label: "Project folder" },
  { value: "worktree", label: "New worktree" },
];

const BUTTON = `h-7 shrink-0 rounded-md border border-border-strong/40 bg-bg-input px-2.5 text-[12px] text-text-base hover:bg-surface-hover disabled:opacity-50 ${UI2_BUTTON}`;

/**
 * Settings > Work types: the user's own types and the built-in ones. Both save
 * as they are edited. A built-in type cannot be deleted, but its original can
 * be restored. Shown only while agents are on.
 */
export default function WorkTypes() {
  const { types, problem, loaded } = useWorkTypes();
  const [selectedId, setSelectedId] = useState(GENERAL_WORK_TYPE.id);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const own = types.filter((t) => !t.builtIn);
  const selected = types.find((t) => t.id === selectedId) ?? types[0] ?? GENERAL_WORK_TYPE;
  const defaults = useSessionDefaults();
  const defaultsSettled = useSessionDefaultsSettled();
  const defaultMissing = defaults?.work_type !== undefined && !types.some((t) => t.id === defaults.work_type);
  /** Null while it is not known, as when the user's own types cannot be read. */
  const defaultId =
    !loaded || defaults === null || (defaultMissing && problem !== null) ? null : startingWorkType(types, defaults.work_type).id;

  useEffect(() => {
    // Each save makes the list load again, so a new list holds every finished save.
    for (const [id, recent] of recentSaves) if (recent.saved) recentSaves.delete(id);
  }, [types]);

  const run = async (what: string, action: () => Promise<void>) => {
    setError(null);
    setBusy(true);
    try {
      await action();
    } catch (e: unknown) {
      setError(`Could not ${what}: ${String(e)}`);
    } finally {
      setBusy(false);
    }
  };
  const add = (from: WorkType) =>
    run("add the work type", async () => {
      const saved = await saveWorkType({ ...from, id: "", builtIn: false });
      setSelectedId(saved.id);
    });
  const makeDefault = (workType: WorkType) => run("set the default work type", () => saveDefaultWorkType(workType.id));
  const remove = (workType: WorkType, replaceDraft: ReplaceDraft) =>
    run("delete the work type", async () => {
      const sure = await ask(`Delete "${workType.name}"? Sessions that already use it keep its instructions.`, {
        title: "Delete work type?",
        kind: "warning",
        okLabel: "Delete",
        cancelLabel: "Cancel",
      });
      if (!sure) return;
      await replaceDraft(async () => {
        await deleteWorkType(workType.id);
        return null;
      });
    });
  const restore = (workType: WorkType, replaceDraft: ReplaceDraft) =>
    run("restore the work type", async () => {
      const sure = await ask(`Restore the original "${workType.name}"? Your changes to it are lost. Sessions that already use it keep its instructions.`, {
        title: "Restore work type?",
        kind: "warning",
        okLabel: "Restore",
        cancelLabel: "Cancel",
      });
      if (sure) await replaceDraft(() => restoreWorkType(workType.id));
    });

  const row = (t: WorkType) => (
    <button
      key={t.id}
      type="button"
      aria-current={t.id === selected.id}
      onClick={() => setSelectedId(t.id)}
      className={`flex w-full items-baseline gap-1.5 rounded-md px-2 py-1.5 text-left text-[13px] ${
        t.id === selected.id ? "bg-surface-hover text-text-base ui2:bg-selected" : "text-text-muted hover:bg-surface-hover ui2:hover:bg-hovered"
      }`}
    >
      <span className="min-w-0 truncate">{t.name}</span>
      {t.edited && <span className="shrink-0 text-[11.5px] text-text-subtle"> Edited</span>}
      {t.id === defaultId && <span className="ml-auto shrink-0 text-[11.5px] text-text-subtle"> Default</span>}
    </button>
  );

  return (
    <div>
      <h2 className={`text-lg font-medium mb-1 text-text-base ${UI2_PAGE_TITLE}`}>Work types</h2>
      <p className={`text-[13px] text-text-muted mb-6 ${UI2_PAGE_INTRO}`}>
        A work type tells the agent how to plan, use sub-agents, check its work and report. You choose one when you
        start a session. The default is chosen for you.
      </p>
      {(error ?? problem) && (
        <p role="alert" className="mb-4 text-[13px] text-danger ui2:text-danger-text">
          {error ?? problem}
        </p>
      )}
      <div className="flex items-start gap-8">
        <nav aria-label="Work types" className="w-48 shrink-0">
          <button
            type="button"
            disabled={busy || problem !== null}
            onClick={() => void add({ ...GENERAL_WORK_TYPE, name: "New work type", summary: "" })}
            className={`mb-4 flex items-center gap-1.5 ${BUTTON}`}
          >
            <Plus size={13} />
            New work type
          </button>
          {own.length > 0 && <h3 className="px-2 pb-1 text-[11.5px] text-text-subtle">Yours</h3>}
          {own.map(row)}
          <h3 className={`px-2 pb-1 text-[11.5px] text-text-subtle ${own.length > 0 ? "pt-4" : ""}`}>From Automatic</h3>
          {types.filter((t) => t.builtIn).map(row)}
        </nav>
        {/* Not before the list is read, or the shipped General could be saved over the user's edited one. */}
        {loaded && (
          <Editor
            // Read again when the user's file can be read again.
            key={`${selected.id}:${problem === null}`}
            locked={problem !== null}
            workType={selected}
            isDefault={selected.id === defaultId}
            onLeftUnsaved={(name, reason) => setError(`"${name || "Your work type"}" has changes that are not saved: ${reason}. Open it again to fix them.`)}
            actions={(draft, notSaved, replaceDraft) => (
              <>
                {selected.id !== defaultId && (
                  <button
                    type="button"
                    disabled={busy || problem !== null || !defaultsSettled}
                    onClick={() => void makeDefault(selected)}
                    className={BUTTON}
                  >
                    Set as default
                  </button>
                )}
                <button type="button" disabled={busy || problem !== null} onClick={() => void add(copyOf(draft))} className={BUTTON}>
                  Duplicate
                </button>
                {selected.builtIn && (selected.edited || notSaved) && (
                  <button type="button" disabled={busy || problem !== null} onClick={() => void restore(selected, replaceDraft)} className={BUTTON}>
                    Restore original
                  </button>
                )}
                {!selected.builtIn && (
                  <button type="button" disabled={busy || problem !== null} onClick={() => void remove(selected, replaceDraft)} className={BUTTON}>
                    Delete
                  </button>
                )}
              </>
            )}
          />
        )}
      </div>
    </div>
  );
}

/** `workType` under a new name, cut so that the backend accepts it. */
function copyOf(workType: WorkType): WorkType {
  return { ...workType, name: `${Array.from(workType.name).slice(0, 50).join("")} copy` };
}

/**
 * Runs `action`, which deletes or restores the type on disk, and drops the
 * editor's unsaved changes so that no late save undoes it. The editor then
 * shows the type `action` resolves to, if any. When `action` fails, the
 * changes are kept.
 */
type ReplaceDraft = (action: () => Promise<WorkType | null>) => Promise<void>;

/**
 * One work type. It saves shortly after each change, and on leaving. A change
 * that cannot be saved is kept for the next visit, and `onLeftUnsaved` is told
 * when the user leaves with one. `actions` draws the buttons for the type as
 * it is shown now, saved or not. `locked` stops changes while the user's file
 * cannot be read: the type shown may not be the one they saved.
 */
function Editor({
  workType,
  isDefault,
  locked,
  actions,
  onLeftUnsaved,
}: {
  workType: WorkType;
  /** New sessions start with this type. */
  isDefault: boolean;
  locked: boolean;
  /** `notSaved` is true when the last save failed. */
  actions: (draft: WorkType, notSaved: boolean, replaceDraft: ReplaceDraft) => ReactNode;
  onLeftUnsaved: (name: string, reason: string) => void;
}) {
  const [failed] = useState(() => failedDrafts.get(workType.id));
  const [draft, setDraft] = useState(() => failed?.draft ?? recentSaves.get(workType.id)?.draft ?? workType);
  const [status, setStatus] = useState<"saved" | "saving" | { error: string }>(failed ? { error: failed.error } : "saved");
  /** The draft still to be saved, or null when there is none. */
  const unsaved = useRef<WorkType | null>(failed?.draft ?? null);
  const shown = useRef(true);
  const timer = useRef<number | undefined>(undefined);

  const save = () => {
    window.clearTimeout(timer.current);
    const next = unsaved.current;
    if (next === null) return;
    unsaved.current = null;
    const recent = { draft: next, saved: false, done: Promise.resolve() };
    recentSaves.set(next.id, recent);
    recent.done = send(next, recent);
  };
  const send = async (next: WorkType, recent: { saved: boolean }) => {
    try {
      await saveWorkType(next);
      recent.saved = true;
      failedDrafts.delete(next.id);
      // A change made meanwhile is still waiting for its own save.
      if (unsaved.current === null) setStatus("saved");
    } catch (e: unknown) {
      console.warn("[agent-sessions] could not save the work type", e);
      if (recentSaves.get(next.id) === recent) recentSaves.delete(next.id);
      if (unsaved.current !== null) return;
      unsaved.current = next;
      failedDrafts.set(next.id, { draft: next, error: String(e) });
      if (shown.current) setStatus({ error: String(e) });
      else onLeftUnsaved(next.name, String(e));
    }
  };
  const change = (part: Partial<WorkType>) => {
    const next = { ...draft, ...part };
    setDraft(next);
    unsaved.current = next;
    setStatus("saving");
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(save, SAVE_DELAY_MS);
  };
  const replaceDraft: ReplaceDraft = async (action) => {
    window.clearTimeout(timer.current);
    const held = unsaved.current;
    unsaved.current = null;
    // A save that lands after the action would undo it.
    await recentSaves.get(workType.id)?.done;
    try {
      const next = await action();
      window.clearTimeout(timer.current);
      unsaved.current = null;
      failedDrafts.delete(workType.id);
      recentSaves.delete(workType.id);
      if (next) setDraft(next);
      setStatus("saved");
    } catch (e: unknown) {
      unsaved.current ??= held;
      save();
      throw e;
    }
  };
  const latestSave = useRef(save);
  latestSave.current = save;
  useEffect(() => {
    shown.current = true;
    return () => {
      shown.current = false;
      latestSave.current();
    };
  }, []);

  const field = `w-full border border-border-strong/40 rounded-md bg-bg-input px-2.5 py-1.5 text-[13px] text-text-base outline-none focus:border-brand ${UI2_FIELD}`;
  return (
    <div className="min-w-0 flex-1 space-y-5">
      <div className="flex items-center gap-2">
        <span role="status" className="mr-auto text-[12px] text-text-muted">
          {typeof status === "object" ? (
            <span className="text-danger ui2:text-danger-text">Not saved. {status.error}</span>
          ) : status === "saving" ? (
            "Saving…"
          ) : (
            "Saved"
          )}
        </span>
        {actions(draft, typeof status === "object", replaceDraft)}
      </div>
      <fieldset disabled={locked} className="min-w-0 space-y-5 disabled:opacity-60">
        {isDefault && (
          <p className="text-[12px] text-text-muted ui2:text-text-subtle">
            The New session screen starts with this work type. Its instructions and starting choices apply to every session you start there, unless you change them or pick another type.
          </p>
        )}
        <label className="block text-[12.5px] text-text-base">
          <span className="mb-1 block font-medium">Name</span>
          <input value={draft.name} maxLength={60} onChange={(e) => change({ name: e.target.value })} className={field} />
        </label>
        <label className="block text-[12.5px] text-text-base">
          <span className="mb-1 block font-medium">When to use it</span>
          <input value={draft.summary} maxLength={200} onChange={(e) => change({ summary: e.target.value })} className={field} />
        </label>
        <section>
          <h3 className="text-[12.5px] font-medium text-text-base">Starting choices</h3>
          <p className="mb-2 text-[12px] text-text-muted ui2:text-text-subtle">
            Filled in when you pick this work type. You can still change them before the session starts.
          </p>
          <div className={`divide-y divide-border-strong/40 rounded-lg border border-border-strong/40 bg-bg-input px-3 ${UI2_BOX}`}>
            <Choice
              label="Effort"
              value={draft.effort ?? KEEP}
              options={EFFORT_OPTIONS}
              onChange={(v) => change({ effort: v === KEEP ? null : v })}
            />
            <Choice
              label="Folder"
              value={draft.worktree === null ? KEEP : draft.worktree ? "worktree" : "project"}
              options={FOLDER_OPTIONS}
              onChange={(v) => change({ worktree: v === KEEP ? null : v === "worktree" })}
            />
          </div>
        </section>
        <div>
          <label className="block text-[12.5px] text-text-base">
            <span className="block font-medium">Instructions</span>
            <span className="mb-2 block text-[12px] text-text-muted ui2:text-text-subtle">
              Added to the session when it starts. Later edits apply to new sessions only.
            </span>
            <textarea
              value={draft.instructions}
              maxLength={20_000}
              rows={18}
              spellCheck
              placeholder="How should the agent plan, use sub-agents, check its work and report?"
              onChange={(e) => change({ instructions: e.target.value })}
              className={`${field} resize-y font-mono text-[12px] leading-relaxed custom-scrollbar`}
            />
          </label>
          <label className="mt-2 flex items-center gap-2 text-[12.5px] text-text-base">
            <input
              type="checkbox"
              checked={draft.subagentGuide}
              onChange={(e) => change({ subagentGuide: e.target.checked })}
              className="h-4 w-4 accent-brand"
            />
            Include the guide for choosing sub-agent models
          </label>
        </div>
      </fieldset>
    </div>
  );
}

/** One starting choice: a name and a picker. */
function Choice({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: string;
  options: { value: string; label: string }[];
  onChange: (value: string) => void;
}) {
  return (
    <div className="flex h-10 items-center justify-between gap-4 text-[13px] text-text-base">
      {label}
      <FooterSelect label={label} value={value} options={options} onChange={onChange} align="end" overPage className="text-[12px] text-text-muted" />
    </div>
  );
}
