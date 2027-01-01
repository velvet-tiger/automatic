import type { ReactNode } from "react";
import {
  AlertTriangle,
  BookMarked,
  Brain,
  FileDiff,
  Gauge,
  GitBranch,
  GitPullRequest,
  ListChecks,
  NotebookPen,
  RotateCw,
  Settings2,
  SquareTerminal,
} from "lucide-react";
import {
  attachedContexts,
  attentionNotices,
  featureStateLabel,
  RAIL_CHIPS,
  serversDot,
  type RailChipId,
} from "../../../../lib/contextRail";
import { contextPercent, severityOf } from "../../../../lib/agentSessions";
import { StatusIcon } from "../../../../plugins/tasks/parts";
import { isPullWorkBranch, pullAttention } from "../../../../plugins/github-prs/logic";
import type { RailValue } from "./RailContext";
import { Dot } from "./ui";

/**
 * The chips this session can show now, in rail order, before the user's
 * own choices. Sync health shows only when something needs the user, or
 * after a sync the running session has not picked up yet. The
 * feature chip needs the Build plugin. The task chip needs the Tasks plugin,
 * and a link or a project with a task tracker. The dev servers chip needs the
 * plugin and at least one configured server, and stays while a read of
 * them fails, so the failure shows. The scripts chip needs its plugin. The pull request chip needs the
 * Pull Requests plugin and a session worktree, since a pull request is
 * matched by the worktree's branch. An agent review or fix worktree has
 * none: it works on a pull request, and the Pull Requests page links it.
 * An orchestrator run has no Changes chip.
 */
export function availableChips(rail: RailValue): RailChipId[] {
  return RAIL_CHIPS.map((c) => c.id).filter((id) => {
    switch (id) {
      case "sync":
        return attentionNotices(rail.project.notices).length > 0 || rail.syncPending;
      case "feature":
        return rail.buildOn;
      case "task": {
        const { status } = rail.task.project.tracker;
        return rail.tasksOn && (rail.task.link !== null || status === "chosen" || status === "failed");
      }
      case "servers":
        return (
          rail.serversOn &&
          (rail.servers.status === "failed" || (rail.servers.status === "loaded" && rail.servers.value.length > 0))
        );
      case "scripts":
        return rail.scriptsOn;
      case "pulls":
        return rail.pullsOn && rail.worktree !== null && !isPullWorkBranch(rail.worktree.branch);
      case "changes":
        return rail.changesOn;
      default:
        return true;
    }
  });
}

/** The chip's tone: warning and danger colour the whole chip. */
export function chipTone(id: RailChipId, rail: RailValue): "plain" | "warn" | "bad" | "strong" {
  if (id === "sync") {
    const items = attentionNotices(rail.project.notices);
    if (items.length === 0) return "plain";
    return items.some((n) => n.severity === "problem") ? "bad" : "warn";
  }
  if (id === "usage") {
    const percent = usageContextPercent(rail);
    const severity = percent === null ? "normal" : severityOf(percent);
    return severity === "danger" ? "bad" : severity === "warning" ? "warn" : "plain";
  }
  if (id === "feature" && rail.feature) return "strong";
  if (id === "task" && rail.task.link !== null) return "strong";
  if (id === "pulls") {
    const attention = rail.pulls.list.map(pullAttention);
    if (attention.includes("bad")) return "bad";
    if (attention.includes("warn")) return "warn";
    return rail.pulls.list.length > 0 ? "strong" : "plain";
  }
  if (id === "servers" && rail.servers.status !== "loading" && rail.servers.error !== null) return "bad";
  if (id === "scripts" && rail.scripts.status !== "loading" && rail.scripts.error !== null) return "bad";
  return "plain";
}

/** How full the session's context is, 0 to 100, or null when the session has no current reading. */
function usageContextPercent(rail: RailValue): number | null {
  return rail.running && rail.usage?.context ? contextPercent(rail.usage.context) : null;
}

function Count({ children }: { children: ReactNode }) {
  return <span className="text-[11px] text-text-muted tabular-nums">{children}</span>;
}

/**
 * A chip's label. When labels are off it stays as screen-reader text, so
 * the chip keeps its name.
 */
function Label({ show, children }: { show: boolean; children: ReactNode }) {
  return show ? <>{children}</> : <span className="sr-only">{children}</span>;
}

/**
 * The inside of a chip: an icon, a short label and, where useful, a count.
 * `showLabel` off shows the icon and count only. Git, Feature and Sync
 * health always show their text, because it is the value, not a label, as
 * do the key of a linked task and the number of a single pull request.
 */
