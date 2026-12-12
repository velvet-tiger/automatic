/**
 * Test support for the Context Rail: a project, canned backend replies,
 * and a render helper with the rail's callbacks as spies.
 */
import type { ReactNode } from "react";
import { vi, type Mock } from "vitest";
import type { ProjectEditorTab } from "../../../../lib/contextRail";
import type { SessionUsage } from "../../../../lib/agentSessions";
import { render } from "@testing-library/react";
import { mockInvoke, type InvokeRoute } from "../../../../test/tauriMock";
import { refreshPlugins } from "../../../../plugins/usePlugin";
import type { Project } from "../../../workspace/projects/types";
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
  openSkills: Mock<() => void>;
  onPinned: Mock<() => void>;
  compact: Mock<() => void>;
  onShowChanges: Mock<() => void>;
}

/** The session state the Usage panel reads. Defaults to a running session with no reading yet. */
export interface RailSession {
  running?: boolean;
  usage?: SessionUsage | null;
  selectedModel?: string | null;
  /** False leaves compacting unavailable, as during a turn. */
  canCompact?: boolean;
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
    openSkills: vi.fn<() => void>(),
    onPinned: vi.fn<() => void>(),
    compact: vi.fn<() => void>(),
    onShowChanges: vi.fn<() => void>(),
  };
  render(
    <RailProvider
      sessionId={SESSION_ID}
      projectKey={PROJECT_KEY}
      directory={DIRECTORY}
      worktree={worktree}
      turnActive={false}
      running={session.running ?? true}
      usage={session.usage ?? null}
      selectedModel={session.selectedModel ?? null}
      compact={session.canCompact === false ? undefined : spies.compact}
      insert={spies.insert}
      attach={spies.attach}
      openProject={spies.openProject}
      openSkills={spies.openSkills}
      onPinned={spies.onPinned}
      onShowChanges={spies.onShowChanges}
    >
      {children}
    </RailProvider>,
  );
  return spies;
}
