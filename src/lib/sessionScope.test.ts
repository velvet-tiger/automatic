import { describe, expect, it } from "vitest";
import { UNGROUPED_SCOPE, scopeProjectKeys } from "./sessionScope";
import type { LoadedProjectGroups } from "./useProjectGroups";

const loaded: LoadedProjectGroups = {
  summaries: [],
  projects: ["a", "b", "c", "d"],
  groups: [
    { name: "Aura", projects: ["a", "b"] },
    { name: "Tiger", projects: ["b", "c"] },
  ],
};

describe("scopeProjectKeys", () => {
  it("gives a group's members", () => {
    expect([...scopeProjectKeys("Aura", loaded)]).toEqual(["a", "b"]);
  });

  it("gives the projects in no group for Other Projects", () => {
    expect([...scopeProjectKeys(UNGROUPED_SCOPE, loaded)]).toEqual(["d"]);
  });

  it("gives no projects for a group that no longer exists", () => {
    expect(scopeProjectKeys("Deleted", loaded).size).toBe(0);
  });
});
