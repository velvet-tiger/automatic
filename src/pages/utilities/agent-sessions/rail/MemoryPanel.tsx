import { uiText } from "../../../../lib/i18n";
import { useState } from "react";
import { Search } from "lucide-react";
import { memoryReference } from "../../../../lib/contextRail";
import { useRail } from "./RailContext";
import { Act, Item, List, Muted, Note } from "./ui";

/** The most memories the panel lists at once. The search narrows the rest. */
const MAX_SHOWN = 30;

/**
 * The project's Automatic memories, searchable by key and value. "Insert"
 * adds a short reference that tells the agent to read the memory.
 */
export function MemoryPanel({ onDone }: { onDone?: () => void }) {
  const rail = useRail();
  const [query, setQuery] = useState("");

  if (rail.memories.status === "loading") return <Muted>{uiText("Loading the memories")}</Muted>;
  if (rail.memories.status === "failed") {
    return <Note tone="error">{uiText("Could not read the memories:")} {rail.memories.error}</Note>;
  }
  const needle = query.trim().toLowerCase();
  const matches = Object.entries(rail.memories.value)
    .filter(([key, entry]) => needle === "" || key.toLowerCase().includes(needle) || entry.value.toLowerCase().includes(needle))
    .sort(([, a], [, b]) => b.timestamp.localeCompare(a.timestamp));

  return (
    <>
      <label className="mx-2 mb-1.5 flex items-center gap-2 px-2 py-1.5 rounded-md border border-border-strong/40 bg-bg-input text-text-muted">
        <Search size={12} aria-hidden="true" className="shrink-0" />
        <input
          type="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={uiText("Search project memories")}
          aria-label={uiText("Search project memories")}
          className="min-w-0 flex-1 bg-transparent text-[12px] text-text-base outline-none placeholder:text-text-muted"
        />
      </label>
      {matches.length === 0 ? (
        <Muted>{needle === "" ? uiText("This project has no memories yet.") : uiText("No memory matches the search.")}</Muted>
      ) : (
        <List label={uiText("Memories")}>
          {matches.slice(0, MAX_SHOWN).map(([key, entry]) => (
            <Item key={key} title={key} detail={entry.value}>
              <Act
                aria-label={uiText("Insert {0}", key)}
                onClick={() => {
                  rail.insert(memoryReference(key));
                  onDone?.();
                }}
              >
                {uiText("Insert")}
              </Act>
            </Item>
          ))}
        </List>
      )}
      {matches.length > MAX_SHOWN && <Muted>{matches.length - MAX_SHOWN} {uiText("more. Search to narrow the list.")}</Muted>}
      <Note>{uiText("Select text in the agent's reply and choose \"Save as memory\" to keep a learning from this session.")}</Note>
    </>
  );
}
