/**
 * The app's top-level sections: the pill in the top bar, the tabs each one
 * holds, and its label.
 *
 * Section ids are saved in localStorage, so they are not the labels: the
 * "projects" section is labelled Workspace. It holds the projects and their
 * agent sessions. Older builds saved it as "workspace", and kept agent
 * sessions in a "sessions" section (see savedNavigation.ts).
 */

export type Section = "projects" | "library" | "discover" | "tools";

/** Every section, in pill order. */
export const SECTIONS: readonly Section[] = ["projects", "library", "discover", "tools"];

/** The Workspace's All sessions view: every project's agent sessions. Needs agents on. */
export const ALL_SESSIONS_TAB = "all-sessions";

/** The Workspace's Agent Map: a live map of the sessions and orchestrators of every project, or of a group. Needs agents on. */
export const ALL_MAP_TAB = "all-map";

/** The Workspace's Queues: the work that sessions of every project take turns in. Shown for all projects only. Needs agents on. */
export const ALL_QUEUES_TAB = "all-queues";

/** The Workspace's All pull requests view: the pull requests of every project, or of a group. Needs the GitHub plugin on. */
export const ALL_PULLS_TAB = "all-pulls";

export const SECTION_TABS: Record<Section, string[]> = {
  projects: ["projects", "project-groups", ALL_SESSIONS_TAB, ALL_MAP_TAB, ALL_QUEUES_TAB, ALL_PULLS_TAB],
  library: ["library-home", "templates", "profiles", "contexts", "instructions", "rules", "subagents", "commands", "hooks", "skills", "integrations", "mcp", "providers", "tools"],
  discover: ["discover-home", "community-featured", "discover-integrations", "discover-templates", "skill-store", "discover-mcp"],
  tools: ["tools-home", "usage", "library-generator", "token-estimator", "ai-playground", "recommendations", "mcp-setup", "dev-servers", "maildev", "github-prs"],
};

export const DEFAULT_TAB: Record<Section, string> = {
  projects: "projects",
  library: "library-home",
  discover: "discover-home",
  tools: "tools-home",
};

export const SECTION_LABELS: Record<Section, string> = {
  projects: "Workspace",
  library: "Library",
  discover: "Discover",
  tools: "Tools",
};

/** Every tab id the content area renders for `sections`, plus the two outside any section. */
export function knownTabs(sections: readonly Section[]): ReadonlySet<string> {
  return new Set([...sections.flatMap((s) => SECTION_TABS[s]), "settings", "sync"]);
}

/** The section that holds `tabId`. Workspace for a tab outside every section. */
export function sectionForTab(tabId: string): Section {
  return SECTIONS.find((s) => SECTION_TABS[s].includes(tabId)) ?? "projects";
}
