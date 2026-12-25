import { describe, expect, it } from "vitest";
import { FALLBACK_SECTION, FALLBACK_TAB, migrateSavedSection, migrateSavedTab, migrateSidebarStates } from "./savedNavigation";

const KNOWN_TABS = new Set(["projects", "skills", "skill-store", "settings", "sync"]);
const SECTIONS = ["projects", "library", "discover", "tools"] as const;

describe("migrateSavedTab", () => {
  it("keeps a tab the app still renders", () => {
    expect(migrateSavedTab("skills", KNOWN_TABS)).toBe("skills");
    expect(migrateSavedTab("settings", KNOWN_TABS)).toBe("settings");
  });

  it("sends the removed Getting Started tab to Projects", () => {
    expect(migrateSavedTab("getting-started", KNOWN_TABS)).toBe("projects");
  });

  it("sends the removed Agent Sessions tab to Projects", () => {
    expect(migrateSavedTab("agent-sessions", KNOWN_TABS)).toBe("projects");
  });

  it("opens Discover Integrations for a saved Collections tab", () => {
    expect(migrateSavedTab("discover-collections", new Set([...KNOWN_TABS, "discover-integrations"]))).toBe(
      "discover-integrations",
    );
  });

  it("sends older removed tabs to their replacements", () => {
    expect(migrateSavedTab("dashboard", KNOWN_TABS)).toBe("projects");
    expect(migrateSavedTab("activity", KNOWN_TABS)).toBe("projects");
    expect(migrateSavedTab("configuration", KNOWN_TABS)).toBe("projects");
    expect(migrateSavedTab("support", KNOWN_TABS)).toBe("settings");
  });

  it("falls back to Projects for a missing or unknown tab", () => {
    expect(migrateSavedTab(null, KNOWN_TABS)).toBe(FALLBACK_TAB);
    expect(migrateSavedTab("", KNOWN_TABS)).toBe(FALLBACK_TAB);
    expect(migrateSavedTab("tab-from-a-newer-build", KNOWN_TABS)).toBe(FALLBACK_TAB);
    expect(migrateSavedTab("constructor", KNOWN_TABS)).toBe(FALLBACK_TAB);
  });
});

describe("migrateSavedSection", () => {
  it("keeps a section that still exists", () => {
    expect(migrateSavedSection("library", SECTIONS)).toBe("library");
  });

  it("sends the removed Start section to Projects", () => {
    expect(migrateSavedSection("start", SECTIONS)).toBe("projects");
  });

  it("sends the old projects id to Projects", () => {
    expect(migrateSavedSection("workspace", SECTIONS)).toBe("projects");
  });

  it("sends the removed agent sessions section to Projects, now labelled Workspace", () => {
    expect(migrateSavedSection("sessions", SECTIONS)).toBe("projects");
  });

  it("sends the old Marketplace and Community sections to Discover", () => {
    expect(migrateSavedSection("marketplace", SECTIONS)).toBe("discover");
    expect(migrateSavedSection("community", SECTIONS)).toBe("discover");
  });

  it("falls back to Projects for a missing or unknown section", () => {
    expect(migrateSavedSection(null, SECTIONS)).toBe(FALLBACK_SECTION);
    expect(migrateSavedSection("nowhere", SECTIONS)).toBe(FALLBACK_SECTION);
    expect(migrateSavedSection("constructor", SECTIONS)).toBe(FALLBACK_SECTION);
  });

  it("throws when the fallback section is not known", () => {
    expect(() => migrateSavedSection("start", ["library"] as const)).toThrow(/projects/);
  });
});

describe("migrateSidebarStates", () => {
  it("moves the old Workspace sidebar state to Projects", () => {
    expect(migrateSidebarStates({ workspace: true, library: false }, SECTIONS)).toEqual({
      projects: true,
      library: false,
    });
  });

  it("moves the old sessions sidebar state to Projects", () => {
    expect(migrateSidebarStates({ sessions: true, library: false }, SECTIONS)).toEqual({ projects: true, library: false });
  });

  it("keeps the first renamed value when two old ids map to Projects", () => {
    expect(migrateSidebarStates({ workspace: false, sessions: true }, SECTIONS)).toEqual({ projects: false });
  });

  it("prefers a value already saved under the new id", () => {
    expect(migrateSidebarStates({ workspace: true, projects: false }, SECTIONS)).toEqual({ projects: false });
  });

  it("drops ids that are not sections and values that are not booleans", () => {
    const saved = { start: true, nowhere: true, tools: "yes" } as unknown as Record<string, boolean>;
    expect(migrateSidebarStates(saved, SECTIONS)).toEqual({ projects: true });
  });
});
