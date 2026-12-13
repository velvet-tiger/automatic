import { useState } from "react";
import { MarkdownPreview } from "../../../components/MarkdownPreview";
import { whenLabel } from "../../../lib/agentSessions";
import { clockLabel, noteChangeText, noteChanges, noteMatches, noteTitle } from "../../../lib/orchestratorActivity";
import { plainText, type Decision, type Ledger } from "../../../lib/orchestrators";

/**
 * The Notes tab: the orchestrator's notes, which it keeps for its later
 * runs. A list on the left, newest update first, and a reader on the right
 * that shows the selected note as markdown with the decisions that changed
 * it. A box above the list filters notes by title and text. The first
 * listed note is selected until the user picks another. A pick lasts across
 * ledger reads while its note still exists.
 */
export default function OrchestratorNotes({ notes, decisions }: { notes: Ledger["notes"]; decisions: Decision[] }) {
  const [picked, setPicked] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const entries = Object.entries(notes).sort(([, a], [, b]) => b.at.localeCompare(a.at));
  if (entries.length === 0) {
    return <p className="px-6 py-5 text-[13px] text-text-muted">No notes yet. The orchestrator writes notes to remember things between runs.</p>;
  }
  const listed = entries.filter(([key, n]) => noteMatches(key, n.text, query));
  const selected = picked !== null && entries.some(([key]) => key === picked) ? picked : (listed[0] ?? entries[0])[0];
  const note = notes[selected];
  const changes = noteChanges(decisions, selected);
  const changed = noteChangeText(changes.length, decisions.length);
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
                  onClick={() => setPicked(key)}
                  aria-current={on ? "true" : undefined}
                  className={`w-full text-left px-3.5 py-2.5 border-b border-b-border-strong/30 border-l-2 ${
                    on ? "border-l-brand bg-bg-sidebar" : "border-l-transparent hover:bg-bg-sidebar/50"
                  }`}
                >
                  <span className="flex items-baseline gap-2">
                    <span className="font-medium text-[13px] text-text-base truncate">{noteTitle(key)}</span>
                    <span className="ml-auto shrink-0 text-[11px] text-text-muted">{whenLabel(n.at)}</span>
                  </span>
                  <span className="block mt-0.5 text-[12px] text-text-muted line-clamp-2">{n.text}</span>
                </button>
              </li>
            );
          })}
        </ul>
      </div>
      <article aria-label={noteTitle(selected)} className="flex-1 overflow-y-auto custom-scrollbar px-8 py-5">
        <div className="max-w-[68ch]">
          <h2 className="text-[16px] font-semibold text-text-base">{noteTitle(selected)}</h2>
          <p className="mt-1 text-[11px] text-text-muted">
            Updated {whenLabel(note.at)}
            {changed ? ` · ${changed}` : ""} · The orchestrator keeps this for its later runs.
          </p>
          <MarkdownPreview content={note.text} className="mt-4 text-[13px]" />
          {changes.length > 0 && (
            <section aria-label="Changes" className="mt-6 pt-3.5 border-t border-border-strong/40">
              <h3 className="mb-2 text-[10px] font-semibold uppercase tracking-wider text-text-muted">Changes</h3>
              <ul className="space-y-1.5 text-[12px] text-text-muted">
                {changes.map((c, i) => (
                  <li key={`${c.at}-${i}`}>
                    <span className="text-text-base">{clockLabel(c.at)}</span> · {plainText(c.reason)}
                    {c.outcome === "removed" ? " (removed)" : ""}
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
