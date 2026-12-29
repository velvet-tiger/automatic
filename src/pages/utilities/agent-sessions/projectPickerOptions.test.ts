import { describe, expect, it } from "vitest";
import { sessionFixture } from "../../../test/agentMapFixtures";
import {
  SHORT_LIST_ALL_LIMIT,
  groupNamesByProject,
  highlightParts,
  pickerLists,
  projectActivity,
  searchProjects,
  shortList,
  sortByActivity,
  startingProject,
  type PickerProject,
} from "./projectPickerOptions";

const project = (key: string, name = key, directory = `/work/${key}`): PickerProject => ({ key, name, directory });

const APP = project("app", "App");
const CLI = project("cli", "CLI");
const DOCS = project("docs", "Docs", "/work/automatic/docs");
const WEB = project("web", "Web");

/** More projects than the short list shows in full, named p0, p1, ... */
const many = (count = SHORT_LIST_ALL_LIMIT + 1) => Array.from({ length: count }, (_, i) => project(`p${i}`));

describe("projectActivity", () => {
  it("counts sessions that are not archived, and notes a running one", () => {
    const activity = projectActivity(
      [APP, WEB],
      [
        sessionFixture("1", "app", { running: false, updatedAt: "2026-12-16T10:00:00Z" }),
        sessionFixture("2", "app", { running: true, updatedAt: "2026-12-16T09:00:00Z" }),
        sessionFixture("3", "app", { archived: true, running: false, updatedAt: "2026-12-16T11:00:00Z" }),
      ],
    );
    expect(activity.get("app")).toEqual({ open: 2, running: true, lastActive: "2026-12-16T11:00:00Z" });
    expect(activity.has("web")).toBe(false);
  });

  it("matches older sessions that name the project instead of its key", () => {
    const activity = projectActivity([APP], [sessionFixture("1", "App", { running: false })]);
    expect(activity.get("app")?.open).toBe(1);
  });

  it("does not count an archived running session as running", () => {
    const activity = projectActivity([APP], [sessionFixture("1", "app", { archived: true, running: true })]);
    expect(activity.get("app")).toMatchObject({ open: 0, running: false });
  });
});

describe("shortList", () => {
  it("lists every project by name, without sections, when there are few", () => {
    const list = shortList([WEB, APP, DOCS], ["web"], new Map(), "docs");
    expect(list.complete).toBe(true);
    expect(list.rows.map((r) => [r.section, r.project.name])).toEqual([
      [undefined, "App"],
      [undefined, "Docs"],
      [undefined, "Web"],
    ]);
  });

  it("lists favourites, then open sessions by latest activity, each project once", () => {
    const projects = many();
    const activity = projectActivity(projects, [
      sessionFixture("1", "p1", { updatedAt: "2026-12-16T09:00:00Z" }),
      sessionFixture("2", "p2", { updatedAt: "2026-12-16T11:00:00Z" }),
      sessionFixture("3", "p3", { updatedAt: "2026-12-16T10:00:00Z" }),
    ]);
    const list = shortList(projects, ["p3", "p0"], activity, "p0");
    expect(list.complete).toBe(false);
    expect(list.rows.map((r) => [r.section, r.project.key])).toEqual([
      ["Favourites", "p0"],
      ["Favourites", "p3"],
      ["Open sessions", "p2"],
      ["Open sessions", "p1"],
    ]);
  });

  it("lists the chosen project first under Current when it is in neither section", () => {
    const list = shortList(many(), ["p1"], new Map(), "p5");
    expect(list.rows.map((r) => [r.section, r.project.key])).toEqual([
      ["Current", "p5"],
      ["Favourites", "p1"],
    ]);
  });

  it("leaves out sessions that are all archived", () => {
    const projects = many();
    const activity = projectActivity(projects, [sessionFixture("1", "p4", { archived: true })]);
    expect(shortList(projects, [], activity, "").rows).toEqual([]);
  });

  it("ignores favourites that are not offered", () => {
    expect(shortList(many(), ["gone"], new Map(), "").rows).toEqual([]);
  });
});

