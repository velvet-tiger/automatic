import type { ReactNode, Ref } from "react";
import { Loader2, Search, X } from "lucide-react";

const FILTER_CLASS = "rounded-md px-2.5 py-1 text-[12px] font-medium transition-colors";
const FILTER_OFF_CLASS = "text-text-subtle hover:bg-hovered hover:text-text-base";

/**
 * The first line of a Discover page in UI 2.0: its title, how many items it
 * lists and the search field. `shown` is the number left after filtering;
 * it is named only when it differs from `total`. Pass `total` as null while
 * the items load.
 */
export function DiscoverHeader({
  title,
  total,
  shown = total,
  query,
  onQuery,
  placeholder,
  inputRef,
  searching = false,
}: {
  title: string;
  total: number | null;
  shown?: number | null;
  query: string;
  onQuery: (query: string) => void;
  placeholder: string;
  inputRef?: Ref<HTMLInputElement>;
  searching?: boolean;
}) {
  return (
    <div className="flex items-center gap-2 py-3.5">
      <h1 className="truncate text-[19px] font-semibold tracking-tight text-text-base">{title}</h1>
      {total !== null && (
        <span className="shrink-0 text-[12px] tabular-nums text-text-subtle">
          {shown === total ? total : `${shown} of ${total}`}
        </span>
      )}
      <div className="relative ml-auto w-[260px] min-w-[140px] shrink">
        <Search size={13} aria-hidden="true" className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-text-subtle" />
        <input
          ref={inputRef}
          type="text"
          value={query}
          onChange={(e) => onQuery(e.target.value)}
          placeholder={placeholder}
          aria-label={placeholder}
          autoFocus
          className="h-[30px] w-full rounded-lg border border-line bg-transparent pl-8 pr-8 text-[12.5px] text-text-base placeholder:text-text-subtle outline-none transition-colors hover:border-border-strong focus:border-brand/60"
        />
        {searching ? (
          <Loader2 size={13} aria-hidden="true" className="absolute right-2.5 top-1/2 -translate-y-1/2 animate-spin text-text-subtle" />
        ) : (
          query && (
            <button
              type="button"
              onClick={() => onQuery("")}
              aria-label="Clear search"
              className="absolute right-2 top-1/2 -translate-y-1/2 text-text-subtle transition-colors hover:text-text-base"
            >
              <X size={13} />
            </button>
          )
        )}
      </div>
    </div>
  );
}

/** A sample search in a Discover page's "Try" row. It runs once, so it has no on state. */
export function DiscoverSuggestion({ onClick, children }: { onClick: () => void; children: ReactNode }) {
  return (
    <button type="button" onClick={onClick} className={`${FILTER_CLASS} ${FILTER_OFF_CLASS}`}>
      {children}
    </button>
  );
}

/** A plain tab in a Discover page's filter row. */
export function DiscoverFilter({ on, onClick, children }: { on: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      aria-pressed={on}
      onClick={onClick}
      className={`${FILTER_CLASS} ${on ? "bg-selected text-text-base" : FILTER_OFF_CLASS}`}
    >
      {children}
    </button>
  );
}
