/**
 * The app's top-level sections: the pill in the top bar, the tabs each one
 * holds, and its label.
 *
 * Section ids are saved in localStorage, so they are not the labels: the
 * "sessions" section is labelled Workspace, and the "projects" section was
 * saved as "workspace" before it was renamed (see savedNavigation.ts).
 */

export type Section = "projects" | "sessions" | "library" | "discover" | "tools";

/** Every section, in pill order. */
const ALL_SECTIONS: readonly Section[] = ["projects", "sessions", "library", "discover", "tools"];

export const SECTION_TABS: Record<Section, string[]> = {
  projects: ["projects", "project-groups"],
  sessions: ["agent-sessions"],
  library: ["library-home", "templates", "profiles", "contexts", "instructions", "rules", "subagents", "commands", "hooks", "skills", "mcp", "providers", "tools"],
  discover: ["discover-home", "community-featured", "discover-collections", "discover-templates", "skill-store", "discover-mcp"],
  tools: ["tools-home", "library-generator", "token-estimator", "ai-playground", "recommendations", "mcp-setup", "dev-servers", "maildev"],
};

export const DEFAULT_TAB: Record<Section, string> = {
  projects: "projects",
  sessions: "agent-sessions",
  library: "library-home",
  discover: "discover-home",
  tools: "tools-home",
};

export const SECTION_LABELS: Record<Section, string> = {
  projects: "Projects",
  sessions: "Workspace",
  library: "Library",
  discover: "Discover",
  tools: "Tools",
};

/**
 * The sections to show, in pill order. Workspace holds only agent sessions,
 * so it shows only when `agentSessions` (the Enable agents setting) is on.
 */
export function shownSections(agentSessions: boolean): readonly Section[] {
  return ALL_SECTIONS.filter((s) => s !== "sessions" || agentSessions);
}

/** Every tab id the content area renders for `sections`, plus the two outside any section. */
export function knownTabs(sections: readonly Section[]): ReadonlySet<string> {
  return new Set([...sections.flatMap((s) => SECTION_TABS[s]), "settings", "sync"]);
}

/** The section that holds `tabId`. Projects for a tab outside every section. */
export function sectionForTab(tabId: string): Section {
  return ALL_SECTIONS.find((s) => SECTION_TABS[s].includes(tabId)) ?? "projects";
}
