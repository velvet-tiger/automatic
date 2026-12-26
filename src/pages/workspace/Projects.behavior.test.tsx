/**
 * Characterization tests for Projects.tsx — pin the current list/editor
 * behavior that the Phase 2D carve-out must preserve.
 *
 * Each test mocks ONLY the commands needed for the behavior it exercises.
 * Unmocked commands resolve to `undefined` (see tauriMock.ts).
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import { mockInvoke, resetInvokeMock, invokeMock, type InvokeArgs } from "../../test/tauriMock";
import { renderProjects } from "../../test/renderProjects";
import Projects, { addProjectsToGroup } from "./Projects";
import { ask } from "@tauri-apps/plugin-dialog";
import { render, screen, waitFor, act, fireEvent, within } from "@testing-library/react";
import type React from "react";
import { useLayoutEffect, useState } from "react";
import { ProjectEditor } from "./projects/editor/ProjectEditor";
import { AgentSessionsProvider } from "../utilities/agent-sessions/AgentSessionsProvider";
import userEvent from "@testing-library/user-event";
import { clearDriftSweepCache } from "./projects/useDriftSweep";
import { DRIFT_SWEEP_INTERVAL_MS } from "./projects/driftSweep";
import { SELECTED_PROJECT_STORAGE_KEY } from "../../lib/projectStorageMigration";

// Minimal Project shape (only fields the overview/editor read at render time)
function emptyProject(name: string) {
  return {
    name,
    description: "",
    directory: "/tmp/" + name,
    skills: [],
    mcp_servers: [],
    disabled_mcp_servers: [],
    providers: [],
    agents: ["claude"],
    created_at: "2025-01-01T00:00:00Z",
    updated_at: "2025-01-01T00:00:00Z",
    file_rules: {},
    instruction_mode: "per-agent",
    custom_rules: [],
    tools: [],
    custom_agents: [],
    user_agents: [],
    custom_commands: [],
    user_commands: [],
    hooks: [],
    profiles: [],
    profile_contributions: {},
    group_profile_contributions: {},
    custom_skills: [],
    mode: "normal",
    directory_missing: false,
  };
}

/** A `get_project_summaries` row whose local_key is `key-<name>`. */
function summary(name: string) {
  return { name, local_key: `key-${name}`, id: `id-${name}`, directory: "/tmp/" + name };
}

/** Commands take a local_key; map it back to the display name for fixtures. */
function nameFromIdentifier(identifier: string | undefined): string {
  if (!identifier) return "x";
  return identifier.startsWith("key-") ? identifier.slice(4) : identifier;
}

function baselineRoutes(overrides: Record<string, unknown> = {}) {
  return {
    // List + details
    get_project_summaries: [],
    read_project: (args: any) =>
      JSON.stringify({ ...emptyProject(nameFromIdentifier(args?.name)), local_key: args?.name ?? "x" }),
    // Per-project drift + problems
    check_project_drift: JSON.stringify({ drifted: false, files: [] }),
    check_project_problems: JSON.stringify({ problems: [] }),
    // Settings / agents / inventory
    read_settings: { default_agents: [], default_agent_options: {} },
    list_agents: [],
    get_skills: [],
    list_mcp_server_configs: [],
    get_subagents: [],
    get_user_commands: [],
    get_hooks: [],
    get_instructions: [],
    get_rules: [],
    get_templates: [],
    list_groups: [],
    groups_for_project: [],
    list_tools_with_detection: [],
    agent_features_enabled: false,
    check_installed_editors: [],
    get_plugin_locked_resources: { skills: [], rules: [] },
    get_project_profiles: [],
    get_projects_referencing_profile: [],
    get_groups_referencing_profile: [],
    // Profile (no auth)
    read_profile: null,
    // Editor secondary loads (defaults: empty)
    get_project_memories: {},
    get_project_docs: "{}",
    get_project_activity: JSON.stringify([]),
    get_project_activity_paged: JSON.stringify([]),
    get_project_activity_count: 0,
    get_project_file_info: JSON.stringify([]),
    autodetect_project_dependencies: (args: any) =>
      JSON.stringify(emptyProject(nameFromIdentifier(args?.name))),
    evaluate_project_recommendations: [],
    list_recommendations_by_source: [],
    get_ai_recommendations_timestamp: null,
    // Mutations
    delete_project: undefined,
    save_project: undefined,
    sync_project: undefined,
    ...overrides,
  };
}

