import { useRef, useState } from "react";
import { Pencil, Trash2 } from "lucide-react";
import { MarkdownPreview } from "../../../components/MarkdownPreview";
import { whenLabel } from "../../../lib/agentSessions";
import { clockLabel, noteMatches, noteTitle } from "../../../lib/orchestratorActivity";
import { plainText, removeOrchestratorNote, setOrchestratorNote, type Ledger, type NoteAuthor } from "../../../lib/orchestrators";

/** Who wrote a note, as the list and the reader say it. */
function authorText(by: NoteAuthor): string {
  return by === "user" ? "Written by you" : "Written by the orchestrator";
}

/** Who wrote an earlier text, as the Changes list says it. */
function writerText(by: NoteAuthor): string {
  return by === "user" ? "You" : "The orchestrator";
}

/**
 * The Notes tab: the notes the orchestrator and the user keep for later
 * runs. A list on the left, newest update first, and a reader on the right
 * that shows the selected note as markdown. The user can edit or delete a
 * note here. Edits save when the editor loses focus, and Escape cancels
 * one. A delete asks once more, inline. The Changes list shows the earlier
 * texts of the note. A box above the list filters notes by title and text.
 * The first listed note is selected until the user picks another. A pick
 * lasts across ledger reads while its note still exists. `id` is the
 * orchestrator the notes belong to.
 */
