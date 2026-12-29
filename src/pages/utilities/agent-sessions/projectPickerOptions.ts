import { sessionsForProject, type SessionSummary } from "../../../lib/agentSessions";
import type { SidebarGroup } from "../../../lib/useProjectGroups";

/** A project the new-session picker can offer. */
export interface PickerProject {
  key: string;
  name: string;
  /** The project's folder. */
  directory: string;
}

/** What a project's sessions are doing, for the picker's badges. */
export interface ProjectActivity {
  /** Sessions that are not archived. */
  open: number;
  /** One of the open sessions is running now. */
  running: boolean;
  /** The latest `updatedAt` of any of the project's sessions, archived ones
   * included. Null when the project has none. */
  lastActive: string | null;
}

/** The sections of the short list. */
export type ShortListSection = "Current" | "Favourites" | "Open sessions";

/** One row of the short list. `section` is undefined when the list is not split. */
export interface ShortListRow {
  project: PickerProject;
  section: ShortListSection | undefined;
}

/** The short list, and whether it holds every project. */
export interface ShortList {
  rows: ShortListRow[];
  /** True when every project is listed, so the full picker adds nothing. */
  complete: boolean;
}

/**
 * With this many projects or fewer, the short list shows them all, without
 * sections, because the full picker would add nothing.
 */
export const SHORT_LIST_ALL_LIMIT = 8;

const NO_ACTIVITY: ProjectActivity = { open: 0, running: false, lastActive: null };

const byName = (a: PickerProject, b: PickerProject) => a.name.localeCompare(b.name);

/**
 * Each project's session activity, keyed by project key. A session names
 * its project by key, or by name for older sessions. Projects without
 * sessions are left out.
 *
 * @param projects the projects the picker offers
 * @param sessions every session the app lists
 * @returns activity by project key
 */
export function projectActivity(
  projects: readonly PickerProject[],
  sessions: readonly SessionSummary[],
): Map<string, ProjectActivity> {
  const result = new Map<string, ProjectActivity>();
  for (const project of projects) {
    const mine = sessionsForProject(sessions, project.key, project.name);
    if (mine.length === 0) continue;
    const open = mine.filter((s) => s.archived !== true);
    result.set(project.key, {
      open: open.length,
      running: open.some((s) => s.running),
      lastActive: mine.reduce<string | null>(
        (latest, s) => (latest === null || s.updatedAt > latest ? s.updatedAt : latest),
        null,
      ),
    });
  }
  return result;
}

/** The activity for `key`, or none. */
export function activityFor(activity: ReadonlyMap<string, ProjectActivity>, key: string): ProjectActivity {
  return activity.get(key) ?? NO_ACTIVITY;
}

/**
 * The dropdown's list. With {@link SHORT_LIST_ALL_LIMIT} projects or fewer,
 * every project is listed by name, without sections. Otherwise: Favourites
 * by name, then projects with open sessions by latest activity. Each project
 * is listed once, so a favourite with open sessions stays in Favourites. The
 * chosen project is listed first under Current when it is in neither.
 *
 * @param projects the projects the picker offers
 * @param favourites the starred projects' keys
 * @param activity session activity by project key
 * @param chosen the chosen project's key, or "" for none
 * @returns the rows, and whether they hold every project
 */
export function shortList(
  projects: readonly PickerProject[],
  favourites: readonly string[],
  activity: ReadonlyMap<string, ProjectActivity>,
  chosen: string,
): ShortList {
  if (projects.length <= SHORT_LIST_ALL_LIMIT) {
    return { rows: [...projects].sort(byName).map((project) => ({ project, section: undefined })), complete: true };
  }
  const starred = new Set(favourites);
  const favouriteRows = projects.filter((p) => starred.has(p.key)).sort(byName);
  const openRows = projects
    .filter((p) => !starred.has(p.key) && activityFor(activity, p.key).open > 0)
    .sort(
      (a, b) =>
        (activityFor(activity, b.key).lastActive ?? "").localeCompare(activityFor(activity, a.key).lastActive ?? "") ||
        byName(a, b),
    );
  const listed = new Set([...favouriteRows, ...openRows].map((p) => p.key));
  const current = projects.find((p) => p.key === chosen && !listed.has(p.key));
  return {
    rows: [
      ...(current ? [{ project: current, section: "Current" as const }] : []),
      ...favouriteRows.map((project) => ({ project, section: "Favourites" as const })),
      ...openRows.map((project) => ({ project, section: "Open sessions" as const })),
    ],
    complete: false,
  };
}

/**
 * The project a new chat starts in when the user has not picked one: the
 * project of the session last viewed, else the first favourite by name (the
 * order the sidebar lists them in), else the first project. Archived
 * projects are chosen only when there is nothing else.
 *
 * @param projects the projects the form offers
 * @param lastViewed the project of the session last viewed, or null when not known
 * @param favourites the starred projects' keys
 * @returns the project's key, or "" when there are no projects
 */
export function startingProject(
  projects: readonly (PickerProject & { archived?: boolean })[],
  lastViewed: string | null,
  favourites: readonly string[],
): string {
  const active = projects.filter((p) => p.archived !== true);
  const viewed = active.find((p) => p.key === lastViewed);
  const [favourite] = active.filter((p) => favourites.includes(p.key)).sort(byName);
  return (viewed ?? favourite ?? active[0] ?? projects[0])?.key ?? "";
}