export function ChipContent({ id, rail, showLabel = true }: { id: RailChipId; rail: RailValue; showLabel?: boolean }) {
  switch (id) {
    case "sync": {
      const items = attentionNotices(rail.project.notices);
      if (items.length === 0) {
        return (
          <>
            <RotateCw size={12} aria-hidden="true" />
            Restart to apply
          </>
        );
      }
      const drift = items.some((n) => n.source.kind === "drift");
      return (
        <>
          <AlertTriangle size={12} aria-hidden="true" />
          {drift ? "Out of sync" : "Needs attention"}
          {items.length > 1 && <Count>{items.length}</Count>}
        </>
      );
    }
    case "usage": {
      const percent = usageContextPercent(rail);
      return (
        <>
          <Gauge size={12} aria-hidden="true" />
          <Label show={showLabel}>Usage</Label>
          {percent !== null && <Count>{Math.round(percent)}%</Count>}
        </>
      );
    }
    case "feature":
      return rail.feature ? (
        <>
          <span className="max-w-[160px] truncate">{rail.feature.title}</span>
          <span className="text-[11px] text-brand">{featureStateLabel(rail.feature.state)}</span>
        </>
      ) : (
        <>Feature</>
      );
    case "task": {
      const { link, read } = rail.task;
      if (link === null) {
        return (
          <>
            <ListChecks size={12} aria-hidden="true" />
            <Label show={showLabel}>No task</Label>
          </>
        );
      }
      // Only a read that worked says what the status is now.
      const status = read?.error === null ? (read.detail?.task.status ?? null) : null;
      return (
        <>
          {status === null ? <ListChecks size={12} aria-hidden="true" /> : <StatusIcon status={status} />}
          <Label show={false}>Task </Label>
          {link.key}
          {status !== null && <span className="max-w-[120px] truncate text-[11px] text-text-muted">{status.name}</span>}
        </>
      );
    }
    case "contexts": {
      const n = rail.project.project ? attachedContexts(rail.project.project).length : 0;
      return (
        <>
          <BookMarked size={12} aria-hidden="true" />
          <Label show={showLabel}>Contexts</Label>
          {n > 0 && <Count>{n}</Count>}
        </>
      );
    }
    case "notes": {
      const n = rail.docs.status === "loaded" ? Object.keys(rail.docs.value).length : 0;
      return (
        <>
          <NotebookPen size={12} aria-hidden="true" />
          <Label show={showLabel}>Notes</Label>
          {n > 0 && <Count>{n}</Count>}
        </>
      );
    }
    case "memory": {
      const n = rail.memories.status === "loaded" ? Object.keys(rail.memories.value).length : 0;
      return (
        <>
          <Brain size={12} aria-hidden="true" />
          <Label show={showLabel}>Memory</Label>
          {n > 0 && <Count>{n}</Count>}
        </>
      );
    }
    case "servers": {
      const list = rail.servers.status === "loaded" ? rail.servers.value : [];
      const failedRead = rail.servers.status !== "loading" && rail.servers.error !== null;
      const dot = failedRead ? "failed" : serversDot(list);
      const running = list.filter((s) => s.running).length;
      return (
        <>
          <Dot tone={dot === "failed" ? "bad" : dot === "running" ? "good" : "idle"} />
          <Label show={showLabel}>Dev servers</Label>
          {list.length > 0 && <Count>{running === list.length ? list.length : `${running}/${list.length}`}</Count>}
        </>
      );
    }
    case "scripts": {
      const n = rail.scripts.status === "loaded" ? rail.scripts.value.scripts.length : 0;
      return (
        <>
          <SquareTerminal size={12} aria-hidden="true" />
          <Label show={showLabel}>Scripts</Label>
          {n > 0 && <Count>{n}</Count>}
        </>
      );
    }
    case "git": {
      const repo = rail.git.status === "loaded" ? rail.git.activity.repo : null;
      const branch = repo?.branch ?? rail.worktree?.branch ?? (rail.repositories.length > 0 ? `${rail.repositories.length} repositories` : "Git");
      return (
        <>
          <GitBranch size={12} aria-hidden="true" />
          <span className="max-w-[180px] truncate font-mono text-[11px]">{branch}</span>
          {repo && repo.uncommitted_files > 0 && <Count>+{repo.uncommitted_files}</Count>}
        </>
      );
    }
    case "pulls": {
      const list = rail.pulls.list;
      return (
        <>
          <GitPullRequest size={12} aria-hidden="true" />
          {list.length === 1 ? (
            <>
              <Label show={false}>Pull request </Label>#{list[0]!.number}
            </>
          ) : (
            <Label show={showLabel}>{list.length === 0 ? "No PR" : "Pull requests"}</Label>
          )}
          {list.length > 1 && <Count>{list.length}</Count>}
        </>
      );
    }
    case "changes":
      return (
        <>
          <FileDiff size={12} aria-hidden="true" />
          <Label show={showLabel}>Changes</Label>
        </>
      );
    case "loadout":
      return (
        <>
          <Settings2 size={12} aria-hidden="true" />
          <Label show={showLabel}>Loadout</Label>
        </>
      );
  }
}
