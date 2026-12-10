import { describe, it, expect } from "vitest";
import { projectForWorkspace, projectToReopen } from "./sharedProjectSelection";

describe("shared project selection", () => {
  it("reopens the project last picked in Workspace", () => {
    expect(projectToReopen({ key: "key-api", from: "sessions" }, "key-app")).toBe("key-api");
    expect(projectToReopen({ key: "key-api", from: "sessions" }, null)).toBe("key-api");
  });

  it("otherwise reopens the Projects page's own last project, or its list", () => {
    expect(projectToReopen({ key: "key-app", from: "projects" }, "key-app")).toBe("key-app");
    // Back to the list after picking key-app: the list stays.
    expect(projectToReopen({ key: "key-app", from: "projects" }, null)).toBeNull();
    expect(projectToReopen(null, null)).toBeNull();
  });

  it("carries only a Projects pick to the Workspace", () => {
    expect(projectForWorkspace({ key: "key-app", from: "projects" })).toBe("key-app");
    expect(projectForWorkspace({ key: "key-app", from: "sessions" })).toBeNull();
    expect(projectForWorkspace(null)).toBeNull();
  });
});
