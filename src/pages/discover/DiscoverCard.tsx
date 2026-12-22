import type { ReactNode } from "react";

/** The grid that holds Discover cards in UI 2.0. It fits as many columns as the page has room for. */
export const DISCOVER_GRID = "grid grid-cols-[repeat(auto-fill,minmax(260px,1fr))] gap-3";

/**
 * One item of a Discover page in UI 2.0. The whole card is the button. Facts
 * show as plain text: `details` on one line, then `tags`. `status` says the
 * item is already in the Library.
 */
export function DiscoverCard({
  icon,
  title,
  subtitle,
  status,
  description,
  details = [],
  tags = [],
  onClick,
}: {
  icon: ReactNode;
  title: string;
  subtitle: string;
  status?: string | null;
  description: string;
  details?: readonly string[];
  tags?: readonly string[];
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="flex h-full w-full min-w-0 flex-col rounded-[10px] border border-line p-3.5 text-left transition-colors hover:bg-hovered"
    >
      <span className="flex w-full min-w-0 items-start gap-2.5">
        <span className="shrink-0">{icon}</span>
        <span className="min-w-0 flex-1">
          <span className="block truncate text-[13px] font-semibold leading-snug text-text-base">{title}</span>
          <span className="block truncate text-[11px] text-text-subtle">{subtitle}</span>
        </span>
        {status && <span className="shrink-0 text-[11px] font-medium text-success-text">{status}</span>}
      </span>
      <span className="mt-2.5 line-clamp-3 text-[12px] leading-relaxed text-text-muted">{description}</span>
      {(details.length > 0 || tags.length > 0) && (
        <span className="mt-auto block w-full pt-3 text-[11px] text-text-subtle">
          {details.length > 0 && <span className="block">{details.join(" · ")}</span>}
          {tags.length > 0 && (
            <span className="mt-0.5 block truncate" title={tags.join(", ")}>
              {tags.join(", ")}
            </span>
          )}
        </span>
      )}
    </button>
  );
}
