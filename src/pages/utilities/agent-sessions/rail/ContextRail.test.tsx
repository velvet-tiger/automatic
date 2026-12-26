/**
 * The Context Rail's chips: which show, the "more" menu that turns them on
 * and off and holds the ones that do not fit, popovers, pinning, and the
 * Sync health chip that shows only when something is wrong.
 */
import { invokeMock, resetInvokeMock } from "../../../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { clearGitActivityCache } from "../../../workspace/projects/editor/useProjectGitActivity";
import type { SessionUsage } from "../../../../lib/agentSessions";
import ContextRail from "./ContextRail";
import { PinnedPanels } from "./RailPanel";
import { mockRail, PROJECT_KEY, project, PULLS_PLUGINS, renderInRail, sessionPull, storePulls, WORKTREE } from "./railFixtures";
import { setUi2 } from "../../../../lib/ui2";
import { useRail } from "./RailContext";
import { resetInboxStoreForTests } from "../../../../plugins/github-prs/inboxStore";

/**
 * Run `fn` with layout widths stubbed: measured chips, the bare and wide
 * "more" button, and the row. The stubs are removed afterwards.
 */
async function withWidths(
  widths: { chip: number; bare: number; wide: number; row: number },
  fn: () => Promise<void>,
): Promise<void> {
  const offset = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "offsetWidth");
  const client = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
  Object.defineProperty(HTMLElement.prototype, "offsetWidth", {
    configurable: true,
    get(this: HTMLElement) {
      if (this.dataset.measure) return widths.chip;
      if (this.dataset.measureMore === "bare") return widths.bare;
      if (this.dataset.measureMore === "wide") return widths.wide;
      return 0;
    },
  });
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => widths.row });
  try {
    await fn();
  } finally {
    // Put back what the prototype had, or remove the stub so the inherited
    // property shows through again.
    if (offset) Object.defineProperty(HTMLElement.prototype, "offsetWidth", offset);
    else Reflect.deleteProperty(HTMLElement.prototype, "offsetWidth");
    if (client) Object.defineProperty(HTMLElement.prototype, "clientWidth", client);
    else Reflect.deleteProperty(HTMLElement.prototype, "clientWidth");
  }
}

const USAGE: SessionUsage = {
  plan: "Max",
  limits: [{ label: "Weekly", percent: 13, resetsAt: null, windowMinutes: 10080, severity: "normal", model: null }],
  context: { usedTokens: 145_817, maxTokens: 1_000_000, autoCompactAt: 967_000, parts: [] },
};

const calls = (command: string) => invokeMock.mock.calls.filter(([cmd]) => cmd === command);

const chip = (id: string) => document.querySelector<HTMLButtonElement>(`nav [data-chip="${id}"]`);

/** A reply from `agent_session_changes`: two files, read from the session's worktree. */
const changesReply = {
  available: true,
  folder: "/tmp/demo",
  inWorktree: false,
  baseKind: "forkPoint",
  base: "50a2b9ea",
  mainBranch: "main",
  files: [{ path: "src/app.ts", kind: "modified", insertions: 3, deletions: 1, committed: false, beforeSession: false }],
  truncated: false,
  insertions: 3,
  deletions: 1,
};

async function renderRail(...args: Parameters<typeof mockRail>) {
  await mockRail(...args);
  const spies = renderInRail(
    <>
      <ContextRail />
      <PinnedPanels />
    </>,
  );
  await screen.findByRole("navigation", { name: "Project context" });
  await waitFor(() => expect(chip("loadout")).not.toBeNull());
  return spies;
}

beforeEach(() => {
  resetInvokeMock();
  localStorage.clear();
  clearGitActivityCache();
});

afterEach(() => {
  localStorage.clear();
});