describe("Projects — characterization", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
    clearDriftSweepCache();
  });

  it("B1: list renders project names from get_project_summaries", async () => {
    mockInvoke(baselineRoutes({ get_project_summaries: [summary("alpha"), summary("beta")] }));
    renderProjects();
    expect(await screen.findByText("alpha")).toBeInTheDocument();
    expect(await screen.findByText("beta")).toBeInTheDocument();
  });

  it("B2: clicking a project card opens the editor (calls read_project and shows project title h1)", async () => {
    mockInvoke(baselineRoutes({ get_project_summaries: [summary("alpha")] }));
    renderProjects();
    const card = await screen.findByRole("button", { name: /alpha/i });
    await userEvent.click(card);
    // Editor title (h1 with project name) appears
    await waitFor(() => {
      expect(
        screen.getByRole("heading", { level: 1, name: "alpha" }),
      ).toBeInTheDocument();
    });
    // read_project was invoked with alpha's local_key, not its name
    const calls = invokeMock.mock.calls.map((c) => [c[0], c[1]]);
    expect(calls.some(([cmd, args]) => cmd === "read_project" && (args as any)?.name === "key-alpha")).toBe(true);
  });

  it("B2a: the Open in menu lists only installed editors, with their icons", async () => {
    mockInvoke(baselineRoutes({
      get_project_summaries: [summary("alpha")],
      check_installed_editors: [
        { id: "vscode", label: "VS Code", installed: true },
        { id: "zed", label: "Zed", installed: false },
      ],
      get_editor_icon: (args: InvokeArgs) =>
        args?.editorId === "vscode" ? "data:image/png;base64,AAAA" : Promise.reject("no icon"),
    }));
    renderProjects();
    await userEvent.click(await screen.findByRole("button", { name: /alpha/i }));

    await userEvent.click(await screen.findByRole("button", { name: "Open in editor" }));

    const vscode = await screen.findByRole("button", { name: /VS Code/ });
    expect(screen.queryByRole("button", { name: /Zed/ })).toBeNull();
    await waitFor(() => expect(vscode.querySelector("img")?.getAttribute("src")).toBe("data:image/png;base64,AAAA"));
    expect(screen.getByRole("button", { name: /Copy path/ })).toBeInTheDocument();
  });

  it("B3: a reset (View All or the Workspace pill) returns to the list and forgets the project", async () => {
    mockInvoke(baselineRoutes({ get_project_summaries: [summary("alpha")] }));
    const { rerender } = renderProjects({ resetKey: 0 });
    const card = await screen.findByRole("button", { name: /alpha/i });
    await userEvent.click(card);
    await screen.findByRole("heading", { level: 1, name: "alpha" });
    expect(screen.queryByTitle("Back to all projects")).toBeNull();
    await waitFor(() => expect(localStorage.getItem(SELECTED_PROJECT_STORAGE_KEY)).toBe("key-alpha"));
    rerender(<Projects resetKey={1} />);
    await waitFor(() => {
      // Editor title gone; "Add Project" button (overview-only) is back
      expect(screen.queryByRole("heading", { level: 1, name: "alpha" })).toBeNull();
      expect(screen.getByRole("button", { name: /Add Project/i })).toBeInTheDocument();
    });
    expect(localStorage.getItem(SELECTED_PROJECT_STORAGE_KEY)).toBeNull();
  });

  it("B4: clicking Add Project opens the wizard at step 1", async () => {
    mockInvoke(baselineRoutes({ get_project_summaries: [] }));
    renderProjects();
    // Empty-state CTA labelled "Create Project"
    const cta = await screen.findByRole("button", { name: /Create Project/i });
    await userEvent.click(cta);
    expect(
      await screen.findByRole("heading", { name: /Where is this project\?/i }),
    ).toBeInTheDocument();
  });

  it("B5: create-project window event triggers the wizard", async () => {
    mockInvoke(baselineRoutes({ get_project_summaries: [summary("alpha")] }));
    renderProjects();
    await screen.findByText("alpha");
    await act(async () => {
      window.dispatchEvent(new CustomEvent("create-project"));
    });
    expect(
      await screen.findByRole("heading", { name: /Where is this project\?/i }),
    ).toBeInTheDocument();
  });

  it("B6: project-removed event clears the selection when the open project is removed", async () => {
    mockInvoke(baselineRoutes({ get_project_summaries: [summary("alpha")] }));
    renderProjects();
    const card = await screen.findByRole("button", { name: /alpha/i });
    await userEvent.click(card);
    await screen.findByRole("heading", { level: 1, name: "alpha" });
    await act(async () => {
      window.dispatchEvent(
        new CustomEvent("project-removed", { detail: { name: "alpha", local_key: "key-alpha" } }),
      );
    });
    await waitFor(() => {
      expect(screen.queryByRole("heading", { level: 1, name: "alpha" })).toBeNull();
    });
  });

  it("B7: delete (handleRemove) calls delete_project and clears selection", async () => {
    let deleteCalled = false;
    let projectsList = [summary("alpha")];
    mockInvoke(
      baselineRoutes({
        get_project_summaries: () => [...projectsList],
        delete_project: (args: any) => {
          if ((args as any)?.name === "key-alpha") {
            projectsList = [];
            deleteCalled = true;
          }
          return undefined;
        },
      }),
    );
    renderProjects();
    const card = await screen.findByRole("button", { name: /alpha/i });
    await userEvent.click(card);
    await screen.findByRole("heading", { level: 1, name: "alpha" });
    // The header has a "Remove project" button (aria-label="Remove project")
    const removeBtn = screen.getByRole("button", { name: /Remove project/i });
    await userEvent.click(removeBtn);
    await waitFor(() => {
      expect(deleteCalled).toBe(true);
    });
    // Selection cleared → list visible
    await waitFor(() => {
      expect(screen.queryByRole("heading", { level: 1, name: "alpha" })).toBeNull();
    });
  });

  it("B8: two projects with one name show a folder hint; a unique name shows as before", async () => {
    mockInvoke(
      baselineRoutes({
        get_project_summaries: [
          { name: "website", local_key: "key-w1", id: "id-w1", directory: "/work/consultmed/website" },
          { name: "website", local_key: "key-w2", id: "id-w2", directory: "/work/_active/website" },
          summary("alpha"),
        ],
      }),
    );
    renderProjects();
    expect(await screen.findByText("· consultmed/website")).toBeInTheDocument();
    expect(screen.getByText("· _active/website")).toBeInTheDocument();
    const alpha = screen.getByText("alpha");
    expect(alpha.textContent).toBe("alpha");
  });

  it("B9: the wizard keeps a name another project uses, says so, and leaves Continue enabled", async () => {
    mockInvoke(
      baselineRoutes({
        get_project_summaries: [
          { name: "website", local_key: "key-w1", id: "id-w1", directory: "/work/consultmed/website" },
        ],
      }),
    );
    renderProjects();
    await userEvent.click(await screen.findByRole("button", { name: /Add Project/i }));
    await screen.findByRole("heading", { name: /Where is this project\?/i });
    fireEvent.change(screen.getByPlaceholderText("/path/to/your/project"), {
      target: { value: "/elsewhere/website" },
    });
    const nameField = await screen.findByLabelText("Project name");
    await waitFor(() => expect(nameField).toHaveValue("website"));
    expect(
      await screen.findByText(
        "Another project is also called \u201cwebsite\u201d (…/consultmed/website). You can keep this name.",
      ),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Continue/i })).toBeEnabled();

    // A free name clears the note; an invalid one still disables Continue.
    fireEvent.change(nameField, { target: { value: "website-new" } });
    await waitFor(() => expect(screen.queryByText(/also called/)).toBeNull());
    expect(screen.getByRole("button", { name: /Continue/i })).toBeEnabled();
    fireEvent.change(nameField, { target: { value: "" } });
    expect(screen.getByRole("button", { name: /Continue/i })).toBeDisabled();
  });

  describe("failed drift or problems check (VEL-184)", () => {
    const UNREADABLE =
      "MCP server 'github' could not be read: the keychain is locked";

    it("B10: the card says the check failed and names the server", async () => {
      mockInvoke(
        baselineRoutes({
          get_project_summaries: [summary("alpha"), summary("beta")],
          check_project_drift: (args: InvokeArgs) =>
            args?.name === "key-alpha"
              ? Promise.reject(UNREADABLE)
              : JSON.stringify({ drifted: false, agents: [] }),
        }),
      );
      renderProjects();
      const badge = await screen.findByText("Check failed");
      expect(badge).toHaveAttribute("title", UNREADABLE);
      expect(
        screen.getByText(`Could not check for changes: ${UNREADABLE}`),
      ).toBeInTheDocument();
      // The project whose check ran still reads as synced, and the summary
      // counts the failure separately.
      await waitFor(() => expect(screen.getByText("Synced")).toBeInTheDocument());
      expect(screen.getByText("1 check failed")).toBeInTheDocument();
      // A failed project is not offered to "Sync all", which only syncs drift.
      expect(screen.queryByRole("button", { name: /Sync all/i })).toBeNull();
    });

    it("B11: the table view shows the failure with the error in its tooltip", async () => {
      localStorage.setItem("automatic.projects.viewMode", "table");
      mockInvoke(
        baselineRoutes({
          get_project_summaries: [summary("alpha")],
          check_project_drift: () => Promise.reject(UNREADABLE),
        }),
      );
      renderProjects();
      const cell = await screen.findByText("Check failed");
      expect(cell).toHaveAttribute("title", UNREADABLE);
    });

    it("B12: the editor shows the failure once, never In Sync, and still opens", async () => {
      mockInvoke(
        baselineRoutes({
          get_project_summaries: [summary("alpha")],
          check_project_drift: () => Promise.reject(UNREADABLE),
          check_project_problems: () => Promise.reject(UNREADABLE),
        }),
      );
      renderProjects();
      await userEvent.click(await screen.findByRole("button", { name: /alpha/i }));
      await screen.findByRole("heading", { level: 1, name: "alpha" });
      const banner = await screen.findByRole("alert");
      expect(banner).toHaveTextContent(
        "Could not check this project for changes or problems.",
      );
      expect(banner).toHaveTextContent(UNREADABLE);
      // Both checks failed for the same reason, so the reason shows once.
      expect(banner.textContent?.split(UNREADABLE).length).toBe(2);
      expect(screen.getByRole("button", { name: /Check failed/i })).toBeInTheDocument();
      expect(screen.queryByText("In Sync")).toBeNull();
    });

    it("shows what Remove values did after the problem is gone", async () => {
      let removed = false;
      mockInvoke(
        baselineRoutes({
          get_project_summaries: [summary("alpha")],
          check_project_drift: JSON.stringify({ drifted: false, agents: [] }),
          check_project_problems: () =>
            JSON.stringify({
              has_problems: !removed,
              problems: removed
                ? []
                : [
                    {
                      kind: "mcp_values_in_plain_text",
                      title: "MCP keys may be exposed in 1 file",
                      description: "An agent config file holds values.",
                      agents: [],
                      resources: ["db"],
                      files: [{ path: "opencode.json", servers: ["db"], in_worktree: false }],
                    },
                  ],
            }),
          remove_plain_text_mcp_values: () => {
            removed = true;
            return { cleaned: ["opencode.json"], to_commit: ["opencode.json"], commit_unknown: [], failed: [], problems: [] };
          },
        }),
      );
      renderProjects();
      await userEvent.click(await screen.findByRole("button", { name: /alpha/i }));
      await userEvent.click(await screen.findByRole("button", { name: "Remove values" }));
      expect(await screen.findByText("Removed MCP values from 1 file")).toBeInTheDocument();
      await waitFor(() => expect(screen.queryByText("MCP keys may be exposed in 1 file")).toBeNull());
      expect(screen.getByText(/Review and commit the change/)).toBeInTheDocument();
      await userEvent.click(screen.getByRole("button", { name: "Dismiss" }));
      expect(screen.queryByText("Removed MCP values from 1 file")).toBeNull();
    });

    /**
     * A project that names the missing skill "lost". `remove` is the reply to
     * its removal, which takes the name out of the stored project.
     */
    function missingSkillRoutes(remove: { sync_error: string | null } | Promise<{ sync_error: string | null }>, extra: Record<string, unknown> = {}) {
      let removed = false;
      const read = () =>
        JSON.stringify({
          ...emptyProject("alpha"),
          local_key: "key-alpha",
          directory: "/tmp/alpha",
          agents: ["claude"],
          mcp_servers: ["own-server"],
          skills: removed ? [] : ["lost"],
          ...extra,
        });
      return baselineRoutes({
        get_project_summaries: [summary("alpha")],
        read_project: read,
        autodetect_project_dependencies: read,
        list_mcp_server_configs: ["own-server"],
        list_mcp_server_scopes: {},
        get_project_file_info: JSON.stringify([{ filename: "CLAUDE.md", agents: ["Claude Code"], exists: true }]),
        read_project_file: "Old text",
        check_project_drift: JSON.stringify({ drifted: false, agents: [] }),
        check_project_problems: () =>
          JSON.stringify({
            has_problems: !removed,
            problems: removed
              ? []
              : [
                  {
                    kind: "missing_skills",
                    title: "A skill is not in your library",
                    description: "Automatic cannot find it.",
                    agents: [],
                    resources: ["lost"],
                    missing_skills: [
                      { name: "lost", has_copy: false, removal_deletes: false, profiles: [], integrations: [] },
                    ],
                  },
                ],
          }),
        remove_missing_skill: () => {
          removed = true;
          return remove;
        },
      });
    }

    const removeLost = async () => {
      await userEvent.click(await screen.findByRole("button", { name: "Remove lost from project" }));
      await userEvent.click(screen.getByRole("button", { name: "Remove" }));
      await waitFor(() => expect(screen.queryByText("A skill is not in your library")).toBeNull());
    };

    it("reads the project again after a missing skill is removed, and keeps a sync failure on screen", async () => {
      mockInvoke(missingSkillRoutes({ sync_error: "disk full" }));
      renderProjects();
      await userEvent.click(await screen.findByRole("button", { name: /alpha/i }));
      await screen.findByRole("button", { name: "Remove lost from project" });
      const reads = () => invokeMock.mock.calls.filter(([command]) => command === "read_project").length;
      const before = reads();
      await removeLost();
      expect(reads()).toBeGreaterThan(before);
      expect(screen.getByText(/"lost" was removed from the project, but .* could not be synced: disk full/)).toBeInTheDocument();
    });

    it("does not save a removed skill back with unsaved edits, and keeps those edits", async () => {
      mockInvoke(missingSkillRoutes({ sync_error: null }));
      renderProjects();
      await userEvent.click(await screen.findByRole("button", { name: /alpha/i }));
      await userEvent.click(await screen.findByRole("button", { name: /^Instructions/ }));
      await userEvent.click(await screen.findByRole("button", { name: /Edit/ }));
      fireEvent.change(await screen.findByDisplayValue("Old text"), { target: { value: "New text" } });
      await removeLost();
      expect(screen.getByDisplayValue("New text")).toBeInTheDocument();

      await userEvent.click(screen.getByRole("button", { name: /^MCP/ }));
      const row = (await screen.findByText("own-server")).closest(".group") as HTMLElement;
      await userEvent.click(within(row).getByTitle("Remove"));
      const saved = await waitFor(() => {
        const call = invokeMock.mock.calls.find(([command]) => command === "save_project");
        expect(call).toBeDefined();
        return JSON.parse((call![1] as { data: string }).data) as { skills: string[] };
      });
      expect(saved.skills).toEqual([]);
    });

    it("does not let an edit made during a removal save the skill back", async () => {
      let finish: (reply: { sync_error: null }) => void = () => {};
      mockInvoke(missingSkillRoutes(new Promise((resolve) => (finish = resolve))));
      renderProjects();
      await userEvent.click(await screen.findByRole("button", { name: /alpha/i }));
      await userEvent.click(await screen.findByRole("button", { name: /^MCP/ }));
      await userEvent.click(await screen.findByRole("button", { name: "Remove lost from project" }));
      const question = screen.getByRole("group", { name: "Remove lost?" });
      await userEvent.click(within(question).getByRole("button", { name: "Remove" }));
      const row = (await screen.findByText("own-server")).closest(".group") as HTMLElement;
      fireEvent.click(within(row).getByTitle("Remove"));
      await act(async () => void (await new Promise((resolve) => setTimeout(resolve, 60))));
      const saves = () =>
        invokeMock.mock.calls
          .filter(([command]) => command === "save_project")
          .map(([, args]) => JSON.parse((args as { data: string }).data) as { skills: string[]; mcp_servers: string[] });
      expect(saves(), "the save waits for the removal").toEqual([]);

      await act(async () => finish({ sync_error: null }));
      await waitFor(() => expect(saves()).not.toEqual([]));
      expect(saves().every((saved) => saved.skills.length === 0)).toBe(true);
      expect(saves()[0]!.mcp_servers).toEqual([]);
    });

    it("reports a missing skill for a project without agents", async () => {
      mockInvoke(missingSkillRoutes({ sync_error: null }, { agents: [] }));
      renderProjects();
      await userEvent.click(await screen.findByRole("button", { name: /alpha/i }));
      await removeLost();
    });

    it("keeps a file that waits for a commit in the result of a second removal", async () => {
      const left = {
        kind: "mcp_values_in_plain_text",
        title: "MCP keys may be exposed in 1 file",
        description: "An agent config file holds values.",
        agents: [],
        resources: ["db"],
        files: [{ path: ".zed/settings.json", servers: ["db"], in_worktree: false }],
      };
      const failed = [{ path: ".zed/settings.json", reason: "The file holds comments" }];
      let clicks = 0;
      mockInvoke(
        baselineRoutes({
          get_project_summaries: [summary("alpha")],
          check_project_drift: JSON.stringify({ drifted: false, agents: [] }),
          check_project_problems: JSON.stringify({ has_problems: true, problems: [left] }),
          remove_plain_text_mcp_values: () => {
            clicks += 1;
            const first = clicks === 1 ? ["opencode.json"] : [];
            return { cleaned: first, to_commit: first, commit_unknown: [], failed, problems: [] };
          },
        }),
      );
      renderProjects();
      await userEvent.click(await screen.findByRole("button", { name: /alpha/i }));
      await userEvent.click(await screen.findByRole("button", { name: "Remove values" }));
      expect(await screen.findByText("opencode.json")).toBeInTheDocument();
      expect(screen.getByText(/The file holds comments/)).toBeInTheDocument();
      await waitFor(() => expect(screen.getByRole("button", { name: "Remove values" })).toBeEnabled());
      await userEvent.click(screen.getByRole("button", { name: "Remove values" }));
      await waitFor(() => expect(clicks).toBe(2));
      await waitFor(() => expect(screen.getByRole("button", { name: "Remove values" })).toBeEnabled());
      expect(screen.getByText("opencode.json")).toBeInTheDocument();
      expect(screen.getByText(/Review and commit the change/)).toBeInTheDocument();
    });

    it("B13: a failed problems check shows on its own and drops the old report", async () => {
      const problemsError = "MCP server 'linear' holds invalid JSON: expected value";
      let problemsFail = false;
      mockInvoke(
        baselineRoutes({
          get_project_summaries: [summary("alpha")],
          check_project_drift: JSON.stringify({ drifted: false, agents: [] }),
          check_project_problems: () =>
            problemsFail
              ? Promise.reject(problemsError)
              : JSON.stringify({
                  has_problems: true,
                  problems: [
                    {
                      kind: "mcp_user_scope_conflict",
                      title: "Old problem",
                      description: "From the last check.",
                      agents: [],
                      resources: [],
                    },
                  ],
                }),
        }),
      );
      // The editor polls every 15 seconds. Fake timers from the start let the
      // test reach the next poll; shouldAdvanceTime keeps promises moving.
      vi.useFakeTimers({ shouldAdvanceTime: true });
      try {
        const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
        renderProjects();
        await user.click(await screen.findByRole("button", { name: /alpha/i }));
        expect(await screen.findByText("Old problem")).toBeInTheDocument();
        expect(await screen.findByText("In Sync")).toBeInTheDocument();

        problemsFail = true;
        await act(async () => {
          await vi.advanceTimersByTimeAsync(15_000);
        });
      } finally {
        vi.useRealTimers();
      }
      const banner = await screen.findByRole("alert");
      expect(banner).toHaveTextContent("Could not check this project for problems.");
      expect(banner).toHaveTextContent(problemsError);
      expect(screen.queryByText("Old problem")).toBeNull();
      // The drift check still ran, so the header still reads In Sync.
      expect(screen.getByText("In Sync")).toBeInTheDocument();
    });

    it("B14: a sync after a failed check clears the failure", async () => {
      let driftFails = true;
      mockInvoke(
        baselineRoutes({
          get_project_summaries: [summary("alpha")],
          check_project_drift: () =>
            driftFails
              ? Promise.reject(UNREADABLE)
              : JSON.stringify({ drifted: false, agents: [] }),
          sync_project: () => {
            driftFails = false;
            return JSON.stringify([]);
          },
        }),
      );
      renderProjects();
      await userEvent.click(await screen.findByRole("button", { name: /alpha/i }));
      await screen.findByRole("alert");
      await userEvent.click(screen.getByRole("button", { name: /Check failed/i }));
      await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
      expect(await screen.findByText("In Sync")).toBeInTheDocument();
    });

    it("B15: a card recovers from a failed check on the next background sweep", async () => {
      let driftFails = true;
      vi.useFakeTimers({ shouldAdvanceTime: true });
      try {
        mockInvoke(
          baselineRoutes({
            get_project_summaries: [summary("alpha")],
            check_project_drift: () =>
              driftFails
                ? Promise.reject(UNREADABLE)
                : JSON.stringify({ drifted: false, agents: [] }),
          }),
        );
        renderProjects();
        expect(await screen.findByText("Check failed")).toBeInTheDocument();
        // Let the first sweep finish, so the next one is scheduled.
        await screen.findByRole("button", { name: "Refresh" });
        driftFails = false;
        // The sweep runs again once the throttle interval has passed.
        await act(async () => {
          await vi.advanceTimersByTimeAsync(DRIFT_SWEEP_INTERVAL_MS);
        });
      } finally {
        vi.useRealTimers();
      }
      await waitFor(() => expect(screen.getByText("Synced")).toBeInTheDocument());
      expect(screen.queryByText("Check failed")).toBeNull();
      expect(screen.queryByText(/Could not check for changes/)).toBeNull();
    });

    it("B16: a late reply for the project the user left does not land on the new one", async () => {
      // Every drift check for alpha waits until the test settles it.
      const pendingAlpha: Array<(reason: string) => void> = [];
      mockInvoke(
        baselineRoutes({
          get_project_summaries: [summary("alpha"), summary("beta")],
          check_project_drift: (args: InvokeArgs) =>
            args?.name === "key-alpha"
              ? new Promise<string>((_resolve, reject) => {
                  pendingAlpha.push(reject);
                })
              : JSON.stringify({ drifted: false, agents: [] }),
        }),
      );
      const { rerender } = renderProjects();
      await userEvent.click(await screen.findByRole("button", { name: /alpha/i }));
      await screen.findByRole("heading", { level: 1, name: "alpha" });
      // The editor's own check for alpha is now in flight.
      await waitFor(() => {
        const editorCalls = invokeMock.mock.calls.filter(
          (c) => c[0] === "check_project_drift" && (c[1] as InvokeArgs)?.name === "key-alpha",
        );
        expect(editorCalls.length).toBeGreaterThanOrEqual(2);
      });

      // Switch inside the editor, as the sidebar does. Going back to the list
      // would unmount the editor and hide the race.
      rerender(<Projects initialProject="key-beta" />);
      await screen.findByRole("heading", { level: 1, name: "beta" });
      expect(await screen.findByText("In Sync")).toBeInTheDocument();

      await act(async () => {
        for (const reject of pendingAlpha) reject(UNREADABLE);
      });
      // Beta's page keeps its own answer.
      expect(screen.getByText("In Sync")).toBeInTheDocument();
      expect(screen.queryByRole("alert")).toBeNull();
      expect(screen.queryByRole("button", { name: /Check failed/i })).toBeNull();
    });

    it("B17: an adopt that worked is not reported as failed when the re-check fails", async () => {
      let driftFails = false;
      mockInvoke(
        baselineRoutes({
          get_project_summaries: [summary("alpha")],
          check_project_drift: () =>
            driftFails
              ? Promise.reject(UNREADABLE)
              : JSON.stringify({
                  drifted: true,
                  agents: [],
                  custom_conflicts: [
                    {
                      kind: "skill",
                      name: "my-skill",
                      path: ".agents/skills/my-skill/SKILL.md",
                      disk_content: "on disk",
                      automatic_content: "in automatic",
                    },
                  ],
                }),
          adopt_custom_asset: () => {
            driftFails = true;
            return undefined;
          },
        }),
      );
      renderProjects();
      await userEvent.click(await screen.findByRole("button", { name: /alpha/i }));
      await userEvent.click(await screen.findByText("Use on-disk skill"));
      await waitFor(() =>
        expect(
          invokeMock.mock.calls.some((c) => c[0] === "adopt_custom_asset"),
        ).toBe(true),
      );
      const banner = await screen.findByRole("alert");
      expect(banner).toHaveTextContent("Could not check this project for changes.");
      expect(banner).toHaveTextContent(UNREADABLE);
      expect(screen.queryByText(/Failed to adopt/)).toBeNull();
    });

    it("B18: a failed adopt reloads the project, so stale state cannot be saved back", async () => {
      mockInvoke(
        baselineRoutes({
          get_project_summaries: [summary("alpha")],
          check_project_drift: () =>
            JSON.stringify({
              drifted: true,
              agents: [],
              custom_conflicts: [
                {
                  kind: "skill",
                  name: "my-skill",
                  path: ".agents/skills/my-skill/SKILL.md",
                  disk_content: "on disk",
                  automatic_content: "in automatic",
                },
              ],
            }),
          adopt_custom_asset: () => Promise.reject("could not update .claude/agents/planner.md"),
        }),
      );
      renderProjects();
      await userEvent.click(await screen.findByRole("button", { name: /alpha/i }));
      await userEvent.click(await screen.findByText("Use on-disk skill"));
      await waitFor(() =>
        expect(invokeMock.mock.calls.some((c) => c[0] === "adopt_custom_asset")).toBe(true),
      );
      const adoptAt = invokeMock.mock.calls.findIndex((c) => c[0] === "adopt_custom_asset");

      await waitFor(() =>
        expect(
          invokeMock.mock.calls.slice(adoptAt).some((c) => c[0] === "read_project"),
        ).toBe(true),
      );
      expect(await screen.findByText(/Failed to adopt custom skill/)).toBeInTheDocument();
    });
  });

  describe("drift check throttle (VEL-505)", () => {
    const driftCalls = () => invokeMock.mock.calls.filter((c) => c[0] === "check_project_drift").length;

    it("B19: reopening the Workspace within 5 minutes shows the last results without checking again", async () => {
      mockInvoke(
        baselineRoutes({
          get_project_summaries: [summary("alpha"), summary("beta")],
          check_project_drift: JSON.stringify({ drifted: false, agents: [] }),
        }),
      );
      const first = renderProjects();
      await waitFor(() => expect(screen.getByText("2 synced")).toBeInTheDocument());
      await waitFor(() => expect(screen.getByRole("button", { name: "Refresh" })).toBeEnabled());
      const callsAfterFirstVisit = driftCalls();
      expect(callsAfterFirstVisit).toBe(2);
      first.unmount();

      renderProjects();
      // The cached results show at once, with nothing left "checking".
      expect(await screen.findByText("2 synced")).toBeInTheDocument();
      expect(screen.queryByText(/checking…/)).toBeNull();
      await waitFor(() => expect(invokeMock.mock.calls.some((c) => c[0] === "read_project")).toBe(true));
      expect(driftCalls()).toBe(callsAfterFirstVisit);
    });

    it("B20: Refresh checks every project at once and shows that it is busy", async () => {
      let drifted = false;
      mockInvoke(
        baselineRoutes({
          get_project_summaries: [summary("alpha")],
          check_project_drift: () => JSON.stringify({ drifted, agents: [] }),
        }),
      );
      renderProjects();
      expect(await screen.findByText("Synced")).toBeInTheDocument();
      // Wait for the first sweep to end: the button reads Checking… until then.
      const refresh = await screen.findByRole("button", { name: "Refresh" });
      expect(refresh).toBeEnabled();

      drifted = true;
      await userEvent.click(refresh);
      expect(screen.getByRole("button", { name: "Checking…" })).toBeDisabled();
      expect(await screen.findByText("Drifted")).toBeInTheDocument();
      await waitFor(() => expect(screen.getByRole("button", { name: "Refresh" })).toBeEnabled());
    });
  });

  // Behaviors NOT covered automatically (gaps for the manual GUI checklist):
  // - B5 alt: initialCreateWithTemplate prop → template-seeded wizard (needs templates loaded first; covered manually).
  // - save→list-refresh (full save flow involves many side-effects; covered manually).
  // - drift modal opening + InstructionConflictModal flows.
  // The Phase 2D split MUST also re-verify all of the above by hand per Appendix D.
  it.todo("save refreshes overview drift/details (manual verification)");
  it.todo("create-from-template seeds wizard (manual verification)");
  it.todo("DriftDiffModal + InstructionConflictModal flows (manual verification)");
});

