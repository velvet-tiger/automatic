import { describe, expect, it } from "vitest";
import { knownTabs, SECTION_LABELS, sectionForTab, shownSections } from "./sections";

describe("sections", () => {
  it("shows Workspace second, and only with the agent sessions flag", () => {
    expect(shownSections(true).map((s) => SECTION_LABELS[s])).toEqual([
      "Projects",
      "Workspace",
      "Library",
      "Discover",
      "Tools",
    ]);
    expect(shownSections(false).map((s) => SECTION_LABELS[s])).toEqual(["Projects", "Library", "Discover", "Tools"]);
  });

  it("keeps Agent Sessions out of the known tabs when Workspace is hidden", () => {
    expect(knownTabs(shownSections(true)).has("agent-sessions")).toBe(true);
    expect(knownTabs(shownSections(false)).has("agent-sessions")).toBe(false);
    expect(knownTabs(shownSections(false)).has("settings")).toBe(true);
  });

  it("puts Agent Sessions in Workspace, not Tools", () => {
    expect(sectionForTab("agent-sessions")).toBe("sessions");
    expect(sectionForTab("project-groups")).toBe("projects");
    expect(sectionForTab("unknown-tab")).toBe("projects");
  });
});