describe("ContextRail", () => {
  it("hides Sync health while the project is in step", async () => {
    await renderRail();
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("check_project_drift", { name: PROJECT_KEY }));
    expect(chip("sync")).toBeNull();
    expect(chip("contexts")).not.toBeNull();
  });

  it("shows Sync health when the files drifted", async () => {
    await renderRail({
      check_project_drift: JSON.stringify({
        drifted: true,
        agents: [{ agent_id: "claude", agent_label: "Claude Code", files: [{ path: "CLAUDE.md", reason: "modified" }] }],
      }),
    });
    await waitFor(() => expect(chip("sync")).toHaveTextContent("Out of sync"));
    fireEvent.click(chip("sync")!);
    const panel = screen.getByRole("dialog", { name: "Sync health" });
    expect(panel).toHaveTextContent("Agent files differ from the project");
    expect(panel).toHaveTextContent("CLAUDE.md");
    expect(panel).toHaveTextContent("A sync applies when you resume the session or start a new one.");
  });

  it("hides the Feature chip when the Build plugin is off", async () => {
    await renderRail({ list_app_plugins: [{ id: "build", enabled: false }, { id: "dev-servers", enabled: true }] });
    expect(chip("feature")).toBeNull();
    expect(invokeMock.mock.calls.some(([cmd]) => cmd === "list_features")).toBe(false);
  });

  it("hides the Feature chip when the project does not use the Build tool", async () => {
    await renderRail({ read_project: JSON.stringify(project({ tools: [] })) });
    expect(chip("feature")).toBeNull();
  });

  describe("Pull request chip", () => {
    beforeEach(() => resetInboxStoreForTests());

    async function renderWorktreeRail(worktree: typeof WORKTREE | null, plugins = PULLS_PLUGINS) {
      await mockRail({ list_app_plugins: plugins });
      renderInRail(
        <>
          <ContextRail />
          <PinnedPanels />
        </>,
        worktree,
      );
      await waitFor(() => expect(chip("loadout")).not.toBeNull());
    }

    it("shows the number of the branch's pull request, red when it has conflicts", async () => {
      storePulls(sessionPull({ mergeable: "CONFLICTING" }));
      await renderWorktreeRail(WORKTREE);
      await waitFor(() => expect(chip("pulls")).toHaveTextContent("#7"));
      expect(chip("pulls")).toHaveClass("text-danger");
    });

    it("says No PR when the branch has none", async () => {
      storePulls(sessionPull({ headRef: "session/other" }));
      await renderWorktreeRail(WORKTREE);
      await waitFor(() => expect(chip("pulls")).toHaveTextContent("No PR"));
      expect(chip("pulls")).toHaveClass("text-text-muted");
    });

    it("is hidden for a project-folder session", async () => {
      storePulls(sessionPull());
      await renderWorktreeRail(null);
      expect(chip("pulls")).toBeNull();
    });

    it("is hidden for an agent review worktree", async () => {
      storePulls(sessionPull({ headRef: "review/pr-7" }));
      await renderWorktreeRail({ ...WORKTREE, branch: "review/pr-7" });
      expect(chip("pulls")).toBeNull();
    });

    it("is hidden while the Pull Requests plugin is off", async () => {
      storePulls(sessionPull());
      await renderWorktreeRail(WORKTREE, [{ id: "build", enabled: true }]);
      expect(chip("pulls")).toBeNull();
    });

    it("pins into the sidebar like the other panels", async () => {
      storePulls(sessionPull());
      await renderWorktreeRail(WORKTREE);
      await waitFor(() => expect(chip("pulls")).toHaveTextContent("#7"));
      fireEvent.click(chip("pulls")!);
      fireEvent.click(within(screen.getByRole("dialog", { name: "Pull request" })).getByRole("button", { name: "Pin" }));
      expect(screen.getByRole("region", { name: "Pull request" })).toHaveTextContent("#7 Fix the login drawer");
      expect(JSON.parse(localStorage.getItem("automatic.agentSessions.rail.pinnedPanels")!)).toEqual(["pulls"]);
    });
  });

  it("shows the Scripts chip with its count only while the plugin is on", async () => {
    const list_project_scripts = {
      scripts: [{ origin: "found", id: null, name: "check", command: "make check", detail: null, file: "Makefile", subdirectory: "", folder: "/work/app" }],
      hidden: [],
      problems: [],
    };
    await renderRail({ list_app_plugins: [{ id: "scripts", enabled: true }], list_project_scripts });
    await waitFor(() => expect(chip("scripts")).toHaveTextContent("Scripts1"));
    cleanup();
    await renderRail({ list_app_plugins: [{ id: "scripts", enabled: false }], list_project_scripts });
    expect(chip("scripts")).toBeNull();
  });

  it("shows the Dev servers chip only when servers are configured", async () => {
    await renderRail();
    expect(chip("servers")).toBeNull();
  });

  it("shows the Dev servers chip when a server is configured", async () => {
    await renderRail({
      list_dev_server_statuses: [
        { id: "a", project: "App", name: "Vite", package_manager: "npm", script: "dev", subdirectory: "", running: true },
      ],
    });
    await waitFor(() => expect(chip("servers")).toHaveTextContent("Dev servers1"));
    expect(chip("servers")!.querySelector(".bg-success")).not.toBeNull();
  });

  it("hides the Dev servers chip when the plugin is off, even with servers", async () => {
    await renderRail({
      list_app_plugins: [{ id: "build", enabled: true }, { id: "dev-servers", enabled: false }],
      list_dev_server_statuses: [
        { id: "a", project: "App", name: "Vite", package_manager: "npm", script: "dev", subdirectory: "", running: true },
      ],
    });
    expect(chip("servers")).toBeNull();
    expect(calls("list_dev_server_statuses")).toEqual([]);
  });

  it("keeps the project on screen when a later read fails", async () => {
    let fail = false;
    await renderRail({
      read_project: () => (fail ? Promise.reject("registry locked") : JSON.stringify(project())),
    });
    fail = true;
    fireEvent.click(chip("memory")!);
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not refresh the project");
    expect(chip("contexts")).not.toBeNull();
    expect(screen.queryByText(/Could not read the project/)).toBeNull();
  });

  it("shows the Dev servers chip with a red dot when a server failed", async () => {
    await renderRail({
      list_dev_server_statuses: [
        { id: "a", project: "App", name: "Vite", package_manager: "npm", script: "dev", subdirectory: "", running: true },
        { id: "b", project: "App", name: "Web", package_manager: "npm", script: "dev", subdirectory: "", running: false, exit_code: 1 },
      ],
    });
    await waitFor(() => expect(chip("servers")).toHaveTextContent("Dev servers1/2"));
    expect(chip("servers")!.querySelector(".bg-danger")).not.toBeNull();
  });

  it("keeps the Dev servers chip and shows the error when reading them fails", async () => {
    await renderRail({ list_dev_server_statuses: () => Promise.reject("registry unreadable") });
    await waitFor(() => expect(chip("servers")).not.toBeNull());
    fireEvent.click(chip("servers")!);
    expect(screen.getByRole("dialog", { name: "Dev servers" })).toHaveTextContent(
      "Could not read the dev servers: registry unreadable",
    );
  });

  it("counts only the contexts agents can read", async () => {
    await renderRail({ read_project: JSON.stringify(project({ contexts: ["a", "b"], pending_contexts: ["b"] })) });
    await waitFor(() => expect(chip("contexts")).toHaveTextContent("Contexts1"));
  });

  it("syncs from Sync health and says when the session picks it up", async () => {
    let drifted = true;
    await renderRail({
      check_project_drift: () =>
        JSON.stringify({
          drifted,
          agents: drifted ? [{ agent_id: "claude", agent_label: "Claude Code", files: [{ path: "CLAUDE.md", reason: "modified" }] }] : [],
        }),
      sync_project: () => {
        drifted = false;
        return "ok";
      },
    });
    await waitFor(() => expect(chip("sync")).not.toBeNull());
    fireEvent.click(chip("sync")!);
    fireEvent.click(screen.getByRole("button", { name: "Sync now" }));
    expect(await screen.findByRole("status")).toHaveTextContent(
      "Synced. Resume the session or start a new one to use it.",
    );
    // The running session still has its old config, so the chip stays and says so.
    await waitFor(() => expect(chip("sync")).toHaveTextContent("Restart to apply"));
    fireEvent.click(chip("sync")!);
    expect(screen.getByRole("dialog", { name: "Sync health" })).toHaveTextContent(
      "This session still uses the config it started with.",
    );
  });

  it("reads a pinned panel back from storage", async () => {
    localStorage.setItem("automatic.agentSessions.rail.pinnedPanels", JSON.stringify(["memory"]));
    await renderRail();
    expect(screen.getByRole("region", { name: "Memory" })).toBeInTheDocument();
  });

  it("reads the project again when a popover opens", async () => {
    await renderRail();
    await waitFor(() => expect(calls("get_project_memories")).toHaveLength(1));
    fireEvent.click(chip("memory")!);
    await waitFor(() => expect(calls("get_project_memories")).toHaveLength(2));
  });

  it("turns a chip off from the more menu and remembers it", async () => {
    await renderRail();
    fireEvent.click(screen.getByRole("button", { name: "Rail chips" }));
    const menu = screen.getByRole("dialog", { name: "Rail chips" });
    const memory = within(menu).getByRole("checkbox", { name: "Memory" });
    expect(within(menu).getByRole("checkbox", { name: /Sync health/ })).toBeDisabled();

    fireEvent.click(memory);
    expect(chip("memory")).toBeNull();
    expect(JSON.parse(localStorage.getItem("automatic.agentSessions.rail.hiddenChips")!)).toEqual(["memory"]);

    fireEvent.click(memory);
    expect(chip("memory")).not.toBeNull();
  });

  it("hides chip labels by default and shows them from the more menu", async () => {
    await renderRail();
    const memory = chip("memory")!;
    // The label stays as screen-reader text and a tooltip, so the chip keeps its name.
    expect(within(memory).getByText("Memory")).toHaveClass("sr-only");
    expect(memory).toHaveAttribute("title", "Memory");
    expect(chip("loadout")).toHaveAccessibleName("Loadout");

    fireEvent.click(screen.getByRole("button", { name: "Rail chips" }));
    const labels = within(screen.getByRole("dialog", { name: "Rail chips" })).getByRole("checkbox", { name: "Show labels" });
    expect(labels).not.toBeChecked();
    fireEvent.click(labels);

    expect(within(chip("memory")!).getByText("Memory")).not.toHaveClass("sr-only");
    expect(chip("memory")).not.toHaveAttribute("title");
    expect(localStorage.getItem("automatic.agentSessions.rail.showLabels")).toBe("true");
  });

  it("shows chip labels when the user turned them on before", async () => {
    localStorage.setItem("automatic.agentSessions.rail.showLabels", "true");
    await renderRail();
    expect(within(chip("contexts")!).getByText("Contexts")).not.toHaveClass("sr-only");
  });

  it("moves chips that do not fit into the more menu", async () => {
    // Chips are 100px, the "⋯ N more" button 40px, in a 260px row:
    // two chips fit (40 + 2 × 104 = 248).
    localStorage.setItem("automatic.agentSessions.rail.hiddenChips", JSON.stringify(["usage"]));
    await withWidths({ chip: 100, bare: 20, wide: 40, row: 260 }, async () => {
      await mockRail({ read_project: JSON.stringify(project({ tools: [] })) });
      renderInRail(<ContextRail />);
      await waitFor(() => expect(screen.getByRole("button", { name: /more chips/ })).toBeInTheDocument());
      const shown = Array.from(document.querySelectorAll("nav [data-chip]")).map((el) => el.getAttribute("data-chip"));
      expect(shown).toEqual(["contexts", "notes"]);
      const more = screen.getByRole("button", { name: /more chips/ });
      expect(more).toHaveTextContent("⋯ 4 more");

      fireEvent.click(more);
      const hidden = within(screen.getByRole("list", { name: "Hidden for space" }));
      fireEvent.click(hidden.getByRole("button", { name: "Open Agent loadout" }));
      expect(screen.getByRole("dialog", { name: "Agent loadout" })).toBeInTheDocument();
    });
  });

  it("shows every chip when they fit beside the bare more button", async () => {
    // Two chips: 20 + 2 × 104 = 228 fits in 240, though 40 + 208 = 248 would not.
    localStorage.setItem(
      "automatic.agentSessions.rail.hiddenChips",
      JSON.stringify(["usage", "memory", "git", "changes", "loadout"]),
    );
    await withWidths({ chip: 100, bare: 20, wide: 40, row: 240 }, async () => {
      await mockRail({ read_project: JSON.stringify(project({ tools: [] })) });
      renderInRail(<ContextRail />);
      await waitFor(() => expect(chip("notes")).not.toBeNull());
      expect(chip("contexts")).not.toBeNull();
      // The saved choice is read back: turned-off chips stay off.
      expect(chip("memory")).toBeNull();
      expect(screen.getByRole("button", { name: "Rail chips" })).toHaveTextContent("⋯");
    });
  });

  it("pins a panel into the sidebar and remembers it", async () => {
    const spies = await renderRail();
    fireEvent.click(chip("loadout")!);
    fireEvent.click(within(screen.getByRole("dialog", { name: "Agent loadout" })).getByRole("button", { name: "Pin" }));
    expect(spies.onPinned).toHaveBeenCalled();
    expect(screen.queryByRole("dialog", { name: "Agent loadout" })).toBeNull();
    expect(screen.getByRole("region", { name: "Agent loadout" })).toBeInTheDocument();
    expect(JSON.parse(localStorage.getItem("automatic.agentSessions.rail.pinnedPanels")!)).toEqual(["loadout"]);

    fireEvent.click(screen.getByRole("button", { name: "Unpin Agent loadout" }));
    expect(screen.queryByRole("region", { name: "Agent loadout" })).toBeNull();
  });

  it("shows how full the context is on the Usage chip", async () => {
    await mockRail();
    renderInRail(<ContextRail />, null, { usage: USAGE });
    await waitFor(() => expect(chip("usage")).toHaveTextContent("Usage15%"));
  });

  it("colours the Usage chip when the context is nearly full", async () => {
    await mockRail();
    const full = { ...USAGE, context: { ...USAGE.context!, usedTokens: 950_000 } };
    renderInRail(<ContextRail />, null, { usage: full });
    await waitFor(() => expect(chip("usage")).toHaveClass("text-danger"));
  });

  it("shows no percent on the Usage chip once the session ends", async () => {
    await mockRail();
    renderInRail(<ContextRail />, null, { usage: USAGE, running: false });
    await waitFor(() => expect(chip("usage")).toHaveTextContent(/^Usage$/));
  });

  it("compacts from the Usage popover and closes it", async () => {
    await mockRail();
    const spies = renderInRail(<ContextRail />, null, { usage: USAGE });
    await waitFor(() => expect(chip("usage")).not.toBeNull());
    fireEvent.click(chip("usage")!);
    const panel = screen.getByRole("dialog", { name: "Usage" });
    expect(panel).toHaveTextContent("Max plan");
    expect(panel).toHaveTextContent("145,817 of 1,000,000 tokens");
    fireEvent.click(within(panel).getByRole("button", { name: "Compact now" }));
    expect(spies.compact).toHaveBeenCalledOnce();
    expect(screen.queryByRole("dialog", { name: "Usage" })).toBeNull();
  });

  it("pins Usage into the sidebar", async () => {
    await mockRail();
    renderInRail(
      <>
        <ContextRail />
        <PinnedPanels />
      </>,
      null,
      { usage: USAGE },
    );
    await waitFor(() => expect(chip("usage")).not.toBeNull());
    fireEvent.click(chip("usage")!);
    fireEvent.click(within(screen.getByRole("dialog", { name: "Usage" })).getByRole("button", { name: "Pin" }));
    expect(screen.getByRole("region", { name: "Usage" })).toHaveTextContent("Max plan");
    expect(JSON.parse(localStorage.getItem("automatic.agentSessions.rail.pinnedPanels")!)).toEqual(["usage"]);
  });

  it("shows Changes in the rail and pins it into the sidebar only when asked", async () => {
    await mockRail({ agent_session_changes: changesReply });
    const spies = renderInRail(
      <>
        <ContextRail />
        <PinnedPanels />
      </>,
    );
    await waitFor(() => expect(chip("changes")).not.toBeNull());
    expect(screen.queryByRole("region", { name: "Changes" })).toBeNull();

    fireEvent.click(chip("changes")!);
    const dialog = screen.getByRole("dialog", { name: "Changes" });
    expect(await within(dialog).findByText("Since the branch left main (50a2b9ea)")).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole("button", { name: "Pin" }));

    expect(spies.onPinned).toHaveBeenCalled();
    const pinned = screen.getByRole("region", { name: "Changes" });
    expect(await within(pinned).findByText("Since the branch left main (50a2b9ea)")).toBeInTheDocument();
    expect(pinned).toHaveTextContent("src/app.ts");
    expect(JSON.parse(localStorage.getItem("automatic.agentSessions.rail.pinnedPanels")!)).toEqual(["changes"]);
  });

  it("opens the project at the panel's tab", async () => {
    const spies = await renderRail();
    fireEvent.click(chip("contexts")!);
    fireEvent.click(screen.getByRole("button", { name: "Open in project" }));
    expect(spies.openProject).toHaveBeenCalledWith("contexts");
  });

  it("says when the project cannot be read", async () => {
    await mockRail({ read_project: () => Promise.reject("no such project") });
    renderInRail(<ContextRail />);
    expect(await screen.findByText(/Could not read the project: no such project/)).toBeInTheDocument();
  });
});