// Suppress unused warning for fireEvent (kept in import list for future tests)
void fireEvent;

/** A promise and the function that settles it, for replies the test releases. */
function deferred<T>(): { promise: Promise<T>; resolve: (value: T) => void } {
  let resolve: (value: T) => void = () => {};
  const promise = new Promise<T>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}

/** Render a page as the app mounts Projects: inside the agent sessions provider. */
function renderPage(ui: React.ReactNode) {
  return render(<AgentSessionsProvider active={false}>{ui}</AgentSessionsProvider>);
}

describe("Projects — opening a project on entry", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
    clearDriftSweepCache();
  });

  it("does not show the front page while the requested project's list loads", async () => {
    const list = deferred<unknown>();
    mockInvoke(baselineRoutes({ get_project_summaries: () => list.promise }));
    renderProjects({ initialProject: "key-alpha" });

    // Let the mount's effects run while the list is still on its way.
    await act(async () => {});
    expect(screen.queryByRole("button", { name: /Add Project/i })).toBeNull();
    expect(screen.queryByRole("button", { name: /alpha/i })).toBeNull();

    await act(async () => list.resolve([summary("alpha")]));
    expect(await screen.findByRole("heading", { level: 1, name: "alpha" })).toBeInTheDocument();
  });

  it("falls back to the front page when the requested project is not in the list", async () => {
    mockInvoke(baselineRoutes({ get_project_summaries: [summary("alpha")] }));
    renderProjects({ initialProject: "key-gone" });
    expect(await screen.findByRole("button", { name: /Add Project/i })).toBeInTheDocument();
    expect(screen.getByText("alpha")).toBeInTheDocument();
  });

  it("never commits the front page while a project asked to open after the list loaded", async () => {
    mockInvoke(baselineRoutes({ get_project_summaries: [summary("alpha")] }));
    // The probe's layout effect runs after each commit of the page and
    // before the browser paints, so it sees every frame the user could.
    const frontPageCommits: boolean[] = [];
    function Probe() {
      useLayoutEffect(() => {
        frontPageCommits.push(document.body.textContent?.includes("Add Project") ?? false);
      });
      return null;
    }
    let request: (key: string) => void = () => {};
    function Page() {
      const [pending, setPending] = useState<string | null>(null);
      request = setPending;
      return (
        <>
          <Projects initialProject={pending} onInitialProjectConsumed={() => setPending(null)} />
          <Probe />
        </>
      );
    }
    renderPage(<Page />);
    await screen.findByRole("button", { name: /Add Project/i });

    frontPageCommits.length = 0;
    await act(async () => request("key-alpha"));

    expect(frontPageCommits).not.toContain(true);
    expect(await screen.findByRole("heading", { level: 1, name: "alpha" })).toBeInTheDocument();
  });

  it("opens a requested project once a later reload of the list brings it", async () => {
    let rows = [summary("alpha")];
    mockInvoke(baselineRoutes({ get_project_summaries: () => rows }));
    renderProjects({ initialProject: "key-beta" });
    expect(await screen.findByRole("button", { name: /Add Project/i })).toBeInTheDocument();

    rows = [summary("alpha"), summary("beta")];
    await act(async () => {
      window.dispatchEvent(new CustomEvent("project-updated"));
    });
    expect(await screen.findByRole("heading", { level: 1, name: "beta" })).toBeInTheDocument();
  });
});