/** Each project's group names, sorted, keyed by project key. */
export function groupNamesByProject(groups: readonly SidebarGroup[]): Map<string, string[]> {
  const result = new Map<string, string[]>();
  for (const group of [...groups].sort((a, b) => a.name.localeCompare(b.name))) {
    for (const key of new Set(group.projects)) {
      const names = result.get(key) ?? [];
      names.push(group.name);
      result.set(key, names);
    }
  }
  return result;
}

/**
 * How well `project` matches `query`, lower is better, or null for no
 * match. The query is trimmed and compared without case. A name that starts
 * with the query ranks first, then a name that contains it, then a group
 * name, then the folder.
 */
export function matchRank(project: PickerProject, groupNames: readonly string[], query: string): number | null {
  const needle = query.trim().toLocaleLowerCase();
  if (needle === "") return 0;
  const name = project.name.toLocaleLowerCase();
  if (name.startsWith(needle)) return 0;
  if (name.includes(needle)) return 1;
  if (groupNames.some((g) => g.toLocaleLowerCase().includes(needle))) return 2;
  if (project.directory.toLocaleLowerCase().includes(needle)) return 3;
  return null;
}

/**
 * The projects that match `query`, best match first, then by name. An empty
 * query matches every project, sorted by name.
 *
 * @param projects the projects the picker offers
 * @param groupNames each project's group names, by project key
 * @param query the search text
 * @returns the matching projects
 */
export function searchProjects(
  projects: readonly PickerProject[],
  groupNames: ReadonlyMap<string, readonly string[]>,
  query: string,
): PickerProject[] {
  return projects
    .flatMap((project) => {
      const rank = matchRank(project, groupNames.get(project.key) ?? [], query);
      return rank === null ? [] : [{ project, rank }];
    })
    .sort((a, b) => a.rank - b.rank || byName(a.project, b.project))
    .map((m) => m.project);
}

/** One list in the full picker's left rail. */
export interface PickerList {
  /** Stable id: "all", "favourites", "open", "other", or "group:<name>". */
  id: string;
  label: string;
  /** Lists after the first three are project groups, or Other projects. */
  kind: "all" | "favourites" | "open" | "group" | "other";
  keys: ReadonlySet<string>;
}

/**
 * The full picker's lists: All projects, Favourites, Open sessions, each
 * group by name, then Other projects for those in no group. Groups with no
 * offered project are left out, and so is Other projects when it is empty.
 */
export function pickerLists(
  projects: readonly PickerProject[],
  favourites: readonly string[],
  activity: ReadonlyMap<string, ProjectActivity>,
  groups: readonly SidebarGroup[],
): PickerList[] {
  const offered = new Set(projects.map((p) => p.key));
  const only = (keys: Iterable<string>) => new Set([...keys].filter((k) => offered.has(k)));
  const groupLists = [...groups]
    .sort((a, b) => a.name.localeCompare(b.name))
    .map((g) => ({ id: `group:${g.name}`, label: g.name, kind: "group" as const, keys: only(g.projects) }))
    .filter((g) => g.keys.size > 0);
  const inGroup = new Set(groupLists.flatMap((g) => [...g.keys]));
  const other = only(projects.map((p) => p.key).filter((k) => !inGroup.has(k)));
  return [
    { id: "all", label: "All projects", kind: "all", keys: offered },
    { id: "favourites", label: "Favourites", kind: "favourites", keys: only(favourites) },
    {
      id: "open",
      label: "Open sessions",
      kind: "open",
      keys: only(projects.filter((p) => activityFor(activity, p.key).open > 0).map((p) => p.key)),
    },
    ...groupLists,
    ...(groupLists.length > 0 && other.size > 0
      ? [{ id: "other", label: "Other projects", kind: "other" as const, keys: other }]
      : []),
  ];
}

/**
 * The projects shown for a browse with no search: by latest session
 * activity, then by name. Projects without sessions go last.
 */
export function sortByActivity(
  projects: readonly PickerProject[],
  activity: ReadonlyMap<string, ProjectActivity>,
): PickerProject[] {
  return [...projects].sort(
    (a, b) =>
      (activityFor(activity, b.key).lastActive ?? "").localeCompare(activityFor(activity, a.key).lastActive ?? "") ||
      byName(a, b),
  );
}

/** A piece of text, marked when it matched the search. */
export interface TextPart {
  text: string;
  match: boolean;
}

/**
 * `text` split around the first place `query` appears, without case. An
 * empty query, or one not found, gives the whole text unmarked.
 */
export function highlightParts(text: string, query: string): TextPart[] {
  const needle = query.trim().toLocaleLowerCase();
  const at = needle === "" ? -1 : text.toLocaleLowerCase().indexOf(needle);
  if (at < 0) return [{ text, match: false }];
  return [
    { text: text.slice(0, at), match: false },
    { text: text.slice(at, at + needle.length), match: true },
    { text: text.slice(at + needle.length), match: false },
  ].filter((part) => part.text !== "");
}
