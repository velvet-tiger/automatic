import { useEffect, useId, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AlertCircle, Brain, X } from "lucide-react";
import { trackMemoryStored } from "../../../../lib/analytics";
import { memorySource, suggestMemoryKey } from "../../../../lib/contextRail";
import { checkErrorText } from "../../../workspace/projects/helpers";
import { useRail } from "./RailContext";

/**
 * Save text selected in the conversation as a project memory. The key is
 * suggested from the text and both can be edited. The memory records the
 * session it came from as its source.
 */
export function SaveMemoryDialog({ text, onClose }: { text: string; onClose: () => void }) {
  const rail = useRail();
  const titleId = useId();
  const [key, setKey] = useState(() => suggestMemoryKey(text));
  const [value, setValue] = useState(text.trim());
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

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
    if (k === "" || v === "") return;
    setSaving(true);
    setError(null);
    try {
      await invoke("store_memory", { project: rail.projectKey, key: k, value: v, source: memorySource(rail.sessionId) });
      trackMemoryStored(rail.projectKey, k);
      await rail.reloadMemories();
      rail.notify(`Saved as memory: ${k}`);
      onClose();
    } catch (e: unknown) {
      setError(`Could not save the memory: ${checkErrorText(e)}`);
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
          <span id={titleId} className="text-[13px] font-medium text-text-base">Save as memory</span>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close"
            className="ml-auto flex items-center justify-center w-6 h-6 rounded-md text-text-muted hover:bg-surface-hover hover:text-text-base"
          >
            <X size={14} />
          </button>
        </div>
        <div className="px-5 py-4 space-y-3 text-[12px]">
          <label className="block space-y-1">
            <span className="text-text-muted">Key</span>
            <input value={key} onChange={(e) => setKey(e.target.value)} spellCheck={false} className={`${fieldClass} font-mono`} />
          </label>
          <label className="block space-y-1">
            <span className="text-text-muted">Memory</span>
            <textarea value={value} onChange={(e) => setValue(e.target.value)} rows={5} className={`${fieldClass} resize-y`} />
          </label>
          <p className="text-[11px] text-text-muted">Agents read project memories through the Automatic MCP server.</p>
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
            Cancel
          </button>
          <button
            type="button"
            onClick={() => void save()}
            disabled={saving || key.trim() === "" || value.trim() === ""}
            className="px-3 py-1.5 rounded-md bg-brand hover:bg-brand-hover text-[12px] text-white transition-colors disabled:opacity-40"
          >
            {saving ? "Saving" : "Save memory"}
          </button>
        </div>
      </div>
    </div>
  );
}