describe("ContextRail in UI 2.0", () => {
  /**
   * Run `fn` with the rail sharing its row: a rail `rail` wide holds the chip
   * box and the "more" button, whose width follows its text, in a row `row` wide.
   */
  async function withSharedRow(
    widths: { chip: number; bare: number; wide: number; rail: number; row: number },
    fn: () => Promise<void>,
  ): Promise<void> {
    const moreWidth = (text: string | null) => (text === "⋯" ? widths.bare : widths.wide);
    const offset = vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockImplementation(function (this: HTMLElement) {
      if (this.dataset.measure) return widths.chip;
      if (this.dataset.measureMore) return moreWidth(this.textContent);
      return this.tagName === "BUTTON" && this.parentElement?.tagName === "NAV" ? moreWidth(this.textContent) : 0;
    });
    const client = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(function (this: HTMLElement) {
      if (this.dataset.railRow !== undefined) return widths.row;
      if (this.parentElement?.tagName !== "NAV") return widths.rail;
      const more = this.parentElement.querySelector(":scope > button");
      return Math.max(0, widths.rail - 4 - moreWidth(more?.textContent ?? null));
    });
    try {
      await fn();
    } finally {
      offset.mockRestore();
      client.mockRestore();
    }
  }

  function Notify() {
    const rail = useRail();
    return <button onClick={() => rail.notify("Attached to the next message")}>notify</button>;
  }

  const renderShared = () =>
    renderInRail(
      <div data-rail-row data-testid="row">
        <ContextRail />
        <Notify />
      </div>,
    );

  const drifted = (reason: string) => ({
    check_project_drift: JSON.stringify({
      drifted: true,
      agents: [{ agent_id: "claude", agent_label: "Claude Code", files: [{ path: "CLAUDE.md", reason }] }],
    }),
  });

  beforeEach(() => setUi2(true));
  afterEach(() => act(() => setUi2(false)));

  it("settles on the menu button when the chips have no room at all", async () => {
    // The box is 20px beside the bare button and 0px beside the wide one, so a
    // count from the box alone would swap between the two on every render.
    await withSharedRow({ chip: 100, bare: 20, wide: 40, rail: 44, row: 400 }, async () => {
      await mockRail();
      renderShared();
      const more = await screen.findByRole("button", { name: /more chips/ });
      await waitFor(() => expect(calls("read_project").length).toBeGreaterThan(0));
      expect(document.querySelectorAll("nav [data-chip]")).toHaveLength(0);
      expect(more).toHaveTextContent(/^⋯ \d+ more$/);
    });
  });

  it("keeps a panel opened near the right edge inside the row", async () => {
    await withSharedRow({ chip: 40, bare: 20, wide: 40, rail: 600, row: 700 }, async () => {
      await mockRail();
      renderShared();
      await waitFor(() => expect(chip("loadout")).not.toBeNull());
      vi.spyOn(chip("loadout")!, "getBoundingClientRect").mockReturnValue(new DOMRect(640, 0, 40, 24));
      fireEvent.click(chip("loadout")!);
      const left = parseFloat(screen.getByRole("dialog", { name: "Agent loadout" }).style.left);
      expect(left).toBe(700 - 340 - 8);
    });
  });

  it("says on the menu button that a chip hidden for space needs attention", async () => {
    await withSharedRow({ chip: 100, bare: 20, wide: 40, rail: 44, row: 400 }, async () => {
      await mockRail(drifted("modified"));
      renderShared();
      const more = await screen.findByRole("button", { name: /^\d+ more chips, one needs attention$/ });
      expect(more).toHaveClass("text-warning");
    });
  });

  it("names the worst of the hidden chips", async () => {
    await withSharedRow({ chip: 100, bare: 20, wide: 40, rail: 44, row: 400 }, async () => {
      await mockRail({ ...drifted("modified"), list_dev_server_statuses: () => { throw new Error("no tmux"); } });
      renderShared();
      const more = await screen.findByRole("button", { name: /^\d+ more chips, one has a problem$/ });
      expect(more).toHaveClass("text-danger");
    });
  });

  it("counts a hidden dev server that failed as a problem", async () => {
    await withSharedRow({ chip: 100, bare: 20, wide: 40, rail: 44, row: 400 }, async () => {
      await mockRail({
        list_dev_server_statuses: [
          { id: "b", project: "App", name: "Web", package_manager: "npm", script: "dev", subdirectory: "", running: false, exit_code: 1 },
        ],
      });
      renderShared();
      expect(await screen.findByRole("button", { name: /^\d+ more chips, one has a problem$/ })).toHaveClass("text-danger");
    });
  });

  it("leaves the menu button plain while no hidden chip needs the user", async () => {
    await withSharedRow({ chip: 100, bare: 20, wide: 40, rail: 44, row: 400 }, async () => {
      await mockRail();
      renderShared();
      const more = await screen.findByRole("button", { name: /^\d+ more chips$/ });
      expect(more).not.toHaveClass("text-warning");
      expect(more).not.toHaveClass("text-danger");
    });
  });

  it("shows a notice without taking space from the chips", async () => {
    await mockRail();
    renderShared();
    await waitFor(() => expect(chip("loadout")).not.toBeNull());
    fireEvent.click(screen.getByRole("button", { name: "notify" }));
    const notice = screen.getByRole("status");
    expect(notice).toHaveTextContent("Attached to the next message");
    expect(screen.getByRole("navigation", { name: "Project context" })).not.toContainElement(notice);
  });
});
