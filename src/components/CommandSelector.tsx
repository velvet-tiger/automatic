import { uiText } from "../lib/i18n";
// Extracted from Templates.tsx so the Templates and Profiles pages share one picker.

import { useState } from "react";
import { InheritedBadge, LockedRemoveButton } from "./ProtectionBadge";
import { Plus, Search, Terminal, Trash2, X } from "lucide-react";
import type { UserCommandEntry } from "../pages/workspace/projects/types";

/** Picker for workspace commands (library machine names). */
export function CommandSelector({
  commandIds,
  available,
  onAdd,
  onRemove,
  locked = [],
  lockedLabel,
}: {
  commandIds: string[];
  available: UserCommandEntry[];
  onAdd: (id: string) => void;
  onRemove: (idx: number) => void;
  /** Ids that cannot be removed (e.g. provided by a profile). */
  locked?: string[];
  /** Name of the profile that provides an id, when one does. Renders a badge. */
  lockedLabel?: (id: string) => string | undefined;
}) {
  const [adding, setAdding] = useState(false);
  const [search, setSearch] = useState("");

  const unadded = available.filter(a => !commandIds.includes(a.id));
  const filtered = search.trim()
    ? unadded.filter(a =>
        a.id.toLowerCase().includes(search.toLowerCase()) ||
        a.description.toLowerCase().includes(search.toLowerCase())
      )
    : unadded;

  function handleAdd(id: string) {
    onAdd(id);
    setAdding(false);
    setSearch("");
  }

  function handleCancel() {
    setAdding(false);
    setSearch("");
  }

  return (
    <div>
      {/* Header */}
      <div className="flex items-center justify-between mb-3">
        <div className="flex items-center gap-2">
          <Terminal size={13} className="text-icon-agent" />
          <span className="text-[11px] font-semibold text-text-muted tracking-wider uppercase">
            {uiText("Commands")}
          </span>
        </div>
        <button
          onClick={(e) => { e.stopPropagation(); setAdding(true); }}
          className="text-[11px] text-brand hover:text-text-base flex items-center gap-1 px-2 py-1 rounded border border-brand/50 hover:border-brand hover:bg-brand/15 transition-all"
        >
          <Plus size={11} /> {uiText("Add")}
        </button>
      </div>

      {/* Empty state */}
      {commandIds.length === 0 && !adding && (
        <p className="text-[12px] text-text-muted italic pl-1">{uiText("No commands configured.")}</p>
      )}

      {/* Current list */}
      <div className="space-y-2">
        {commandIds.map((id, idx) => {
          const cmd = available.find(a => a.id === id);
          const inheritedFrom = lockedLabel?.(id);
          const isLocked = locked.includes(id) || !!inheritedFrom;
          return (
            <div key={id} className="bg-bg-input border border-border-strong/40 rounded-lg overflow-hidden">
              <div className="flex items-center gap-3 px-3 py-3 group">
                <Terminal size={20} className="text-icon-agent flex-shrink-0" />
                <div className="flex-1 min-w-0">
                  <div className="text-[13px] font-medium text-text-base">/{id}</div>
                  {cmd?.description && (
                    <div className="text-[11px] text-text-muted truncate">{cmd.description}</div>
                  )}
                </div>
                {inheritedFrom && <InheritedBadge profile={inheritedFrom} />}
                {!isLocked && (
                  <button
                    onClick={(e) => { e.stopPropagation(); onRemove(idx); }}
                    className="text-text-muted hover:text-danger opacity-0 group-hover:opacity-100 transition-all p-1 hover:bg-surface rounded flex-shrink-0"
                  >
                    <Trash2 size={12} />
                  </button>
                )}
                {isLocked && <LockedRemoveButton profile={inheritedFrom} padding="p-1" />}
              </div>
            </div>
          );
        })}
      </div>

      {/* Searchable add dropdown */}
      {adding && (
        <div className="mt-2 bg-bg-input border border-border-strong/40 rounded-lg overflow-hidden">
          <div className="flex items-center gap-2 px-3 py-2 border-b border-border-strong/40">
            <Search size={12} className="text-text-muted shrink-0" />
            <input
              type="text"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") handleCancel();
                if (e.key === "Enter" && filtered.length === 1) handleAdd(filtered[0]!.id);
              }}
              placeholder={uiText("Search commands...")}
              autoFocus
              className="flex-1 bg-transparent outline-none text-[13px] text-text-base placeholder-text-muted/50"
            />
            {search && (
              <button onClick={() => setSearch("")} className="text-text-muted hover:text-text-base transition-colors">
                <X size={11} />
              </button>
            )}
          </div>
          <div className="max-h-48 overflow-y-auto custom-scrollbar py-1">
            {filtered.length > 0 ? (
              filtered.map((a) => (
                <button
                  key={a.id}
                  onClick={() => handleAdd(a.id)}
                  className="w-full flex items-center gap-2.5 px-3 py-2 hover:bg-bg-sidebar text-left transition-colors"
                >
                  <Terminal size={14} className="text-icon-agent flex-shrink-0" />
                  <div className="min-w-0">
                    <span className="text-[13px] text-text-base font-medium">/{a.id}</span>
                    {a.description && (
                      <span className="text-[11px] text-text-muted ml-2">{a.description}</span>
                    )}
                  </div>
                </button>
              ))
            ) : (
              <p className="text-[12px] text-text-muted italic px-3 py-3">
                {unadded.length === 0 ? uiText("All commands already added.") : uiText("No commands match.")}
              </p>
            )}
          </div>
          <div className="border-t border-border-strong/40 px-3 py-2 flex items-center justify-between">
            <span className="text-[11px] text-text-muted">
              {filtered.length} {uiText("of")} {unadded.length} {uiText("command")}{unadded.length !== 1 ? uiText("s") : ""}
            </span>
            <button onClick={handleCancel} className="text-[11px] text-text-muted hover:text-text-base transition-colors">
              {uiText("Cancel")}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
