/**
 * The Context Rail's chips: which show, the "more" menu that turns them on
 * and off and holds the ones that do not fit, popovers, pinning, and the
 * Sync health chip that shows only when something is wrong.
 */
import { invokeMock, resetInvokeMock } from "../../../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { clearGitActivityCache } from "../../../workspace/projects/editor/useProjectGitActivity";
import ContextRail from "./ContextRail";
import { PinnedPanels } from "./RailPanel";
import { mockRail, PROJECT_KEY, project, renderInRail } from "./railFixtures";

const chip = (id: string) => document.querySelector<HTMLButtonElement>(`nav [data-chip="${id}"]`);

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

  it("shows the Dev servers chip only when servers are configured", async () => {
    await renderRail();
    expect(chip("servers")).toBeNull();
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

  it("moves chips that do not fit into the more menu", async () => {
    // Every chip is 100px wide and the more button 40px, in a 260px row:
    // two chips fit (40 + 2 × 104 = 248).
    const width = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "offsetWidth");
    const clientWidth = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
    Object.defineProperty(HTMLElement.prototype, "offsetWidth", {
      configurable: true,
      get(this: HTMLElement) {
        if (this.dataset.measure) return 100;
        if (this.getAttribute("aria-expanded") !== null && !this.dataset.chip) return 40;
        return 0;
      },
    });
    Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 260 });
    try {
      await mockRail({ read_project: JSON.stringify(project({ tools: [] })) });
      renderInRail(<ContextRail />);
      await waitFor(() => expect(screen.getByRole("button", { name: /more chips/ })).toBeInTheDocument());
      const shown = Array.from(document.querySelectorAll("nav [data-chip]")).map((el) => el.getAttribute("data-chip"));
      expect(shown).toEqual(["contexts", "notes"]);
      const more = screen.getByRole("button", { name: /more chips/ });
      expect(more).toHaveTextContent("⋯ 3 more");

      fireEvent.click(more);
      const hidden = within(screen.getByRole("list", { name: "Hidden for space" }));
      fireEvent.click(hidden.getByRole("button", { name: "Open Agent loadout" }));
      expect(screen.getByRole("dialog", { name: "Agent loadout" })).toBeInTheDocument();
    } finally {
      // Put back what the prototype had, or remove the stub so the
      // inherited property shows through again.
      if (width) Object.defineProperty(HTMLElement.prototype, "offsetWidth", width);
      else Reflect.deleteProperty(HTMLElement.prototype, "offsetWidth");
      if (clientWidth) Object.defineProperty(HTMLElement.prototype, "clientWidth", clientWidth);
      else Reflect.deleteProperty(HTMLElement.prototype, "clientWidth");
    }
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
