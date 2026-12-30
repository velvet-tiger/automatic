import { isArchivedSession, type SessionSummary } from "../../../lib/agentSessions";

/** How many archived sessions the sidebar lists. The Archive page lists the rest. */
export const SIDEBAR_ARCHIVED = 10;

/** How many rows the Archive page draws at first, and adds with each Show more. */
export const ARCHIVE_PAGE_SIZE = 50;

/** Who started a session: anyone, the user, or an orchestrator. */
export type StartedBy = "anyone" | "user" | "orchestrator";

/** What the Archive page shows. */
export interface ArchiveFilter {
  /** Words to find in the title or the work's reference. Every word must match. */
  text: string;
  /** A project's key, or null for every project. */
  project: string | null;
  startedBy: StartedBy;
}

/** Archived sessions under one date heading. */
export interface ArchiveSection {
  title: string;
  sessions: SessionSummary[];
}

/**
 * The archived sessions that match `filter`, in the order given. `projectKey`
 * gives the key of the project a session names by key or, when older, by name. Pure.
 */
export function filterArchived(
  sessions: readonly SessionSummary[],
  filter: ArchiveFilter,
  projectKey: (project: string) => string,
): SessionSummary[] {
  const words = filter.text.toLowerCase().split(/\s+/).filter(Boolean);
  return sessions.filter((s) => {
    if (!isArchivedSession(s)) return false;
    if (filter.project !== null && projectKey(s.project) !== filter.project) return false;
    if (filter.startedBy !== "anyone" && (filter.startedBy === "orchestrator") !== Boolean(s.orchestratorId)) return false;
    const searched = `${s.externalRef ?? ""} ${s.title ?? "New session"}`.toLowerCase();
    return words.every((word) => searched.includes(word));
  });
}

/** The heading for a session last used at `iso`: a recent period, then its month. */
function sectionTitle(iso: string, now: Date): string {
  const then = new Date(iso);
  if (Number.isNaN(then.getTime())) return "Unknown date";
  // From midnight to midnight, rounded, so a clock change does not move a day.
  const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((midnight(now) - midnight(then)) / 86_400_000);
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  if (days <= 7) return "Previous 7 days";
  if (days <= 30) return "Previous 30 days";
  return then.toLocaleDateString(undefined, { month: "long", year: "numeric" });
}

/** `sessions`, newest first, split under date headings. Pure. */
export function archiveSections(sessions: readonly SessionSummary[], now: Date = new Date()): ArchiveSection[] {
  const sections: ArchiveSection[] = [];
  for (const session of sessions) {
    const title = sectionTitle(session.updatedAt, now);
    const last = sections[sections.length - 1];
    if (last?.title === title) last.sessions.push(session);
    else sections.push({ title, sessions: [session] });
  }
  return sections;
}
