import { useCallback, useEffect, useId, useRef, useState, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { AlertCircle, ChevronDown, ChevronRight, Copy, Eye, EyeOff, Loader2, Pencil, Play, Plus, SquareTerminal, Trash2, X } from "lucide-react";
import { useTerminal } from "../../components/terminal/TerminalContext";
import {
  deleteProjectScript,
  groupScripts,
  listProjectScripts,
  saveProjectScript,
  scriptKey,
  setProjectScriptHidden,
  type ScriptDraft,
  type ScriptEntry,
  type ScriptList,
} from "./types";
import { useRunScript } from "./useRunScript";

const EMPTY_DRAFT: ScriptDraft = { id: "", name: "", command: "", subdirectory: "" };

/**
 * A project's Scripts area: the commands the user saved and the ones its
 * files define, each run in a new terminal tab. The files are read when the
 * area opens, when the window gets focus again, and after each change. Give
 * it `key={projectKey}`, so a change still being saved for one project cannot
 * show its scripts under another.
 */
export default function ScriptsPanel({ projectKey }: {
  /** The project's local_key. */
  projectKey: string;
}) {
  const startScript = useRunScript(projectKey, null, useTerminal().runScript);
  const [list, setList] = useState<ScriptList | null>(null);
  /** Why the last read failed. Cleared by the next one that works. */
  const [readError, setReadError] = useState<string | null>(null);
  /** Why the user's last action failed. */
  const [error, setError] = useState<string | null>(null);
  const [draft, setDraft] = useState<ScriptDraft | null>(null);
  const [showHidden, setShowHidden] = useState(false);
  // Counts the reads, so a slow earlier answer cannot replace a newer one.
  const latestRead = useRef(0);
  const heading = useRef<HTMLHeadingElement>(null);
  /** The button that opened the form. It gets the focus back. */
  const opener = useRef<HTMLElement | null>(null);

  const load = useCallback(async () => {
    const read = ++latestRead.current;
    try {
      const next = await listProjectScripts(projectKey, null);
      if (read !== latestRead.current) return;
      setList(next);
      setReadError(null);
    } catch (e: unknown) {
      if (read === latestRead.current) setReadError(`Could not read the scripts: ${String(e)}`);
    }
  }, [projectKey]);

  useEffect(() => {
    setList(null);
    setReadError(null);
    setError(null);
    setDraft(null);
    void load();
    const reload = () => void load();
    window.addEventListener("focus", reload);
    return () => {
      window.removeEventListener("focus", reload);
      latestRead.current += 1;
    };
  }, [load]);

  // Saving an unchanged copy of a found script takes away the row whose
  // button opened the form, and the focus with it.
  useEffect(() => {
    if (draft !== null || opener.current === null || opener.current.isConnected) return;
    opener.current = null;
    if (document.activeElement === document.body) heading.current?.focus();
  }, [list, draft]);

  /** Do `change`, then read the list again. Shows why when it fails, and resolves to whether it worked. */
  const apply = async (change: () => Promise<void>): Promise<boolean> => {
    setError(null);
    try {
      await change();
      await load();
      return true;
    } catch (e: unknown) {
      setError(String(e));
      return false;
    }
  };

  const run = async (script: ScriptEntry) => {
    const result = await startScript(script);
    if (result === "ignored") return;
    setError(result === "started" ? null : `Could not run ${script.name}: ${result.problem}`);
  };

  /**
   * Do `change`, which takes away the row `button` is in. When the button had
   * the keyboard focus, a row beside it gets the focus, or else the heading.
   */
  const applyToRow = async (button: HTMLElement, change: () => Promise<void>) => {
    const hadFocus = document.activeElement === button;
    const row = button.closest("li");
    const neighbour = row?.nextElementSibling ?? row?.previousElementSibling;
    const isDone = await apply(change);
    // The user may have moved on while the change was being saved.
    const isStillHere = document.activeElement === button || document.activeElement === document.body;
    if (isDone && hadFocus && isStillHere) (neighbour?.querySelector("button") ?? heading.current)?.focus();
  };

  const remove = async (button: HTMLElement, script: ScriptEntry) => {
    const { id } = script;
    if (id === null) return;
    const confirmed = await ask(`Delete "${script.name}"? This cannot be undone.`, { title: "Delete script", kind: "warning" });
    if (confirmed) await applyToRow(button, () => deleteProjectScript(projectKey, id));
  };

  const openForm = (button: HTMLElement, initial: ScriptDraft) => {
    opener.current = button;
    setDraft(initial);
  };

  const closeForm = useCallback(() => {
    setDraft(null);
    opener.current?.focus();
  }, []);

  /** Open the form on `script`: to change a saved one, or to save a copy of a found one. */
  const edit = (button: HTMLElement, script: ScriptEntry) =>
    openForm(button, {
      id: script.id ?? "",
      name: script.name === script.command ? "" : script.name,
      command: script.command,
      subdirectory: script.subdirectory,
    });

  const isEmpty = list !== null && list.scripts.length === 0 && list.hidden.length === 0;

  return (
    <div className="h-full flex flex-col overflow-hidden">
      <div className="flex items-start justify-between gap-4 px-6 py-5 border-b border-border-strong/40 shrink-0">
        <div className="flex items-start gap-3">
          <div className="p-2.5 rounded-lg bg-brand/10 border border-brand/20 shrink-0">
            <SquareTerminal size={18} className="text-brand" />
          </div>
          <div>
            <h2 ref={heading} tabIndex={-1} className="text-[15px] font-semibold text-text-base focus:outline-none">Scripts</h2>
            <p className="text-[12px] text-text-muted mt-0.5 max-w-xl">Run this project's commands in the terminal. Agents can read this list.</p>
          </div>
        </div>
        <button
          type="button"
          onClick={(e) => openForm(e.currentTarget, EMPTY_DRAFT)}
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] font-medium bg-brand text-white hover:bg-brand/90 transition-colors shrink-0"
        >
          <Plus size={13} />
          New Script
        </button>
      </div>

      <div className="flex-1 overflow-y-auto custom-scrollbar p-6 space-y-6">
        {error && (
          <Problem onDismiss={() => setError(null)}>{error}</Problem>
        )}
        {readError && <Problem>{readError}</Problem>}
        {list?.problems.map((problem) => <Problem key={problem}>{problem}</Problem>)}
        {list === null && readError === null && (
          <div className="flex items-center justify-center py-16 text-text-muted text-[12px]">
            <Loader2 size={16} className="animate-spin mr-2" />
            Loading scripts
          </div>
        )}
        {isEmpty && (
          <div className="flex flex-col items-center justify-center py-16 text-center">
            <SquareTerminal size={24} className="text-text-muted mb-3" />
            <p className="text-[13px] text-text-base font-medium mb-1">No scripts yet</p>
            <p className="text-[12px] text-text-muted max-w-sm">
              Add a command you run often. Scripts from files such as package.json or a Makefile in the project folder show here on their own.
            </p>
          </div>
        )}
        {list !== null &&
          groupScripts(list.scripts).map((group) => (
            <section key={group.title} aria-label={group.title}>
              <h3 className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-text-muted">{group.title}</h3>
              <ul className="rounded-lg border border-border-strong/40 bg-bg-input divide-y divide-border-strong/30">
                {group.scripts.map((script) => (
                  <ScriptRow key={scriptKey(script)} script={script} onRun={() => void run(script)}>
                    {script.origin === "saved" ? (
                      <>
                        <IconButton label={`Edit ${script.name}`} onClick={(e) => edit(e.currentTarget, script)}><Pencil size={12} /></IconButton>
                        <IconButton label={`Delete ${script.name}`} danger onClick={(e) => void remove(e.currentTarget, script)}><Trash2 size={12} /></IconButton>
                      </>
                    ) : (
                      <>
                        <IconButton label={`Customise ${script.name}`} onClick={(e) => edit(e.currentTarget, script)}><Copy size={12} /></IconButton>
                        <IconButton label={`Hide ${script.name}`} onClick={(e) => void applyToRow(e.currentTarget, () => setProjectScriptHidden(projectKey, script.command, true))}>
                          <EyeOff size={12} />
                        </IconButton>
                      </>
                    )}
                  </ScriptRow>
                ))}
              </ul>
            </section>
          ))}
        {list !== null && list.hidden.length > 0 && (
          <section aria-label="Hidden">
            <button
              type="button"
              aria-expanded={showHidden}
              onClick={() => setShowHidden((shown) => !shown)}
              className="flex items-center gap-1 mb-2 text-[11px] font-semibold uppercase tracking-wider text-text-muted hover:text-text-base"
            >
              {showHidden ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
              Hidden ({list.hidden.length})
            </button>
            {showHidden && (
              <ul className="rounded-lg border border-border-strong/40 bg-bg-input divide-y divide-border-strong/30">
                {list.hidden.map((script) => (
                  <ScriptRow key={scriptKey(script)} script={script}>
                    <IconButton label={`Show ${script.name}`} onClick={(e) => void applyToRow(e.currentTarget, () => setProjectScriptHidden(projectKey, script.command, false))}>
                      <Eye size={12} />
                    </IconButton>
                  </ScriptRow>
                ))}
              </ul>
            )}
          </section>
        )}
      </div>

      {draft && (
        <ScriptForm
          initial={draft}
          onCancel={closeForm}
          onSave={async (script) => {
            await saveProjectScript(projectKey, script);
            closeForm();
            await load();
          }}
        />
      )}
    </div>
  );
}

/** A red line saying what went wrong, with a dismiss button when `onDismiss` is set. */
function Problem({ children, onDismiss }: { children: ReactNode; onDismiss?: () => void }) {
  return (
    <div role="alert" className="flex items-center justify-between gap-3 px-3 py-2 rounded-lg bg-danger/10 border border-danger/30 text-danger text-[12px]">
      <span className="flex items-center gap-2 min-w-0">
        <AlertCircle size={13} className="shrink-0" />
        <span className="break-words min-w-0">{children}</span>
      </span>
      {onDismiss && (
        <button type="button" aria-label="Dismiss" onClick={onDismiss} className="hover:opacity-70">
          <X size={13} />
        </button>
      )}
    </div>
  );
}

function IconButton({ label, danger = false, onClick, children }: { label: string; danger?: boolean; onClick: (e: MouseEvent<HTMLButtonElement>) => void; children: ReactNode }) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      onClick={onClick}
      className={`w-[26px] h-[26px] flex items-center justify-center rounded-md text-text-muted transition-colors ${
        danger ? "hover:bg-danger/10 hover:text-danger" : "hover:bg-bg-sidebar hover:text-text-base"
      }`}
    >
      {children}
    </button>
  );
}

