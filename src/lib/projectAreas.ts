/**
 * The areas of an open project in the Workspace: Settings (the project
 * editor), Sessions (the project's agent sessions), Servers (the project's
 * dev servers, from the Dev Servers plugin), Scripts (the project's
 * commands, from the Scripts plugin), Pull Requests (the
 * project's pull requests, from the GitHub plugin), Tasks (the project's
 * tasks in its tracker, from the Tasks plugin) and Git (the project's
 * repository, from the Git plugin). Each project opens on
 * the area the user last used for it. A project never opened before opens
 * on Settings.
 */

/** An area of an open project. */
export type ProjectArea = "settings" | "sessions" | "tasks" | "servers" | "scripts" | "pulls" | "git";

const PROJECT_AREAS: readonly ProjectArea[] = ["settings", "sessions", "tasks", "servers", "scripts", "pulls", "git"];

/** Where the last area of each project is kept, keyed by local_key. */
export const LAST_AREAS_STORAGE_KEY = "automatic.projectAreas";

/** The area a project opens on when none was saved for it. */
export const DEFAULT_PROJECT_AREA: ProjectArea = "settings";

/** The last area of each project, keyed by local_key. */
export type LastAreas = Readonly<Record<string, ProjectArea>>;

function isProjectArea(value: unknown): value is ProjectArea {
  return typeof value === "string" && (PROJECT_AREAS as readonly string[]).includes(value);
}

/**
 * Read the saved last areas. Missing storage gives an empty map. Text that
 * is not a JSON object is logged and gives an empty map, because a lost
 * preference should not stop the app. Entries whose value is not an area
 * are dropped.
 *
 * @param raw the stored JSON text, or null when nothing is stored
 * @returns the last area of each project
 */
export function parseLastAreas(raw: string | null): LastAreas {
  if (raw === null) return {};
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch (err) {
    console.warn("[project-areas] could not read the saved project areas", err);
    return {};
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    console.warn("[project-areas] the saved project areas are not an object", parsed);
    return {};
  }
  const areas: Record<string, ProjectArea> = {};
  for (const [key, value] of Object.entries(parsed)) {
    if (isProjectArea(value)) areas[key] = value;
  }
  return areas;
}

/**
 * The area to open `projectKey` on.
 *
 * @param areas the saved last areas
 * @param projectKey the project's local_key
 * @returns the saved area, or Settings for a project with none
 */
export function lastAreaFor(areas: LastAreas, projectKey: string): ProjectArea {
  return Object.prototype.hasOwnProperty.call(areas, projectKey) ? areas[projectKey]! : DEFAULT_PROJECT_AREA;
}

/**
 * `areas` with `projectKey` set to `area`. The input is not changed.
 *
 * @returns a new map
 */
export function withLastArea(areas: LastAreas, projectKey: string, area: ProjectArea): LastAreas {
  return { ...areas, [projectKey]: area };
}

/** A request to open a project on a given area, such as from a session row. */
export interface AreaRequest {
  /** The project's local_key. */
  key: string;
  area: ProjectArea;
}

/**
 * The area a project opens on: the requested one when the request is for
 * this project, otherwise the project's last area.
 *
 * @param projectKey the local_key of the project that opened
 * @param request the pending request, or null
 * @param areas the saved last areas
 */
export function areaToOpen(projectKey: string, request: AreaRequest | null, areas: LastAreas): ProjectArea {
  return request !== null && request.key === projectKey ? request.area : lastAreaFor(areas, projectKey);
}

/**
 * The area to show. Sessions shows only while agents are on, Servers only
 * while the Dev Servers plugin is on, Pull Requests only while the GitHub
 * plugin is on, Git only while the Git plugin is on, Scripts only while
 * the Scripts plugin is on, and Tasks only while the Tasks plugin is on. Otherwise, or
 * while the agents setting is still loading (null), the project shows
 * Settings. The chosen area is not changed, so it returns once its feature
 * is on.
 *
 * @param area the area chosen for the open project
 * @param agentsEnabled the Enable agents setting, or null while it loads
 * @param serversEnabled whether the Dev Servers plugin is on
 * @param pullsEnabled whether the GitHub plugin is on
 * @param gitEnabled whether the Git plugin is on
 * @param scriptsEnabled whether the Scripts plugin is on
 * @param tasksEnabled whether the Tasks plugin is on
 */
export function shownArea(
  area: ProjectArea,
  agentsEnabled: boolean | null,
  serversEnabled: boolean,
  pullsEnabled: boolean,
  gitEnabled: boolean,
  scriptsEnabled: boolean,
  tasksEnabled: boolean,
): ProjectArea {
  if (area === "sessions") return agentsEnabled === true ? "sessions" : "settings";
  if (area === "servers") return serversEnabled ? "servers" : "settings";
  if (area === "scripts") return scriptsEnabled ? "scripts" : "settings";
  if (area === "tasks") return tasksEnabled ? "tasks" : "settings";
  if (area === "pulls") return pullsEnabled ? "pulls" : "settings";
  if (area === "git") return gitEnabled ? "git" : "settings";
  return "settings";
}

/** Read the saved last areas from localStorage. Logs and returns an empty map when storage cannot be read. */
export function loadLastAreas(): LastAreas {
  let raw: string | null;
  try {
    raw = localStorage.getItem(LAST_AREAS_STORAGE_KEY);
  } catch (err) {
    console.warn("[project-areas] could not read localStorage", err);
    return {};
  }
  return parseLastAreas(raw);
}

/** Save `area` as the last area of `projectKey`. Logs when storage cannot be written. */
export function saveLastArea(projectKey: string, area: ProjectArea): void {
  try {
    const next = withLastArea(loadLastAreas(), projectKey, area);
    localStorage.setItem(LAST_AREAS_STORAGE_KEY, JSON.stringify(next));
  } catch (err) {
    // The area still applies for this visit.
    console.warn("[project-areas] could not save the project area", err);
  }
}