describe("searchProjects", () => {
  const groups = groupNamesByProject([{ name: "Automatic", projects: ["app", "web"] }]);

  it("ranks a name that starts with the query, then one that contains it, then a group, then the folder", () => {
    const projects = [project("x", "Matic"), project("y", "Automatic tools"), DOCS, APP, project("z", "Automation")];
    expect(searchProjects(projects, groups, "  AUTOMATI ").map((p) => p.name)).toEqual([
      "Automatic tools",
      "Automation",
      "App",
      "Docs",
    ]);
  });

  it("gives every project by name for an empty query", () => {
    expect(searchProjects([WEB, CLI, APP], groups, " ").map((p) => p.name)).toEqual(["App", "CLI", "Web"]);
  });

  it("gives nothing when no project matches", () => {
    expect(searchProjects([APP, WEB], groups, "zzz")).toEqual([]);
  });
});

describe("groupNamesByProject", () => {
  it("lists each project's groups by name, once each", () => {
    const names = groupNamesByProject([
      { name: "Tools", projects: ["cli", "app"] },
      { name: "Automatic", projects: ["app", "app"] },
    ]);
    expect(names.get("app")).toEqual(["Automatic", "Tools"]);
    expect(names.get("cli")).toEqual(["Tools"]);
  });
});

describe("pickerLists", () => {
  it("gives All, Favourites, Open sessions, groups by name, then Other projects", () => {
    const activity = projectActivity([APP, CLI, DOCS, WEB], [sessionFixture("1", "cli")]);
    const lists = pickerLists([APP, CLI, DOCS, WEB], ["web", "gone"], activity, [
      { name: "Tools", projects: ["cli"] },
      { name: "Automatic", projects: ["app", "web"] },
      { name: "Empty", projects: ["gone"] },
    ]);
    expect(lists.map((l) => [l.id, l.label, [...l.keys].sort()])).toEqual([
      ["all", "All projects", ["app", "cli", "docs", "web"]],
      ["favourites", "Favourites", ["web"]],
      ["open", "Open sessions", ["cli"]],
      ["group:Automatic", "Automatic", ["app", "web"]],
      ["group:Tools", "Tools", ["cli"]],
      ["other", "Other projects", ["docs"]],
    ]);
  });

  it("leaves out Other projects when there are no groups", () => {
    expect(pickerLists([APP], [], new Map(), []).map((l) => l.id)).toEqual(["all", "favourites", "open"]);
  });
});

describe("sortByActivity", () => {
  it("puts the latest activity first and projects without sessions last, by name", () => {
    const projects = [WEB, DOCS, APP, CLI];
    const activity = projectActivity(projects, [
      sessionFixture("1", "docs", { updatedAt: "2026-12-16T09:00:00Z" }),
      sessionFixture("2", "web", { updatedAt: "2026-12-16T10:00:00Z" }),
    ]);
    expect(sortByActivity(projects, activity).map((p) => p.key)).toEqual(["web", "docs", "app", "cli"]);
  });
});

describe("highlightParts", () => {
  it("marks the first match without case", () => {
    expect(highlightParts("is4ssr-demo", "SSR")).toEqual([
      { text: "is4", match: false },
      { text: "ssr", match: true },
      { text: "-demo", match: false },
    ]);
  });

  it("gives the whole text unmarked for an empty or missing query", () => {
    expect(highlightParts("App", "")).toEqual([{ text: "App", match: false }]);
    expect(highlightParts("App", "x")).toEqual([{ text: "App", match: false }]);
  });
});

describe("startingProject", () => {
  it("prefers the last viewed project, then the first favourite by name, then the first project", () => {
    const all = [WEB, DOCS, CLI, APP];
    expect(startingProject(all, "docs", ["app"])).toBe("docs");
    expect(startingProject(all, null, ["cli", "app"])).toBe("app");
    expect(startingProject(all, "gone", ["cli"])).toBe("cli");
    expect(startingProject(all, null, ["gone"])).toBe("web");
    expect(startingProject([], "docs", ["app"])).toBe("");
  });

  it("skips archived projects unless there is nothing else", () => {
    const archived = { ...APP, archived: true };
    expect(startingProject([archived, WEB], "app", ["app"])).toBe("web");
    expect(startingProject([archived], null, [])).toBe("app");
  });
});
