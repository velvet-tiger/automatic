import { describe, expect, it } from "vitest";
import { projectPickerOptions } from "./projectPickerOptions";

const APP = { key: "app", name: "App" };
const CLI = { key: "cli", name: "CLI" };
const DOCS = { key: "docs", name: "Docs" };
const WEB = { key: "web", name: "Web" };

describe("projectPickerOptions", () => {
  it("is a flat list in the given order with no favourites and no groups", () => {
    expect(projectPickerOptions([WEB, APP], [], [])).toEqual([
      { value: "web", label: "Web" },
      { value: "app", label: "App" },
    ]);
  });

  it("lists favourites first, then groups by name, then Other Projects", () => {
    const options = projectPickerOptions(
      [APP, CLI, DOCS, WEB],
      ["web", "app"],
      [
        { name: "Tools", projects: ["cli"] },
        { name: "Automatic", projects: ["web", "app"] },
      ],
    );
    expect(options.map((o) => [o.section, o.label])).toEqual([
      ["Favourites", "App"],
      ["Favourites", "Web"],
      ["Automatic", "App"],
      ["Automatic", "Web"],
      ["Tools", "CLI"],
      ["Other Projects", "Docs"],
    ]);
  });

  it("leaves out projects the picker cannot offer, and groups left empty", () => {
    const options = projectPickerOptions([APP, DOCS], ["gone"], [{ name: "Old", projects: ["gone"] }, { name: "Team", projects: ["app"] }]);
    expect(options.map((o) => [o.section, o.label])).toEqual([
      ["Team", "App"],
      ["Other Projects", "Docs"],
    ]);
  });

  it("uses sections when only favourites are set", () => {
    const options = projectPickerOptions([APP, DOCS], ["docs"], []);
    expect(options.map((o) => [o.section, o.label])).toEqual([
      ["Favourites", "Docs"],
      ["Other Projects", "App"],
      ["Other Projects", "Docs"],
    ]);
  });

  it("lists a project once per section even when a key repeats", () => {
    const options = projectPickerOptions([APP], ["app", "app"], [{ name: "Team", projects: ["app", "app"] }]);
    expect(options.map((o) => [o.section, o.label])).toEqual([
      ["Favourites", "App"],
      ["Team", "App"],
    ]);
  });
});
