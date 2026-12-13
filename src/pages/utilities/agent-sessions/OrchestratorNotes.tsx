import { useEffect, useRef, useState } from "react";
import { Pencil, Trash2 } from "lucide-react";
import { MarkdownPreview } from "../../../components/MarkdownPreview";
import { whenLabel } from "../../../lib/agentSessions";
import { clockLabel, noteMatches, noteTitle } from "../../../lib/orchestratorActivity";
import { plainText, removeOrchestratorNote, setOrchestratorNote, type Ledger, type NoteAuthor } from "../../../lib/orchestrators";

/**
 * An edit in progress: the note's key, the text it is compared with (which a
 * conflict moves to the newer text), and the text the editor opened with.
 */
interface Editing {
  key: string;
  base: string;
  started: string;
}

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
 * note here. An edit saves when the editor loses focus, and Escape cancels
 * it. Text that is not changed saves nothing. If the note changed while the
 * user was editing, the draft is kept and a second blur saves it over the
 * new text. A delete asks once more, inline. The Changes list shows the
 * earlier texts of the note. A box above the list filters notes by title and
 * text. The first listed note is selected until the user picks another. A
 * pick lasts across ledger reads while its note still exists, and an edit
 * or delete pins the note it acts on. `id` is the orchestrator the notes
 * belong to.
 */
export default function OrchestratorNotes({ id, notes }: { id: string; notes: Ledger["notes"] }) {
  const [picked, setPicked] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [editState, setEditState] = useState<Editing | null>(null);
  const [deleteKey, setDeleteKey] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Set by Escape, so the blur that follows does not save the edit.
  const cancelled = useRef(false);
  // Set while a save is in flight, so a second blur does not save again.
  const saving = useRef(false);
  const entries = Object.entries(notes).sort(([, a], [, b]) => b.at.localeCompare(a.at));
  const listed = entries.filter(([key, n]) => noteMatches(key, n.text, query));
  const selected =
    entries.length === 0 ? null : picked !== null && entries.some(([key]) => key === picked) ? picked : (listed[0] ?? entries[0])[0];

  // Once the selection moves, an edit or delete for the old note closes, so it cannot reopen later.
  useEffect(() => {
    setEditState((current) => (current !== null && current.key !== selected ? null : current));
    setDeleteKey((current) => (current !== null && current !== selected ? null : current));
  }, [selected]);

  if (selected === null) {
    return <p className="px-6 py-5 text-[13px] text-text-muted">No notes yet. The orchestrator writes notes to remember things between runs.</p>;
  }
  const note = notes[selected];
  const editing = editState !== null && editState.key === selected ? editState : null;
  const confirming = deleteKey === selected;
  const history = note.history ?? [];
  const earlier = history.length === 0 ? null : `${history.length} earlier ${history.length === 1 ? "version" : "versions"} kept`;

  const startEdit = () => {
    cancelled.current = false;
    setError(null);
    setDeleteKey(null);
    setPicked(selected);
    setEditState({ key: selected, base: note.text, started: note.text });
  };

  // Saves `edited` for the note in `current`. Text the same as when editing
  // began saves nothing. If the note changed since then, the draft is kept
  // and the next blur saves it. The editor stays open when a save fails.
  const saveEdit = async (current: Editing, edited: string) => {
    if (saving.current) return;
    const text = edited.trim();
    if (text === current.base.trim()) {
      setEditState(null);
      return;
    }
    const latest = notes[current.key];
    if (latest === undefined) {
      setEditState(null);
      setError("This note was removed while you were editing.");
      return;
    }
    if (latest.text !== current.base) {
      setEditState({ ...current, base: latest.text });
      setError("The note changed while you were editing. Your text is kept. Click away again to save it over the new text.");
      return;
    }
    if (text === "") {
      setError("A note needs some text. Use Delete to remove it.");
      return;
    }
    saving.current = true;
    setError(null);
    try {
      await setOrchestratorNote(id, current.key, text);
      setEditState(null);
    } catch (e: unknown) {
      setError(`Could not save the note: ${plainText(String(e))}`);
    } finally {
      saving.current = false;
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
                      setEditState(null);
                      setPicked(selected);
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
            {earlier ? ` · ${earlier}` : ""}
          </p>
          {note.reason ? <p className="mt-1 text-[12px] text-text-muted">Why: {plainText(note.reason)}</p> : null}
          {error && (
            <p role="alert" className="mt-2 text-[12px] text-danger">
              {error}
            </p>
          )}
          {editing ? (
            <textarea
              aria-label="Note text"
              autoFocus
              defaultValue={editing.started}
              rows={Math.min(14, Math.max(4, editing.started.split("\n").length + 1))}
              onBlur={(e) => {
                // Leaving the window is not leaving the note, so the draft waits.
                if (cancelled.current || !document.hasFocus()) return;
                void saveEdit(editing, e.currentTarget.value);
              }}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  cancelled.current = true;
                  setEditState(null);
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
