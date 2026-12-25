import { useEffect, useRef, useState, type ReactNode } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { Plus } from "lucide-react";
import { FooterSelect } from "../../components/FooterSelect";
import { effortLabel } from "../../lib/agentSessions";
import {
  deleteWorkType,
  GENERAL_WORK_TYPE,
  saveWorkType,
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
 * Settings > Work types: the built-in types, which can be read and
 * duplicated, and the user's own, which save as they are edited. Shown only
 * while agents are on.
 */
export default function WorkTypes() {
  const { types, problem } = useWorkTypes();
  const [selectedId, setSelectedId] = useState(GENERAL_WORK_TYPE.id);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const own = types.filter((t) => !t.builtIn);
  const selected = types.find((t) => t.id === selectedId) ?? types[0] ?? GENERAL_WORK_TYPE;

  const run = async (what: string, action: () => Promise<void>) => {
    setError(null);
    setBusy(true);
    try {
      await action();
    } catch (e: unknown) {
      setError(`Could not ${what} the work type: ${String(e)}`);
    } finally {
      setBusy(false);
    }
  };
  const add = (from: WorkType) =>
    run("add", async () => {
      const saved = await saveWorkType({ ...from, id: "", builtIn: false });
      setSelectedId(saved.id);
    });
  const remove = (workType: WorkType) =>
    run("delete", async () => {
      const sure = await ask(`Delete "${workType.name}"? Sessions that already use it keep its instructions.`, {
        title: "Delete work type?",
        kind: "warning",
        okLabel: "Delete",
        cancelLabel: "Cancel",
      });
      if (!sure) return;
      await deleteWorkType(workType.id);
      failedDrafts.delete(workType.id);
    });

  const row = (t: WorkType) => (
    <button
      key={t.id}
      type="button"
      aria-current={t.id === selected.id}
      onClick={() => setSelectedId(t.id)}
      className={`block w-full truncate rounded-md px-2 py-1.5 text-left text-[13px] ${
        t.id === selected.id ? "bg-surface-hover text-text-base ui2:bg-selected" : "text-text-muted hover:bg-surface-hover ui2:hover:bg-hovered"
      }`}
    >
      {t.name}
    </button>
  );

  return (
    <div>
      <h2 className={`text-lg font-medium mb-1 text-text-base ${UI2_PAGE_TITLE}`}>Work types</h2>
      <p className={`text-[13px] text-text-muted mb-6 ${UI2_PAGE_INTRO}`}>
        A work type tells the agent how to plan, use sub-agents, check its work and report. You choose one when you
        start a session.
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
        <Editor
          key={selected.id}
          workType={selected}
          onLeftUnsaved={(name, reason) => setError(`"${name || "Your work type"}" has changes that are not saved: ${reason}. Open it again to fix them.`)}
          actions={(draft) => (
            <>
              <button type="button" disabled={busy || problem !== null} onClick={() => void add(copyOf(draft))} className={BUTTON}>
                Duplicate
              </button>
              {!selected.builtIn && (
                <button type="button" disabled={busy} onClick={() => void remove(selected)} className={BUTTON}>
                  Delete
                </button>
              )}
            </>
          )}
        />
      </div>
    </div>
  );
}

/** `workType` under a new name, cut so that the backend accepts it. */
function copyOf(workType: WorkType): WorkType {
  return { ...workType, name: `${Array.from(workType.name).slice(0, 50).join("")} copy` };
}

/**
 * One work type. The user's own save shortly after each change, and on
 * leaving. A change that cannot be saved is kept for the next visit, and
 * `onLeftUnsaved` is told when the user leaves with one. A built-in type is
 * read-only. `actions` draws the buttons for the type as it is shown now,
 * saved or not.
 */
function Editor({
  workType,
  actions,
  onLeftUnsaved,
}: {
  workType: WorkType;
  actions: (draft: WorkType) => ReactNode;
  onLeftUnsaved: (name: string, reason: string) => void;
}) {
  const [failed] = useState(() => failedDrafts.get(workType.id));
  const [draft, setDraft] = useState(failed?.draft ?? workType);
  const [status, setStatus] = useState<"saved" | "saving" | { error: string }>(failed ? { error: failed.error } : "saved");
  /** The draft still to be saved, or null when there is none. */
  const unsaved = useRef<WorkType | null>(failed?.draft ?? null);
  const shown = useRef(true);
  const timer = useRef<number | undefined>(undefined);
  const readOnly = workType.builtIn;

  const save = async () => {
    window.clearTimeout(timer.current);
    const next = unsaved.current;
    if (next === null) return;
    unsaved.current = null;
    try {
      await saveWorkType(next);
      failedDrafts.delete(next.id);
      // A change made meanwhile is still waiting for its own save.
      if (unsaved.current === null) setStatus("saved");
    } catch (e: unknown) {
      console.warn("[agent-sessions] could not save the work type", e);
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
    timer.current = window.setTimeout(() => void save(), SAVE_DELAY_MS);
  };
  const latestSave = useRef(save);
  latestSave.current = save;
  useEffect(() => {
    shown.current = true;
    return () => {
      shown.current = false;
      void latestSave.current();
    };
  }, []);

  const field = `w-full border border-border-strong/40 rounded-md bg-bg-input px-2.5 py-1.5 text-[13px] text-text-base outline-none focus:border-brand read-only:text-text-muted read-only:focus:border-border-strong/40 ${UI2_FIELD}`;
  return (
    <div className="min-w-0 flex-1 space-y-5">
      <div className="flex items-center gap-2">
        <span role="status" className="mr-auto text-[12px] text-text-muted">
          {readOnly ? (
            "Comes with Automatic. Duplicate it to make your own."
          ) : typeof status === "object" ? (
            <span className="text-danger ui2:text-danger-text">Not saved. {status.error}</span>
          ) : status === "saving" ? (
            "Saving…"
          ) : (
            "Saved"
          )}
        </span>
        {actions(draft)}
      </div>
      <label className="block text-[12.5px] text-text-base">
        <span className="mb-1 block font-medium">Name</span>
        <input value={draft.name} readOnly={readOnly} maxLength={60} onChange={(e) => change({ name: e.target.value })} className={field} />
      </label>
      <label className="block text-[12.5px] text-text-base">
        <span className="mb-1 block font-medium">When to use it</span>
        <input value={draft.summary} readOnly={readOnly} maxLength={200} onChange={(e) => change({ summary: e.target.value })} className={field} />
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
            readOnly={readOnly}
            onChange={(v) => change({ effort: v === KEEP ? null : v })}
          />
          <Choice
            label="Folder"
            value={draft.worktree === null ? KEEP : draft.worktree ? "worktree" : "project"}
            options={FOLDER_OPTIONS}
            readOnly={readOnly}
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
            readOnly={readOnly}
            maxLength={20_000}
            rows={18}
            spellCheck={!readOnly}
            placeholder={readOnly ? "This work type adds no instructions." : "How should the agent plan, use sub-agents, check its work and report?"}
            onChange={(e) => change({ instructions: e.target.value })}
            className={`${field} resize-y font-mono text-[12px] leading-relaxed custom-scrollbar`}
          />
        </label>
        <label className="mt-2 flex items-center gap-2 text-[12.5px] text-text-base">
          <input
            type="checkbox"
            checked={draft.subagentGuide}
            disabled={readOnly}
            onChange={(e) => change({ subagentGuide: e.target.checked })}
            className="h-4 w-4 accent-brand"
          />
          Include the guide for choosing sub-agent models
        </label>
      </div>
    </div>
  );
}

/** One starting choice: a name and a picker, or its value when it cannot be changed. */
function Choice({
  label,
  value,
  options,
  readOnly,
  onChange,
}: {
  label: string;
  value: string;
  options: { value: string; label: string }[];
  readOnly: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <div className="flex h-10 items-center justify-between gap-4 text-[13px] text-text-base">
      {label}
      {readOnly ? (
        <span className="text-[12px] text-text-muted">{options.find((o) => o.value === value)?.label ?? value}</span>
      ) : (
        <FooterSelect label={label} value={value} options={options} onChange={onChange} align="end" overPage className="text-[12px] text-text-muted" />
      )}
    </div>
  );
}
