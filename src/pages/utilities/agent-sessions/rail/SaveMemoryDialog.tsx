import { uiText } from "../../../../lib/i18n";
import { useEffect, useId, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AlertCircle, Brain, X } from "lucide-react";
import type { MemoryRecord } from "../../../../components/MemoryBrowser";
import { trackSessionMemorySaved } from "../../../../lib/analytics";
import { memorySource, suggestMemoryKey } from "../../../../lib/contextRail";
import { checkErrorText } from "../../../workspace/projects/helpers";
import { useRail } from "./RailContext";
import { loadedValue, type Loaded } from "./useRailSources";

/** Where a memory is saved, and what the dialog reads to check its key. */
export interface MemoryTarget {
  /** The project's local key or name. */
  projectKey: string;
  /** The memory's `source`, such as the session it came from. */
  source: string;
  /** The project's memories, so the dialog can warn before it replaces one. */
  memories: Loaded<MemoryRecord>;
  reloadMemories: () => Promise<void>;
  /** Runs after the memory is stored and the memories are read again, with its key. */
  onSaved: (key: string) => void;
}

/**
 * Save text selected in the conversation as a project memory. The key is
 * suggested from the text and both can be edited. The memory records the
 * session it came from as its source. The session's rail says when it is
 * saved.
 */
export function SaveMemoryDialog({ text, onClose }: { text: string; onClose: () => void }) {
  const rail = useRail();
  return (
    <MemoryDialog
      text={text}
      onClose={onClose}
      target={{
        projectKey: rail.projectKey,
        source: memorySource(rail.sessionId),
        memories: rail.memories,
        reloadMemories: rail.reloadMemories,
        onSaved: (key) => {
          trackSessionMemorySaved();
          rail.notify(`Saved as memory: ${key}`);
        },
      }}
    />
  );
}

/**
 * Save `text` as a memory of `target`'s project. The key is suggested from
 * the text and both can be edited. `store_memory` replaces a memory with
 * the same key, so the dialog asks first when the key is taken. When the
 * memories cannot be read, it says so, offers to read them again, and lets
 * the user save without that check.
 */
export function MemoryDialog({ text, target, onClose }: { text: string; target: MemoryTarget; onClose: () => void }) {
  const titleId = useId();
  const [key, setKey] = useState(() => suggestMemoryKey(text));
  const [value, setValue] = useState(text.trim());
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const memories = loadedValue(target.memories);
  const existing = memories?.[key.trim()] ?? null;
  const checking = target.memories.status === "loading";
  const readError = target.memories.status === "failed" ? target.memories.error : null;

  useEffect(() => {
    const closeOnEscape = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", closeOnEscape);
    return () => window.removeEventListener("keydown", closeOnEscape);
  }, [onClose]);

  const save = async () => {
    const k = key.trim();
    const v = value.trim();
    if (k === "" || v === "" || checking) return;
    setSaving(true);
    setError(null);
    try {
      await invoke("store_memory", { project: target.projectKey, key: k, value: v, source: target.source });
      await target.reloadMemories();
      target.onSaved(k);
      onClose();
    } catch (e: unknown) {
      setError(uiText("Could not save the memory: {0}", checkErrorText(e)));
    } finally {
      setSaving(false);
    }
  };

  const fieldClass =
    "w-full px-3 py-1.5 rounded-md border border-border-strong/40 bg-bg-input text-[12px] text-text-base outline-none focus:border-brand";

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        className="flex flex-col w-[480px] max-w-[calc(100vw-48px)] bg-bg-sidebar border border-border-strong/40 rounded-xl shadow-2xl overflow-hidden"
      >
        <div className="flex items-center gap-2 px-5 py-3 border-b border-border-strong/40">
          <Brain size={14} className="text-text-muted" aria-hidden="true" />
          <span id={titleId} className="text-[13px] font-medium text-text-base">{uiText("Save as memory")}</span>
          <button
            type="button"
            onClick={onClose}
            aria-label={uiText("Close")}
            className="ml-auto flex items-center justify-center w-6 h-6 rounded-md text-text-muted hover:bg-surface-hover hover:text-text-base"
          >
            <X size={14} />
          </button>
        </div>
        <div className="px-5 py-4 space-y-3 text-[12px]">
          <label className="block space-y-1">
            <span className="text-text-muted">{uiText("Key")}</span>
            <input value={key} onChange={(e) => setKey(e.target.value)} spellCheck={false} className={`${fieldClass} font-mono`} />
          </label>
          <label className="block space-y-1">
            <span className="text-text-muted">{uiText("Memory")}</span>
            <textarea value={value} onChange={(e) => setValue(e.target.value)} rows={5} className={`${fieldClass} resize-y`} />
          </label>
          {existing ? (
            <p role="alert" className="rounded-md border border-warning/35 bg-warning/10 px-3 py-2 text-[11px] text-warning break-words">
              {uiText("A memory with this key exists. Saving replaces it:")} {existing.value}
            </p>
          ) : readError !== null ? (
            <p role="alert" className="flex items-start gap-2 rounded-md border border-warning/35 bg-warning/10 px-3 py-2 text-[11px] text-warning">
              <span className="flex-1 break-words">
                {uiText("Could not read the project's memories, so the key is not checked:")} {readError}{uiText(". Saving replaces a memory with the same key.")}
              </span>
              <button type="button" onClick={() => void target.reloadMemories()} className="shrink-0 underline hover:text-text-base">
                {uiText("Try again")}
              </button>
            </p>
          ) : checking ? (
            <p className="text-[11px] text-text-muted">{uiText("Reading the project's memories, to check the key is free.")}</p>
          ) : (
            <p className="text-[11px] text-text-muted">{uiText("Agents read project memories through the Automatic MCP server.")}</p>
          )}
          {error && (
            <p className="flex items-start gap-2 rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-danger">
              <AlertCircle size={13} className="mt-0.5 shrink-0" aria-hidden="true" />
              <span className="break-words">{error}</span>
            </p>
          )}
        </div>
        <div className="flex justify-end gap-2 px-5 py-3 border-t border-border-strong/40">
          <button
            type="button"
            onClick={onClose}
            className="px-3 py-1.5 rounded-md border border-border-strong/40 text-[12px] text-text-base hover:bg-surface-hover"
          >
            {uiText("Cancel")}
          </button>
          <button
            type="button"
            onClick={() => void save()}
            disabled={saving || checking || key.trim() === "" || value.trim() === ""}
            className="px-3 py-1.5 rounded-md bg-brand hover:bg-brand-hover text-[12px] text-white transition-colors disabled:opacity-40"
          >
            {saving ? uiText("Saving") : existing ? uiText("Replace memory") : uiText("Save memory")}
          </button>
        </div>
      </div>
    </div>
  );
}
