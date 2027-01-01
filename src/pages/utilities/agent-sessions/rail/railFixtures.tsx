/**
 * Test support for the Context Rail: a project, canned backend replies,
 * and a render helper with the rail's callbacks as spies.
 */
import type { ReactNode } from "react";
import { vi, type Mock } from "vitest";
import type { ProjectEditorTab } from "../../../../lib/contextRail";
import type { SessionRepository, SessionUsage, TaskLink } from "../../../../lib/agentSessions";
import { render } from "@testing-library/react";
import { mockInvoke, type InvokeRoute } from "../../../../test/tauriMock";
import { refreshPlugins } from "../../../../plugins/usePlugin";
import type { Project } from "../../../workspace/projects/types";
import { INBOX_STORAGE_KEY, INBOX_STORAGE_VERSION, resetInboxStoreForTests } from "../../../../plugins/github-prs/inboxStore";
import type { PullSummary } from "../../../../plugins/github-prs/types";
import { RailProvider } from "./RailContext";

export const PROJECT_KEY = "key-app";
export const DIRECTORY = "/work/app";
export const SESSION_ID = "session-1";

export function project(over: Partial<Project> = {}): Project {
  return {
    name: "App",
    description: "",
    directory: DIRECTORY,
    skills: ["git-commit"],
    mcp_servers: ["automatic", "github"],
    providers: [],
    agents: ["claude"],
    created_at: "",
    updated_at: "",
    tools: ["build"],
    ...over,
  };
}

/** Replies for a healthy project with both plugins on. Override any of them. */
export function railRoutes(over: Record<string, InvokeRoute> = {}): Record<string, InvokeRoute> {
  return {
    list_app_plugins: [
      { id: "build", enabled: true },
      { id: "dev-servers", enabled: true },
    ],
    read_project: JSON.stringify(project()),
    check_project_drift: JSON.stringify({ drifted: false, agents: [] }),
    check_project_problems: JSON.stringify({ has_problems: false, problems: [] }),
    list_contexts: [],
    get_project_docs: JSON.stringify({}),
    get_project_memories: {},
    list_mcp_server_local_status: {},
    get_project_git_activity: null,
    list_features: [],
    list_dev_server_statuses: [],
    list_project_scripts: { scripts: [], hidden: [], problems: [] },
    session_merge_queue_list: [],
    ...over,
  };
}

/** Mock the backend and load the plugin switches from it. */
export async function mockRail(over: Record<string, InvokeRoute> = {}): Promise<void> {
  mockInvoke(railRoutes(over));
  await refreshPlugins();
}

export interface RailSpies {
  insert: Mock<(text: string) => void>;
  attach: Mock<(paths: string[]) => void>;
  openProject: Mock<(tab?: ProjectEditorTab) => void>;
  openServer: Mock<(serverId: string) => void>;
  openSkills: Mock<() => void>;
  onPinned: Mock<() => void>;
  compact: Mock<() => void>;
}

/** The session state the Usage panel reads. Defaults to a running session with no reading yet. */
export interface RailSession {
  running?: boolean;
  usage?: SessionUsage | null;
  selectedModel?: string | null;
  /** False leaves compacting unavailable, as during a turn. */
  canCompact?: boolean;
  /** False for an orchestrator run, which has no Changes panel. */
  changesOn?: boolean;
  /** The agent is working on a turn. */
  turnActive?: boolean;
  /** The session's task link. Missing for a session that cannot have one. */
  task?: { link: TaskLink | null };
  /** For a session that works on several repositories. */
  repositories?: readonly SessionRepository[];
}

/** Render `children` inside a rail for the test project. */
export function renderInRail(
  children: ReactNode,
  worktree: { branch: string; folder: string } | null = null,
  session: RailSession = {},
): RailSpies {
  const spies: RailSpies = {
    insert: vi.fn<(text: string) => void>(),
    attach: vi.fn<(paths: string[]) => void>(),
    openProject: vi.fn<(tab?: ProjectEditorTab) => void>(),
    openServer: vi.fn<(serverId: string) => void>(),
    openSkills: vi.fn<() => void>(),
    onPinned: vi.fn<() => void>(),
    compact: vi.fn<() => void>(),
  };
  render(
    <RailProvider
      sessionId={SESSION_ID}
      projectKey={PROJECT_KEY}
      directory={DIRECTORY}
      worktree={worktree}
      turnActive={session.turnActive ?? false}
      running={session.running ?? true}
      changesOn={session.changesOn}
      task={session.task && { projectKey: PROJECT_KEY, projectName: "demo", sessionTitle: "My session", link: session.task.link }}
      repositories={session.repositories}
      usage={session.usage ?? null}
      selectedModel={session.selectedModel ?? null}
      compact={session.canCompact === false ? undefined : spies.compact}
      insert={spies.insert}
      attach={spies.attach}
      openProject={spies.openProject}
      openServer={spies.openServer}
      openSkills={spies.openSkills}
      onPinned={spies.onPinned}
    >
      {children}
    </RailProvider>,
  );
  return spies;
}

/** The worktree of a test session, on branch `session/20261218-a1b2`. */
export const WORKTREE = { branch: "session/20261218-a1b2", folder: "/work/app/.automatic/worktrees/session-20261218-a1b2" };

/** An open pull request from the test session's worktree branch, in the test project. */
export function sessionPull(over: Partial<PullSummary> = {}): PullSummary {
  return {
    number: 7,
    title: "Fix the login drawer",
    url: "https://github.com/acme/app/pull/7",
    repo: "acme/app",
    author: null,
    isDraft: false,
    createdAt: "2026-12-18T00:00:00Z",
    updatedAt: "2026-12-18T00:00:00Z",
    reviewDecision: null,
    mergeable: "MERGEABLE",
    checks: null,
    additions: 1,
    deletions: 0,
    headRef: WORKTREE.branch,
    baseRef: "main",
    isCrossRepository: false,
    labels: [],
    reasons: ["authored"],
    projects: [{ key: PROJECT_KEY, name: "App", repository: null, readOnly: false, owner: "acme" }],
    ...over,
  };
}

/** Store `pulls` as the shared pull request list, as if it loaded a minute ago. */
export function storePulls(...pulls: PullSummary[]): void {
  localStorage.setItem(
    INBOX_STORAGE_KEY,
    JSON.stringify({
      version: INBOX_STORAGE_VERSION,
      refreshedAt: Date.now() - 60_000,
      inbox: { login: "ana", pulls, truncated: false, projects: [] },
    }),
  );
  resetInboxStoreForTests();
}

/** The plugin switches with the Pull Requests plugin on as well. */
export const PULLS_PLUGINS = [
  { id: "build", enabled: true },
  { id: "dev-servers", enabled: true },
  { id: "github_prs", enabled: true },
];
