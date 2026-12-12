import { describe, expect, it } from "vitest";
import { knownTabs, SECTION_LABELS, SECTIONS, sectionForTab } from "./sections";

describe("sections", () => {
  it("labels the projects section Workspace and has no separate sessions section", () => {
    expect(SECTIONS.map((s) => SECTION_LABELS[s])).toEqual(["Workspace", "Library", "Discover", "Tools"]);
  });

  it("no longer knows the Agent Sessions tab", () => {
    expect(knownTabs(SECTIONS).has("agent-sessions")).toBe(false);
    expect(knownTabs(SECTIONS).has("projects")).toBe(true);
    expect(knownTabs(SECTIONS).has("settings")).toBe(true);
  });

  it("puts project tabs, and unknown tabs, in Workspace", () => {
    expect(sectionForTab("project-groups")).toBe("projects");
    expect(sectionForTab("all-sessions")).toBe("projects");
    expect(sectionForTab("unknown-tab")).toBe("projects");
    expect(sectionForTab("skills")).toBe("library");
  });
});