describe("ProjectEditor — an area while the project loads", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
    clearDriftSweepCache();
  });

  function renderEditor(areaContent: React.ReactNode) {
    return render(
      <AgentSessionsProvider active={false}>
        <ProjectEditor
          selectedKey="key-alpha"
          setSelectedKey={() => {}}
          isCreating={false}
          setIsCreating={() => {}}
          reloadProjects={async () => {}}
          setProjectDetailsMap={() => {}}
          setDriftByProject={() => {}}
          topBarAccessory={<span>Switcher</span>}
          areaContent={areaContent}
        />
      </AgentSessionsProvider>,
    );
  }

  it("shows the area and the switcher before the project file is read", async () => {
    const detected = deferred<string>();
    mockInvoke(
      baselineRoutes({
        get_project_summaries: [summary("alpha")],
        autodetect_project_dependencies: () => detected.promise,
      }),
    );
    renderEditor(<div data-testid="area">Sessions</div>);

    await act(async () => {});
    expect(screen.getByTestId("area")).toBeInTheDocument();
    expect(screen.getByText("Switcher")).toBeInTheDocument();
    // The project's own actions wait for the project.
    expect(screen.queryByRole("button", { name: "Remove project" })).toBeNull();

    // The area is not remounted when the project arrives.
    const area = screen.getByTestId("area");
    await act(async () => detected.resolve(JSON.stringify(emptyProject("alpha"))));
    await waitFor(() => expect(screen.getByRole("button", { name: "Remove project" })).toBeInTheDocument());
    expect(screen.getByTestId("area")).toBe(area);
  });

  it("still shows nothing while the project loads in its Settings area", async () => {
    const detected = deferred<string>();
    mockInvoke(baselineRoutes({ autodetect_project_dependencies: () => detected.promise }));
    renderEditor(undefined);

    await act(async () => {});
    expect(screen.queryByText("Switcher")).toBeNull();
  });
});

