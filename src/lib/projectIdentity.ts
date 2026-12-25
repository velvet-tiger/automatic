/**
 * Project identity helpers for the frontend.
 *
 * The frontend addresses a project by its `local_key` (the identity of one
 * checkout on this machine). Names are display labels only. Every backend
 * command that takes a project accepts either a `local_key` or a name, so a
 * name is still a valid fallback for a project that has no key yet, or for a
 * row that names an unregistered (orphaned) project.
 *
 * See automatic-meta/general/plans/projects/project-identity.md, stage 3b.
 */
import { invoke } from "@tauri-apps/api/core";
import type { ProfileContribution, ProfileResourceKind, ProjectSummary } from "../pages/workspace/projects/types";
import { migrateProjectStorageOnce } from "./projectStorageMigration";

/** The key in `file_rules` that holds the rules of the whole project. */
const PROJECT_RULES = "_project";

/**
 * The identifier the frontend uses for a project: its `local_key`, or its
 * name while the startup backfill has not minted a key yet.
 */
export function projectKeyOf(summary: ProjectSummary): string {
  return summary.local_key !== "" ? summary.local_key : summary.name;
}

/**
 * The identifier for a backend row that names a project. Rows carry the
 * display name in `project` and the `local_key` when the project is
 * registered; orphaned rows fall back to the name.
 */
export function rowProjectKey(row: { project: string; local_key?: string }): string {
  return row.local_key !== undefined && row.local_key !== "" ? row.local_key : row.project;
}

/**
 * Resolve an identifier (a `local_key` or a name) to the key of a known
 * project. Keys match first, then a name only one project has (ignoring
 * case), which mirrors the backend resolver. Returns null when nothing
 * matches, or when several projects share the name: guessing would open
 * the wrong one.
 */
export function resolveProjectKey(
  summaries: readonly ProjectSummary[],
  identifier: string,
): string | null {
  const byKey = summaries.find((s) => s.local_key !== "" && s.local_key === identifier);
  if (byKey) return projectKeyOf(byKey);
  const lower = identifier.toLowerCase();
  const named = summaries.filter((s) => s.name.toLowerCase() === lower);
  return named.length === 1 ? projectKeyOf(named[0]!) : null;
}

/** Display name for a project key, or null when the key is unknown. */
export function projectNameForKey(
  summaries: readonly ProjectSummary[],
  key: string,
): string | null {
  const match = summaries.find((s) => projectKeyOf(s) === key);
  return match ? match.name : null;
}

/**
 * Group members (as `read_group` returns them: `local_key`s, or stored
 * values no project claims) without the project `key` belongs to. A group
 * stores the project `id`, so every checkout of that project goes, not
 * just `key`: leaving another checkout's key would save the id back.
 */
export function membersWithoutProject(
  members: readonly string[],
  key: string,
  summaries: readonly ProjectSummary[],
): string[] {
  const project = summaries.find((s) => projectKeyOf(s) === key);
  const id = project?.id ?? "";
  const sameProject = new Set(
    id === "" ? [key] : summaries.filter((s) => s.id === id).map(projectKeyOf).concat(key),
  );
  return members.filter((member) => !sameProject.has(member));
}

/** Per-checkout fields that change when a project joins a group. */
interface CheckoutDecisions {
  local_confirmed_groups?: string[];
  local_ignored_profiles?: string[];
  pending_profiles?: string[];
  local_ignored_contexts?: string[];
  pending_contexts?: string[];
  contexts?: string[];
  group_context_contributions?: Record<string, string[]>;
  profiles?: string[];
  group_profile_contributions?: Record<string, string[]>;
  profile_contributions?: Record<string, ProfileContribution>;
  skills?: string[];
  mcp_servers?: string[];
  file_rules?: Record<string, string[]>;
  integrations?: string[];
  integration_contributions?: Record<string, ProfileContribution>;
  local_confirmed_integrations?: string[];
  local_ignored_integrations?: string[];
  local_integration_accounts?: Record<string, string>;
  pending_integrations?: string[];
  local_awaiting_confirmation?: boolean;
  local_writable_folders?: string[];
  local_writable_folders_notice_hidden?: boolean;
  local_auto_commit?: boolean | null;
  local_confirmed_project_servers_id?: string;
  local_ignored_project_servers_id?: string;
  pending_project_mcp_servers?: string[];
}

