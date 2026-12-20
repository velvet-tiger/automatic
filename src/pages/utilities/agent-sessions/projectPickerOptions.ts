import type { FooterSelectOption } from "../../../components/FooterSelect";
import type { SidebarGroup } from "../../../lib/useProjectGroups";

/** A project the new-session picker can offer. */
export interface PickerProject {
  key: string;
  name: string;
}

/** Section title for starred projects. */
export const FAVOURITES_SECTION = "Favourites";
/** Section title for projects in no group, as the Workspace sidebar names them. */
export const OTHER_PROJECTS_SECTION = "Other Projects";

/**
 * The new-session project list, in the Workspace sidebar's sections:
 * Favourites, then each project group by name, then Other Projects for the
 * projects in no group. Projects sort by name in each section. A favourite
 * is also listed in its group, and a project in two groups is listed in
 * both. Empty sections are left out. With no favourites and no groups among
 * `projects`, the list is flat in the order given, with no section titles.
 *
 * @param projects the projects the picker may offer
 * @param favourites the starred projects' keys
 * @param groups the project groups, with their member keys
 * @returns the picker options
 */
export function projectPickerOptions(
  projects: readonly PickerProject[],
  favourites: readonly string[],
  groups: readonly SidebarGroup[],
): FooterSelectOption<string>[] {
  const byKey = new Map(projects.map((p) => [p.key, p]));
  const byName = (a: PickerProject, b: PickerProject) => a.name.localeCompare(b.name);
  const membersOf = (keys: readonly string[]) =>
    keys.flatMap((key) => byKey.get(key) ?? []).sort(byName);

  const starred = membersOf([...new Set(favourites)]);
  const grouped = [...groups]
    .sort((a, b) => a.name.localeCompare(b.name))
    .map((g) => ({ name: g.name, members: membersOf([...new Set(g.projects)]) }))
    .filter((g) => g.members.length > 0);

  if (starred.length === 0 && grouped.length === 0) {
    return projects.map((p) => ({ value: p.key, label: p.name }));
  }

  const inGroup = new Set(grouped.flatMap((g) => g.members.map((p) => p.key)));
  const others = projects.filter((p) => !inGroup.has(p.key)).sort(byName);
  const section = (title: string, members: readonly PickerProject[]) =>
    members.map((p) => ({ value: p.key, label: p.name, section: title }));

  return [
    ...section(FAVOURITES_SECTION, starred),
    ...grouped.flatMap((g) => section(g.name, g.members)),
    ...section(OTHER_PROJECTS_SECTION, others),
  ];
}
