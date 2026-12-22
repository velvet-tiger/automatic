import { describe, expect, it } from "vitest";
import type { SessionSummary } from "./agentSessions";
import type { ProjectSummary } from "../pages/workspace/projects/types";
import { newSessionBlockedReason, sessionProjectKey, sessionStatesByProject, stripSessions } from "./workspaceSessions";

const summary = (id: string, over: Partial<SessionSummary> = {}): SessionSummary => ({
  id,
  agent: "claude",
  project: "key-a",
  folder: "/a",
  title: id,
  agentSessionId: null,
  startedAt: "2026-12-01T00:00:00Z",
  updatedAt: "2026-12-01T00:00:00Z",
  running: false,
  activity: null,
  activitySince: null,
  backgroundTasks: 0,
  ...over,
});

const SUMMARIES = [
  { local_key: "key-a", id: "id-a", name: "alpha", directory: "/a" },
  { local_key: "key-b", id: "id-b", name: "beta", directory: "/b" },
] as ProjectSummary[];

describe("sessionStatesByProject", () => {
  it("gives each project its most urgent running state", () => {
    const states = sessionStatesByProject(
      [
        summary("1", { running: true, activity: "working" }),
        summary("2", { running: true, activity: "question" }),
        summary("3", { project: "key-b", running: true, activity: "waiting" }),
      ],
      SUMMARIES,
    );
    expect(states).toEqual(new Map([["key-a", "needsYou"], ["key-b", "waiting"]]));
  });

  it("leaves out projects with only ended or held sessions", () => {
    const states = sessionStatesByProject(
      [summary("1"), summary("2", { project: "key-b", running: true, activity: "question", onHold: true })],
      SUMMARIES,
    );
    expect(states.size).toBe(0);
  });

  it("leaves out paused sessions, unless one needs the user", () => {
    const states = sessionStatesByProject(
      [
        summary("1", { running: true, activity: "working", paused: true }),
        summary("2", { project: "key-b", running: true, activity: "needsApproval", paused: true }),
      ],
      SUMMARIES,
    );
    expect(states).toEqual(new Map([["key-b", "needsYou"]]));
  });

  it("counts a session saved under a project name for that project, and drops unknown projects", () => {
    const states = sessionStatesByProject(
      [
        summary("1", { project: "beta", running: true, activity: "working" }),
        summary("2", { project: "gone", running: true, activity: "question" }),
      ],
      SUMMARIES,
    );
    expect(states).toEqual(new Map([["key-b", "working"]]));
  });
});

describe("stripSessions", () => {
  it("lists running sessions that need the user first, then the other running ones", () => {
    const list = stripSessions([
      summary("ended"),
      summary("working", { running: true, activity: "working" }),
      summary("held", { running: true, activity: "question", onHold: true }),
      summary("paused", { running: true, activity: "waiting", paused: true }),
      summary("approval", { running: true, activity: "needsApproval" }),
      summary("waiting", { running: true, activity: "waiting" }),
      summary("question", { running: true, activity: "question" }),
    ]);
    expect(list.map((s) => s.id)).toEqual(["approval", "question", "working", "waiting"]);
  });
});

describe("sessionProjectKey", () => {
  const PROJECTS = [
    { key: "key-a", name: "alpha" },
    { key: "key-b", name: "beta" },
    { key: "key-b2", name: "beta" },
  ];

  it("keeps a key and maps a unique name to its key", () => {
    expect(sessionProjectKey("key-a", PROJECTS)).toBe("key-a");
    expect(sessionProjectKey("Alpha", PROJECTS)).toBe("key-a");
  });

  it("returns a shared or unknown name as it is", () => {
    expect(sessionProjectKey("beta", PROJECTS)).toBe("beta");
    expect(sessionProjectKey("gone", PROJECTS)).toBe("gone");
  });
});

describe("newSessionBlockedReason", () => {
  it("allows a session in a writable project with a folder", () => {
    expect(newSessionBlockedReason(true, false)).toBeNull();
  });

  it("says why a project without a folder, or a read-only one, cannot take one", () => {
    expect(newSessionBlockedReason(false, false)).toMatch(/no folder/);
    expect(newSessionBlockedReason(true, true)).toMatch(/read-only/);
  });
});
