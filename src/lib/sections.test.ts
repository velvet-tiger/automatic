import { describe, expect, it } from "vitest";
import { COLLECTIONS_REPLACEMENT_TAB, migrateSavedTab } from "./savedNavigation";
import { ALL_MAP_TAB, ALL_PULLS_TAB, ALL_QUEUES_TAB, knownTabs, SECTION_LABELS, SECTIONS, sectionForTab } from "./sections";

describe("sections", () => {
  it("labels the projects section Workspace and has no separate sessions section", () => {
    expect(SECTIONS.map((s) => SECTION_LABELS[s])).toEqual(["Workspace", "Library", "Discover", "Tools"]);
  });

  it("no longer knows the Agent Sessions tab", () => {
    expect(knownTabs(SECTIONS).has("agent-sessions")).toBe(false);
    expect(knownTabs(SECTIONS).has("projects")).toBe(true);
    expect(knownTabs(SECTIONS).has("settings")).toBe(true);
    expect(knownTabs(SECTIONS).has(ALL_PULLS_TAB)).toBe(true);
    expect(migrateSavedTab(ALL_PULLS_TAB, knownTabs(SECTIONS))).toBe(ALL_PULLS_TAB);
    expect(knownTabs(SECTIONS).has(ALL_MAP_TAB)).toBe(true);
    expect(migrateSavedTab(ALL_MAP_TAB, knownTabs(SECTIONS))).toBe(ALL_MAP_TAB);
    expect(migrateSavedTab(ALL_QUEUES_TAB, knownTabs(SECTIONS))).toBe(ALL_QUEUES_TAB);
  });

  it("opens Discover Integrations for a saved Collections tab", () => {
    const tabs = knownTabs(SECTIONS);
    expect(tabs.has("discover-collections")).toBe(false);
    expect(tabs.has(COLLECTIONS_REPLACEMENT_TAB)).toBe(true);
    const opened = migrateSavedTab("discover-collections", tabs);
    expect(opened).toBe("discover-integrations");
    expect(sectionForTab(opened)).toBe("discover");
  });

  it("puts project tabs, and unknown tabs, in Workspace", () => {
    expect(sectionForTab("project-groups")).toBe("projects");
    expect(sectionForTab("all-sessions")).toBe("projects");
    expect(sectionForTab(ALL_PULLS_TAB)).toBe("projects");
    expect(sectionForTab(ALL_MAP_TAB)).toBe("projects");
    expect(sectionForTab(ALL_QUEUES_TAB)).toBe("projects");
    expect(sectionForTab("unknown-tab")).toBe("projects");
    expect(sectionForTab("skills")).toBe("library");
  });
});