/** Whether an agent registered the project and the user has not kept it. */
export function isHeldProject(summaries: readonly ProjectSummary[], projectKey: string): boolean {
  return summaries.some((s) => projectKeyOf(s) === projectKey && s.awaiting_confirmation === true);
}

/**
 * `held`'s list with what changed in storage since `base`, the stored list at
 * the last read. An unsaved attach or detach survives. A slug that left storage
 * goes, unless the editor added it. A slug a group brought in arrives.
 */
export function mergeContexts(held: string[], fresh: string[], base: string[]): string[] {
  const kept = held.filter((slug) => fresh.includes(slug) || !base.includes(slug));
  const arrived = fresh.filter((slug) => !base.includes(slug) && !kept.includes(slug));
  return [...kept, ...arrived];
}

/**
 * `fresh`'s profile records, plus `held`'s record of each profile `fresh` no
 * longer attaches. The held lists still hold that profile's entries, and the
 * kept record lets the next save release them instead of adopting them as the
 * project's own.
 */
export function mergeProfileContributions(
  held: Record<string, ProfileContribution>,
  fresh: Record<string, ProfileContribution>,
  freshProfiles: string[],
): Record<string, ProfileContribution> {
  const released = Object.entries(held).filter(
    ([profile]) => !freshProfiles.includes(profile) && !(profile in fresh),
  );
  return { ...Object.fromEntries(released), ...fresh };
}

/** The entries of `kind` that any integration provides. */
function providedByIntegrations(
  contributions: Record<string, ProfileContribution> | undefined,
  kind: ProfileResourceKind,
): string[] {
  return Object.values(contributions ?? {}).flatMap((contribution) => contribution[kind] ?? []);
}

/**
 * `held`'s lists, with every entry an integration provides or provided as
 * `fresh` has it. A save takes the integration records from storage, so an
 * entry that a removed integration left in the held list would be saved as the
 * project's own.
 */
function withIntegrationEntries<T extends CheckoutDecisions>(held: T, fresh: CheckoutDecisions): Partial<CheckoutDecisions> {
  const merged = (kind: ProfileResourceKind, heldList: string[], freshList: string[]): string[] => {
    const moved = new Set([
      ...providedByIntegrations(held.integration_contributions, kind),
      ...providedByIntegrations(fresh.integration_contributions, kind),
    ]);
    const kept = heldList.filter((name) => !moved.has(name) || freshList.includes(name));
    return [...kept, ...freshList.filter((name) => moved.has(name) && !kept.includes(name))];
  };
  const lists: Partial<CheckoutDecisions> = {};
  if (held.skills) lists.skills = merged("skills", held.skills, fresh.skills ?? []);
  if (held.mcp_servers) lists.mcp_servers = merged("mcp_servers", held.mcp_servers, fresh.mcp_servers ?? []);
  if (held.file_rules) {
    const rules = merged("rules", held.file_rules[PROJECT_RULES] ?? [], fresh.file_rules?.[PROJECT_RULES] ?? []);
    if (rules.length > 0 || held.file_rules[PROJECT_RULES]) {
      lists.file_rules = { ...held.file_rules, [PROJECT_RULES]: rules };
    }
  }
  return lists;
}

/**
 * `held` with the per-checkout decisions of `fresh`. For an editor holding
 * unsaved edits, which a full reload would discard. `base` is the stored
 * `contexts` at the last read.
 *
 * Attached profiles come from `fresh`: a saved project changes them only
 * through backend commands, and a group sweep changes them in storage. A held
 * copy from before the project left a group would otherwise save them back
 * (VEL-603).
 */
