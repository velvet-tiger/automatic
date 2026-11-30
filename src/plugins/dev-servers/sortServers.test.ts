import { afterEach, describe, expect, it } from "vitest";
import {
  SERVER_SORT_STORAGE_KEY,
  loadServerSortOrder,
  parseServerSortOrder,
  saveServerSortOrder,
  serverRecency,
  sortServerGroups,
  type ServerGroup,
} from "./sortServers";
import type { DevServerStatus } from "./types";

function server(name: string, extra: Partial<DevServerStatus> = {}): DevServerStatus {
  return {
    id: `${name}-id`,
    project: "p",
    name,
    package_manager: "npm",
    script: "dev",
    subdirectory: "",
    running: false,
    ...extra,
  };
}

function group(label: string, servers: DevServerStatus[]): ServerGroup {
  return { projectKey: label.toLowerCase(), label, servers };
}

const labelsOf = (groups: ServerGroup[]) => groups.map((g) => g.label);
const namesOf = (g: ServerGroup) => g.servers.map((s) => s.name);

describe("sortServerGroups", () => {
  it("alphabetical: orders tiles and servers by name, ignoring case", () => {
    const sorted = sortServerGroups(
      [group("helix", [server("web"), server("Api")]), group("Automatic", [server("dev")]), group("beta", [server("dev")])],
      "alphabetical",
    );
    expect(labelsOf(sorted)).toEqual(["Automatic", "beta", "helix"]);
    expect(namesOf(sorted[2])).toEqual(["Api", "web"]);
  });

  it("recent: newest start time first, falling back to the configured time", () => {
    const sorted = sortServerGroups(
      [
        group("old", [server("a", { created_at: "2026-01-01T00:00:00Z" })]),
        group("started", [
          server("idle", { created_at: "2026-02-01T00:00:00Z" }),
          server("ran", { created_at: "2025-01-01T00:00:00Z", started_at: "2026-11-30T09:00:00Z" }),
        ]),
        group("new", [server("b", { created_at: "2026-10-01T00:00:00Z" })]),
        group("unknown", [server("c")]),
      ],
      "recent",
    );
    expect(labelsOf(sorted)).toEqual(["started", "new", "old", "unknown"]);
    expect(namesOf(sorted[0])).toEqual(["ran", "idle"]);
  });

  it("recent: tiles with no timestamps fall back to alphabetical", () => {
    const sorted = sortServerGroups([group("zeta", [server("a")]), group("alpha", [server("b")])], "recent");
    expect(labelsOf(sorted)).toEqual(["alpha", "zeta"]);
  });

  it("active: running tiles and servers first, then alphabetical within each", () => {
    const sorted = sortServerGroups(
      [
        group("alpha", [server("x")]),
        group("zulu", [server("b"), server("a", { running: true })]),
        group("mike", [server("c", { running: true })]),
        group("bravo", [server("d")]),
      ],
      "active",
    );
    expect(labelsOf(sorted)).toEqual(["mike", "zulu", "alpha", "bravo"]);
    expect(namesOf(sorted[1])).toEqual(["a", "b"]);
  });

  it("does not mutate the input", () => {
    const input = [group("b", [server("z"), server("a")]), group("a", [server("m")])];
    sortServerGroups(input, "alphabetical");
    expect(labelsOf(input)).toEqual(["b", "a"]);
    expect(namesOf(input[0])).toEqual(["z", "a"]);
  });
});

describe("serverRecency", () => {
  it("ignores an unparseable timestamp", () => {
    expect(serverRecency(server("a", { started_at: "nope", created_at: "2026-01-01T00:00:00Z" }))).toBe(
      Date.parse("2026-01-01T00:00:00Z"),
    );
  });
});

describe("sort order preference", () => {
  afterEach(() => localStorage.removeItem(SERVER_SORT_STORAGE_KEY));

  it("defaults to alphabetical for missing or unknown values", () => {
    expect(parseServerSortOrder(null)).toBe("alphabetical");
    expect(parseServerSortOrder("sideways")).toBe("alphabetical");
    expect(loadServerSortOrder()).toBe("alphabetical");
  });

  it("round-trips through localStorage", () => {
    saveServerSortOrder("active");
    expect(loadServerSortOrder()).toBe("active");
  });
});