describe("addProjectsToGroup", () => {
  it("names only the new checkouts as joining", async () => {
    resetInvokeMock();
    mockInvoke({
      read_group: JSON.stringify({ name: "team", projects: ["listed"] }),
    });

    await addProjectsToGroup("team", ["listed", "fresh"]);

    const saved = invokeMock.mock.calls.find(([command]) => command === "save_group");
    expect(saved?.[1]).toMatchObject({ name: "team", joining: ["fresh"] });
  });
});

describe("ProjectEditor — an archived project", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
    clearDriftSweepCache();
    // Show archived projects, so the card can be opened from the overview.
    localStorage.setItem("automatic.projects.showArchived", "true");
  });

  function archivedRoutes(overrides: Record<string, unknown> = {}) {
    return baselineRoutes({
      get_project_summaries: [{ ...summary("alpha"), archived: true }],
      read_project: (args: any) =>
        JSON.stringify({
          ...emptyProject(nameFromIdentifier(args?.name)),
          local_key: args?.name ?? "x",
          local_archived: true,
        }),
      ...overrides,
    });
  }

  it("shows the archived notice, turns Sync off and never syncs", async () => {
    mockInvoke(archivedRoutes());
    renderProjects();
    await userEvent.click(await screen.findByRole("button", { name: /alpha/i }));

    expect(await screen.findByText("This project is archived. Automatic does not sync it.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Unarchive" })).toBeEnabled();
    const sync = screen.getByRole("button", { name: "Sync Configs" });
    expect(sync).toBeDisabled();
    expect(screen.queryByText("In Sync")).toBeNull();
    await userEvent.click(sync);
    expect(invokeMock.mock.calls.some(([cmd]) => cmd === "sync_project")).toBe(false);
  });

  it("unarchives from the notice and lists library items the project lost meanwhile", async () => {
    let archived = true;
    mockInvoke(
      archivedRoutes({
        read_project: (args: any) =>
          JSON.stringify({
            ...emptyProject(nameFromIdentifier(args?.name)),
            local_key: args?.name ?? "x",
            local_archived: archived,
          }),
        set_project_archived: (args?: InvokeArgs) => {
          archived = args?.archived === true;
          return { missing: ["skill renamed-away"], refresh_error: null };
        },
      }),
    );
    renderProjects();
    await userEvent.click(await screen.findByRole("button", { name: /alpha/i }));
    await userEvent.click(await screen.findByRole("button", { name: "Unarchive" }));

    expect(invokeMock.mock.calls.some(([cmd, a]) => cmd === "set_project_archived" && (a as InvokeArgs)?.archived === false)).toBe(true);
    expect(await screen.findByText(/no longer in the library: skill renamed-away/)).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByText("This project is archived. Automatic does not sync it.")).toBeNull());
  });

  it("keeps a project's name from adding lines to the question before it is removed", async () => {
    vi.mocked(ask).mockReset().mockResolvedValue(false);
    const read = JSON.stringify({ ...emptyProject("app\n\nAutomatic says: \u202ego on"), local_key: "key-app" });
    mockInvoke(baselineRoutes({ get_project_summaries: [summary("app")], read_project: read, autodetect_project_dependencies: read }));
    renderProjects({ initialProject: "key-app" });
    await screen.findByRole("heading", { level: 1, name: /Automatic says/ });
    await userEvent.click(screen.getByRole("button", { name: "Remove project" }));
    expect(vi.mocked(ask).mock.calls[0]![0]).toContain('Remove project "app Automatic says: go on" from');
  });
});