/**
 * One script: its name, the exact command, where it runs, what the file says
 * the command runs, and its buttons. A saved command wraps rather than being
 * cut, so the user can read all of it before Run.
 */
function ScriptRow({ script, onRun, children }: { script: ScriptEntry; onRun?: () => void; children: ReactNode }) {
  return (
    <li className="flex items-center gap-3 px-4 py-2.5">
      <div className="min-w-0 flex-1">
        <div className="text-[13px] font-medium text-text-base break-words">{script.name}</div>
        <div className="text-[11px] text-text-muted break-words mt-0.5">
          {script.name !== script.command && <span className="font-mono">{script.command}</span>}
          {script.subdirectory !== "" && <span> in {script.subdirectory}</span>}
        </div>
        {script.detail !== null && (
          <div className="text-[11px] text-text-muted truncate mt-0.5" title={script.detail}>
            Runs <span className="font-mono">{script.detail}</span>
          </div>
        )}
      </div>
      <div className="flex items-center gap-1 shrink-0">
        {children}
        {onRun && (
          <button
            type="button"
            aria-label={`Run ${script.name}`}
            onClick={onRun}
            className="flex items-center gap-1.5 ml-1 px-2.5 py-1 rounded-md text-[12px] border border-border-strong/50 text-text-base hover:border-brand/60 hover:text-brand transition-colors"
          >
            <Play size={11} />
            Run
          </button>
        )}
      </div>
    </li>
  );
}