export function withCheckoutDecisions<T extends CheckoutDecisions>(
  held: T,
  fresh: CheckoutDecisions,
  base: string[] = held.contexts ?? [],
): T {
  return {
    ...held,
    ...withIntegrationEntries(held, fresh),
    local_confirmed_groups: fresh.local_confirmed_groups ?? [],
    local_ignored_profiles: fresh.local_ignored_profiles ?? [],
    pending_profiles: fresh.pending_profiles ?? [],
    local_ignored_contexts: fresh.local_ignored_contexts ?? [],
    pending_contexts: fresh.pending_contexts ?? [],
    contexts: mergeContexts(held.contexts ?? [], fresh.contexts ?? [], base),
    group_context_contributions: fresh.group_context_contributions ?? {},
    profiles: fresh.profiles ?? [],
    group_profile_contributions: fresh.group_profile_contributions ?? {},
    profile_contributions: mergeProfileContributions(
      held.profile_contributions ?? {},
      fresh.profile_contributions ?? {},
      fresh.profiles ?? [],
    ),
    integrations: fresh.integrations ?? [],
    integration_contributions: fresh.integration_contributions ?? {},
    local_confirmed_integrations: fresh.local_confirmed_integrations ?? [],
    local_ignored_integrations: fresh.local_ignored_integrations ?? [],
    local_integration_accounts: fresh.local_integration_accounts ?? {},
    pending_integrations: fresh.pending_integrations ?? [],
    local_awaiting_confirmation: fresh.local_awaiting_confirmation === true,
    local_writable_folders: fresh.local_writable_folders ?? [],
    local_writable_folders_notice_hidden: fresh.local_writable_folders_notice_hidden === true,
    local_auto_commit: typeof fresh.local_auto_commit === "boolean" ? fresh.local_auto_commit : null,
    local_confirmed_project_servers_id: fresh.local_confirmed_project_servers_id,
    local_ignored_project_servers_id: fresh.local_ignored_project_servers_id,
    pending_project_mcp_servers: fresh.pending_project_mcp_servers ?? [],
  };
}

/**
 * How to show one project: its name, plus a folder hint when another
 * project has the same name. `hint` is null when the name is unique.
 */
export interface ProjectLabel {
  name: string;
  hint: string | null;
  /**
   * The project is archived on this machine. `ProjectNameLabel` then shows
   * a muted "Archived" tag, so a list of references stays accurate.
   */
  archived?: true;
}

/** Split a folder path into its non-empty components (`/` or `\`). */
function pathParts(directory: string): string[] {
  return directory.split(/[\\/]+/).filter((part) => part !== "");
}

/** The last `depth` components of `parts` (all of them when fewer), joined with `/`. */
function trailingSuffix(parts: readonly string[], depth: number): string {
  return parts.slice(Math.max(0, parts.length - depth)).join("/");
}

/**
 * The shortest trailing part of `own`'s folder that no other project in
 * `peers` shares at the same depth. When every trailing part of `own` is
 * shared (its folder is a suffix of another's), the full folder is shown.
 * Compared exactly, since two folders can differ only by case on a
 * case-sensitive disk.
 */
function distinguishingHint(own: ProjectSummary, peers: readonly ProjectSummary[]): string {
  if (own.directory === "") return "no folder";
  const parts = pathParts(own.directory);
  const others = peers.filter((p) => p !== own).map((p) => pathParts(p.directory));
  for (let depth = 1; depth <= parts.length; depth++) {
    const mine = trailingSuffix(parts, depth);
    if (others.every((o) => trailingSuffix(o, depth) !== mine)) return mine;
  }
  return own.directory;
}

/**
 * Display labels for every project, keyed by `projectKeyOf`. A name that
 * only one project has (ignoring case) is shown as it is. Where a name
 * repeats, each project also gets a hint: the shortest trailing part of its
 * folder that tells it apart from the others with that name, for example
 * `consultmed/website` next to `_active/website`.
 *
 * Archived projects are marked (see `ProjectLabel.archived`) unless
 * `markArchived` is false, for a list that marks them its own way.
 */
export function projectLabels(
  summaries: readonly ProjectSummary[],
  { markArchived = true }: { markArchived?: boolean } = {},
): Map<string, ProjectLabel> {
  const byName = new Map<string, ProjectSummary[]>();
  for (const summary of summaries) {
    const lower = summary.name.toLowerCase();
    const group = byName.get(lower);
    if (group) group.push(summary);
    else byName.set(lower, [summary]);
  }
  const labels = new Map<string, ProjectLabel>();
  for (const summary of summaries) {
    const peers = byName.get(summary.name.toLowerCase()) ?? [summary];
    labels.set(projectKeyOf(summary), {
      name: summary.name,
      hint: peers.length > 1 ? distinguishingHint(summary, peers) : null,
      ...(markArchived && isArchived(summary) ? { archived: true as const } : {}),
    });
  }
  return labels;
}

