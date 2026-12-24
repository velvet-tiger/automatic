import { uiText } from "../../../lib/i18n";
// Small pieces shared by the new-session project dropdown and the full
// project picker.

import { highlightParts, type ProjectActivity } from "./projectPickerOptions";

/** `text` with the part that matched `query` marked. */
export function Highlighted({ text, query }: { text: string; query: string }) {
  return (
    <>
      {highlightParts(text, query).map((part, i) =>
        part.match ? (
          <mark key={i} className="rounded-sm bg-brand/35 text-text-base">
            {part.text}
          </mark>
        ) : (
          <span key={i}>{part.text}</span>
        ),
      )}
    </>
  );
}

/**
 * "N open", with a green dot while one of the sessions runs. Draws nothing
 * for a project with no open sessions.
 */
export function OpenSessionsBadge({ activity }: { activity: ProjectActivity }) {
  if (activity.open === 0) return null;
  const label = `${activity.open} open${activity.running ? ", running" : ""}`;
  return (
    <span
      title={label}
      aria-label={label}
      className="inline-flex shrink-0 items-center gap-1 rounded-full bg-surface-hover px-1.5 text-[11px] text-text-muted"
    >
      <span
        aria-hidden="true"
        className={`h-1.5 w-1.5 rounded-full ${activity.running ? "bg-success" : "bg-text-muted/50"}`}
      />
      <span aria-hidden="true">{activity.open} {uiText("open")}</span>
    </span>
  );
}
