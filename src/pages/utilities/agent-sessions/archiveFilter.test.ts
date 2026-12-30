/** What the Archive page lists: its search, its filters and its date headings. */
import { describe, it, expect } from "vitest";
import type { SessionSummary } from "../../../lib/agentSessions";
import { archiveSections, filterArchived, type ArchiveFilter } from "./archiveFilter";

const session = (over: Partial<SessionSummary>): SessionSummary => ({
  id: "a",
  agent: "claude",
  project: "key-app",
  folder: "/work/app",
  title: "Fix the build",
  agentSessionId: null,
  startedAt: "2026-12-07T00:00:00Z",
  updatedAt: "2026-12-07T00:00:00Z",
  running: false,
  activity: null,
  activitySince: null,
  backgroundTasks: 0,
  archived: true,
  ...over,
});

const ALL: ArchiveFilter = { text: "", project: null, startedBy: "anyone" };
const ids = (list: SessionSummary[], filter: Partial<ArchiveFilter>) =>
  filterArchived(list, { ...ALL, ...filter }, (project) => (project === "App" ? "key-app" : project)).map((s) => s.id);

describe("filterArchived", () => {
  it("lists only archived sessions that are not running", () => {
    const list = [session({}), session({ id: "b", archived: false }), session({ id: "c", running: true })];
    expect(ids(list, {})).toEqual(["a"]);
  });

  it("finds every word, in any order and case, in the title or the reference", () => {
    const list = [session({ externalRef: "VEL-12" }), session({ id: "b", title: "Fix docs" }), session({ id: "c", title: null })];
    expect(ids(list, { text: " BUILD vel-12 " })).toEqual(["a"]);
    expect(ids(list, { text: "fix" })).toEqual(["a", "b"]);
    expect(ids(list, { text: "new session" })).toEqual(["c"]);
  });

  it("filters by project, saved by key or by name, and by who started the session", () => {
    const list = [session({}), session({ id: "b", project: "Docs", orchestratorId: "o" }), session({ id: "c", project: "App", orchestratorId: "o" })];
    expect(ids(list, { project: "key-app" })).toEqual(["a", "c"]);
    expect(ids(list, { startedBy: "user" })).toEqual(["a"]);
    expect(ids(list, { startedBy: "orchestrator" })).toEqual(["b", "c"]);
  });
});

describe("archiveSections", () => {
  it("groups sessions by day, then period, then month", () => {
    const now = new Date(2026, 11, 30, 1);
    const at = (month: number, day: number) => session({ updatedAt: new Date(2026, month, day, 23).toISOString() });
    const sections = archiveSections(
      [session({ updatedAt: now.toISOString() }), at(11, 29), at(11, 23), at(11, 22), at(10, 1), at(10, 1), session({ updatedAt: "t0" })],
      now,
    );
    const november = new Date(2026, 10, 1).toLocaleDateString(undefined, { month: "long", year: "numeric" });
    expect(sections.map((s) => [s.title, s.sessions.length])).toEqual([
      ["Today", 1],
      ["Yesterday", 1],
      ["Previous 7 days", 1],
      ["Previous 30 days", 1],
      [november, 2],
      ["Unknown date", 1],
    ]);
  });
});