/**
 * The label for `key` from `labels`, or the plain `fallbackName` (the key
 * itself when absent) for a project the list does not know.
 */
export function projectLabelFor(
  labels: ReadonlyMap<string, ProjectLabel>,
  key: string,
  fallbackName?: string,
): ProjectLabel {
  return labels.get(key) ?? { name: fallbackName ?? key, hint: null };
}

/**
 * Projects named `name` (ignoring case, after trimming), leaving out the
 * one whose key is `excludeKey`. Used to tell the user that a name is
 * shared. Sharing a name is allowed.
 */
export function projectsNamed(
  summaries: readonly ProjectSummary[],
  name: string,
  excludeKey: string | null = null,
): ProjectSummary[] {
  const lower = name.trim().toLowerCase();
  if (lower === "") return [];
  return summaries.filter((s) => s.name.toLowerCase() === lower && projectKeyOf(s) !== excludeKey);
}

/** A folder shortened for a sentence: its last two parts after `…/`, or the whole path when shorter. */
export function shortFolder(directory: string): string {
  const parts = pathParts(directory);
  return parts.length <= 2 ? directory : `…/${trailingSuffix(parts, 2)}`;
}

/**
 * A muted note for the Add Project wizard when `others` (see
 * `projectsNamed`) already use `name`. Null when nobody does. The note
 * informs; it never blocks, because projects may share a name.
 */
export function sharedNameNote(name: string, others: readonly ProjectSummary[]): string | null {
  const shown = name.trim();
  if (others.length === 0) return null;
  if (others.length > 1) {
    return `${others.length} other projects are also called \u201c${shown}\u201d. You can keep this name.`;
  }
  const folder = others[0]!.directory;
  const where = folder === "" ? "" : ` (${shortFolder(folder)})`;
  return `Another project is also called \u201c${shown}\u201d${where}. You can keep this name.`;
}

/** A label as one line of plain text: `name · hint`, or the name alone. */
export function projectLabelText(label: ProjectLabel): string {
  return label.hint === null ? label.name : `${label.name} · ${label.hint}`;
}

/** Whether this machine has archived the project. */
export function isArchived(summary: Pick<ProjectSummary, "archived">): boolean {
  return summary.archived === true;
}

/**
 * The projects a list or picker shows: every project when `showArchived` is
 * on, otherwise only the ones that are not archived. Lists that show where
 * something is used keep archived projects, so references stay accurate.
 */
export function visibleProjects<T extends Pick<ProjectSummary, "archived">>(
  summaries: readonly T[],
  showArchived: boolean,
): T[] {
  return showArchived ? [...summaries] : summaries.filter((summary) => !isArchived(summary));
}

/**
 * The keys (see `projectKeyOf`) of the archived projects in `summaries`.
 * For code that holds keys rather than summaries, such as drift sweeps.
 */
export function archivedProjectKeys(summaries: readonly ProjectSummary[]): Set<string> {
  return new Set(summaries.filter(isArchived).map(projectKeyOf));
}

/**
 * Fetch every registered project as `{local_key, id, name, directory}`.
 *
 * The first successful load also moves localStorage entries that still name
 * projects over to their keys (see `projectStorageMigration.ts`), so every
 * consumer that reads those entries after loading summaries sees keys.
 */
export async function loadProjectSummaries(): Promise<ProjectSummary[]> {
  const summaries = await invoke<ProjectSummary[]>("get_project_summaries");
  if (!Array.isArray(summaries)) {
    throw new Error("get_project_summaries did not return a list");
  }
  try {
    migrateProjectStorageOnce(window.localStorage, summaries);
  } catch (err: unknown) {
    // localStorage can be unavailable (private mode, quota). Stored UI
    // preferences are not worth failing the project list over.
    console.warn("Project localStorage migration skipped:", err);
  }
  return summaries;
}