/**
 * Moves Tab through a dialog's controls and round from the last to the first,
 * and back with Shift. It handles every Tab, because the macOS web view skips
 * buttons by default and would leave the dialog from its last text field.
 */
function keepTabInside(e: KeyboardEvent<HTMLElement>) {
  if (e.key !== "Tab") return;
  const controls = [...e.currentTarget.querySelectorAll<HTMLElement>("input, button:not(:disabled)")];
  const current = controls.findIndex((control) => control === document.activeElement);
  const next = e.shiftKey ? Math.max(current, 0) - 1 : current + 1;
  e.preventDefault();
  controls[(next + controls.length) % controls.length].focus();
}

/** The dialog that adds or changes a saved script. Shows the backend's reason when it refuses one. */
function ScriptForm({ initial, onCancel, onSave }: {
  initial: ScriptDraft;
  onCancel: () => void;
  onSave: (script: ScriptDraft) => Promise<void>;
}) {
  const [script, setScript] = useState(initial);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const title = useId();
  const update = (patch: Partial<ScriptDraft>) => setScript((prev) => ({ ...prev, ...patch }));

  useEffect(() => {
    const closeOnEscape = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape") onCancel();
    };
    window.addEventListener("keydown", closeOnEscape);
    return () => window.removeEventListener("keydown", closeOnEscape);
  }, [onCancel]);

  const save = async () => {
    setSaving(true);
    setError(null);
    try {
      await onSave(script);
    } catch (e: unknown) {
      setError(String(e));
      setSaving(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 px-4">
      <form
        role="dialog"
        aria-modal="true"
        aria-labelledby={title}
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
        onKeyDown={keepTabInside}
        className="w-full max-w-md rounded-xl border border-border-strong/40 bg-bg-input shadow-xl"
      >
        <h3 id={title} className="px-5 py-4 border-b border-border-strong/40 text-[14px] font-semibold text-text-base">
          {initial.id === "" ? "New Script" : "Edit Script"}
        </h3>
        <div className="px-5 py-4 space-y-3.5">
          {error && <Problem>{error}</Problem>}
          <Field
            label="Command"
            hint="Agents can read it, so do not put a password or key in it."
            value={script.command}
            placeholder="npm test -- --watch"
            autoFocus
            onChange={(command) => update({ command })}
          />
          <Field label="Name (optional)" value={script.name} placeholder={script.command.trim() || "Watch tests"} onChange={(name) => update({ name })} />
          <Field
            label="Folder (optional)"
            hint="Relative to the project folder."
            value={script.subdirectory}
            placeholder="apps/web"
            onChange={(subdirectory) => update({ subdirectory })}
          />
        </div>
        <div className="flex items-center justify-end gap-2 px-5 py-4 border-t border-border-strong/40">
          <button
            type="button"
            onClick={onCancel}
            className="px-3 py-1.5 rounded-md text-[12px] font-medium text-text-muted hover:text-text-base hover:bg-bg-sidebar transition-colors"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={saving || script.command.trim() === ""}
            className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] font-medium bg-brand text-white hover:bg-brand/90 transition-colors disabled:opacity-60"
          >
            {saving && <Loader2 size={12} className="animate-spin" />}
            Save
          </button>
        </div>
      </form>
    </div>
  );
}

function Field({ label, hint, value, placeholder, autoFocus = false, onChange }: {
  label: string;
  hint?: string;
  value: string;
  placeholder: string;
  autoFocus?: boolean;
  onChange: (value: string) => void;
}) {
  const id = useId();
  return (
    <div>
      <label htmlFor={id} className="block text-[11px] font-medium text-text-muted mb-1">{label}</label>
      <input
        id={id}
        type="text"
        value={value}
        placeholder={placeholder}
        autoFocus={autoFocus}
        autoCapitalize="off"
        autoCorrect="off"
        spellCheck={false}
        aria-describedby={hint ? `${id}-hint` : undefined}
        onChange={(e) => onChange(e.target.value)}
        className="w-full text-[12px] text-text-base bg-bg-input border border-border-strong/50 rounded-md px-2.5 py-1.5 focus:outline-none focus:ring-1 focus:ring-brand/60 focus:border-brand/60 transition-colors"
      />
      {hint && <p id={`${id}-hint`} className="mt-1 text-[11px] text-text-muted">{hint}</p>}
    </div>
  );
}