export default function OrchestratorNotes({ id, notes }: { id: string; notes: Ledger["notes"] }) {
  const [picked, setPicked] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [editingKey, setEditingKey] = useState<string | null>(null);
  const [deleteKey, setDeleteKey] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Set by Escape, so the blur that follows does not save the edit.
  const cancelled = useRef(false);
  const entries = Object.entries(notes).sort(([, a], [, b]) => b.at.localeCompare(a.at));
  if (entries.length === 0) {
    return <p className="px-6 py-5 text-[13px] text-text-muted">No notes yet. The orchestrator writes notes to remember things between runs.</p>;
  }
  const listed = entries.filter(([key, n]) => noteMatches(key, n.text, query));
  const selected = picked !== null && entries.some(([key]) => key === picked) ? picked : (listed[0] ?? entries[0])[0];
  const note = notes[selected];
  const editing = editingKey === selected;
  const confirming = deleteKey === selected;
  const history = note.history ?? [];
  const changed = history.length === 0 ? null : `Changed ${history.length} ${history.length === 1 ? "time" : "times"}`;

  const startEdit = () => {
    cancelled.current = false;
    setError(null);
    setDeleteKey(null);
    setEditingKey(selected);
  };

  // Saves the edited text. Blank text and unchanged text save nothing.
  const saveEdit = async (key: string, original: string, edited: string) => {
    setEditingKey(null);
    const text = edited.trim();
    if (text === original.trim()) return;
    if (text === "") {
      setError("A note needs some text. Use Delete to remove it.");
      return;
    }
    setError(null);
    try {
      await setOrchestratorNote(id, key, text);
    } catch (e: unknown) {
      setError(`Could not save the note: ${plainText(String(e))}`);
    }
  };

  const removeNote = async (key: string) => {
    setError(null);
    try {
      await removeOrchestratorNote(id, key);
      setDeleteKey(null);
    } catch (e: unknown) {
      setError(`Could not delete the note: ${plainText(String(e))}`);
    }
  };

  return (
    <div className="flex-1 flex min-h-0">
      <div className="w-[320px] shrink-0 flex flex-col min-h-0 border-r border-border-strong/40">
        <div className="px-3 py-2.5 border-b border-border-strong/40">
          <input
            type="search"
            aria-label="Filter notes"
            placeholder="Filter notes"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            className="w-full px-2.5 py-1.5 rounded-md bg-bg-input border border-border-strong/40 text-[12px] text-text-base placeholder:text-text-muted focus:outline-none focus:border-brand"
          />
        </div>
        {listed.length === 0 && <p className="px-3.5 py-2.5 text-[12px] text-text-muted">No notes match.</p>}
        <ul aria-label="Notes" className="flex-1 overflow-y-auto custom-scrollbar">
          {listed.map(([key, n]) => {
            const on = key === selected;
            return (
              <li key={key}>
                <button
                  type="button"
                  onClick={() => {
                    setPicked(key);
                    setError(null);
                  }}
                  aria-current={on ? "true" : undefined}
                  className={`w-full text-left px-3.5 py-2.5 border-b border-b-border-strong/30 border-l-2 ${
                    on ? "border-l-brand bg-bg-sidebar" : "border-l-transparent hover:bg-bg-sidebar/50"
                  }`}
                >
                  <span className="flex items-baseline gap-2">
                    <span className="font-medium text-[13px] text-text-base truncate">{noteTitle(key)}</span>
                    <span className="ml-auto shrink-0 text-[11px] text-text-muted">{whenLabel(n.at)}</span>
                  </span>
                  <span className="block mt-0.5 text-[11px] text-text-muted">{authorText(n.by)}</span>
                  <span className="mt-0.5 text-[12px] text-text-muted line-clamp-2">{n.text}</span>
                </button>
              </li>
            );
          })}
        </ul>
      </div>
      <article aria-label={noteTitle(selected)} className="flex-1 overflow-y-auto custom-scrollbar px-8 py-5">
        <div className="max-w-[68ch]">
          <div className="flex items-start gap-3">
            <h2 className="flex-1 min-w-0 text-[16px] font-semibold text-text-base">{noteTitle(selected)}</h2>
            {confirming ? (
              <span className="shrink-0 flex items-center gap-1.5 text-[11px]">
                <span className="text-text-muted">Delete this note?</span>
                <button
                  type="button"
                  onClick={() => void removeNote(selected)}
                  className="px-2 py-0.5 font-medium text-white bg-danger hover:bg-danger-hover rounded"
                >
                  Delete note
                </button>
                <button type="button" onClick={() => setDeleteKey(null)} className="px-2 py-0.5 text-text-muted hover:text-text-base">
                  Cancel
                </button>
              </span>
            ) : (
              !editing && (
                <span className="shrink-0 flex items-center gap-1.5 text-[11px]">
                  <button
                    type="button"
                    onClick={startEdit}
                    className="flex items-center gap-1 px-2 py-0.5 rounded text-text-muted hover:text-text-base hover:bg-bg-sidebar"
                  >
                    <Pencil size={12} aria-hidden="true" />
                    Edit
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setError(null);
                      setDeleteKey(selected);
                    }}
                    className="flex items-center gap-1 px-2 py-0.5 rounded text-text-muted hover:text-danger hover:bg-bg-sidebar"
                  >
                    <Trash2 size={12} aria-hidden="true" />
                    Delete
                  </button>
                </span>
              )
            )}
          </div>
          <p className="mt-1 text-[11px] text-text-muted">
            Updated {whenLabel(note.at)} · {authorText(note.by)}
            {changed ? ` · ${changed}` : ""}
          </p>
          {error && (
            <p role="alert" className="mt-2 text-[12px] text-danger">
              {error}
            </p>
          )}
          {editing ? (
            <textarea
              aria-label="Note text"
              autoFocus
              defaultValue={note.text}
              rows={Math.min(14, Math.max(4, note.text.split("\n").length + 1))}
              onBlur={(e) => {
                if (!cancelled.current) void saveEdit(selected, note.text, e.currentTarget.value);
              }}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  cancelled.current = true;
                  setEditingKey(null);
                }
              }}
              className="mt-4 w-full px-3 py-2 rounded-md bg-bg-input border border-border-strong/40 text-[13px] text-text-base focus:outline-none focus:border-brand"
            />
          ) : (
            <MarkdownPreview content={note.text} className="mt-4 text-[13px]" />
          )}
          {history.length > 0 && (
            <section aria-label="Changes" className="mt-6 pt-3.5 border-t border-border-strong/40">
              <h3 className="mb-2 text-[10px] font-semibold uppercase tracking-wider text-text-muted">Changes</h3>
              <ul className="space-y-2 text-[12px] text-text-muted">
                {history.map((v, i) => (
                  <li key={`${v.at}-${i}`}>
                    <span className="text-text-base">{clockLabel(v.at)}</span> · {writerText(v.by)}
                    {v.reason ? ` · ${plainText(v.reason)}` : ""}
                    <details className="mt-1">
                      <summary className="cursor-pointer hover:text-text-base">Earlier text</summary>
                      <MarkdownPreview content={v.text} className="mt-1.5 text-[13px]" />
                    </details>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </div>
      </article>
    </div>
  );
}
