import type { ComponentType } from "react";
import { attachedContexts, type ProjectEditorTab, type RailChipId } from "../../../../lib/contextRail";
import type { RailValue } from "./RailContext";
import { ChangesPanel } from "./ChangesPanel";
import { ContextsPanel } from "./ContextsPanel";
import { FeaturePanel } from "./FeaturePanel";
import { GitPanel } from "./GitPanel";
import { LoadoutPanel } from "./LoadoutPanel";
import { MemoryPanel } from "./MemoryPanel";
import { NotesPanel } from "./NotesPanel";
import { PullPanel } from "./PullPanel";
import { ScriptsPanel } from "./ScriptsPanel";
import { ServersPanel } from "./ServersPanel";
import { SyncPanel } from "./SyncPanel";
import { TaskPanel } from "./TaskPanel";
import { UsagePanel } from "./UsagePanel";

/** One rail panel: its heading, body, footer line, and the project tab its link opens. */
export interface PanelSpec {
  title: string;
  /** Called after an action that fills the message box, so a popover can close. */
  Body: ComponentType<{ onDone?: () => void }>;
  footer: (rail: RailValue) => string;
  /** The editor tab "Open in project" shows. Undefined opens the project. */
  tab?: ProjectEditorTab;
}

/** `n` with the singular or plural noun. */
function count(n: number, one: string, many: string): string {
  return `${n} ${n === 1 ? one : many}`;
}

export const PANELS: Record<RailChipId, PanelSpec> = {
  sync: {
    title: "Sync health",
    Body: SyncPanel,
    footer: (rail) =>
      rail.project.checkedAt ? `Checked at ${rail.project.checkedAt.toLocaleTimeString()}` : "Not checked yet",
    tab: "summary",
  },
  usage: {
    title: "Usage",
    Body: UsagePanel,
    footer: (rail) => (rail.running ? "This session" : "The session has ended"),
  },
  feature: {
    title: "Feature",
    Body: FeaturePanel,
    footer: () => "Build plugin",
  },
  task: {
    title: "Task",
    Body: TaskPanel,
    footer: () => "From Linear",
  },
  contexts: {
    title: "Contexts",
    Body: ContextsPanel,
    footer: (rail) => `${rail.project.project ? attachedContexts(rail.project.project).length : 0} attached`,
    tab: "contexts",
  },
  notes: {
    title: "Notes, links and files",
    Body: NotesPanel,
    footer: () => "Edit notes in the project",
  },
  memory: {
    title: "Memory",
    Body: MemoryPanel,
    footer: (rail) =>
      rail.memories.status === "loaded" ? count(Object.keys(rail.memories.value).length, "memory", "memories") : "Memories",
    tab: "memory",
  },
  servers: {
    title: "Dev servers",
    Body: ServersPanel,
    footer: (rail) => (rail.servers.status === "loaded" ? `${rail.servers.value.length} configured` : "Dev servers"),
  },
  scripts: {
    title: "Scripts",
    Body: ScriptsPanel,
    footer: (rail) => (rail.worktree ? "Run in this session's worktree" : "Run in the project folder"),
  },
  git: {
    title: "Git",
    Body: GitPanel,
    footer: (rail) => (rail.worktree ? "This session's worktree" : "Project folder"),
    tab: "activity",
  },
  pulls: {
    title: "Pull request",
    Body: PullPanel,
    footer: (rail) =>
      rail.pulls.refreshedAt === null
        ? "Not checked yet"
        : `Checked at ${new Date(rail.pulls.refreshedAt).toLocaleTimeString()}`,
  },
  changes: {
    title: "Changes",
    Body: ChangesPanel,
    footer: () => "Files this session changed",
  },
  loadout: {
    title: "Agent loadout",
    Body: LoadoutPanel,
    footer: (rail) => {
      const profiles = rail.project.project?.profiles ?? [];
      return profiles.length === 0 ? "From the project" : `From the project and ${count(profiles.length, "profile", "profiles")}`;
    },
    tab: "mcp_servers",
  },
};
