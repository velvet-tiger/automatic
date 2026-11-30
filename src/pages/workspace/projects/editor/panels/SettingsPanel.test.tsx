import { describe, it, expect, vi, beforeEach } from "vitest";
import { mockInvoke, resetInvokeMock } from "../../../../../test/tauriMock";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { SettingsPanel } from "./SettingsPanel";
import type { Project } from "../../types";

function project(overrides: Partial<Project> = {}): Project {
  return {
    name: "app",
    description: "",
    directory: "/tmp/app",
    skills: [],
    mcp_servers: [],
    providers: [],
    agents: [],
    created_at: "",
    updated_at: "",
    ...overrides,
  } as Project;
}

function renderPanel(overrides: Partial<Parameters<typeof SettingsPanel>[0]> = {}) {
  const props = {
    project: project(),
    setProject: vi.fn(),
    setDirty: vi.fn(),
    onReadOnlyChange: vi.fn().mockResolvedValue(undefined),
    ...overrides,
  };
  render(<SettingsPanel {...props} />);
  return props;
}

describe("SettingsPanel read-only controls", () => {
  it("turns read-only mode on through its own callback, not a save", async () => {
    const props = renderPanel();
    fireEvent.click(screen.getByRole("switch", { name: "Read only on this computer" }));
    await waitFor(() => expect(props.onReadOnlyChange).toHaveBeenCalledWith(true));
    expect(props.setProject).not.toHaveBeenCalled();
    expect(props.setDirty).not.toHaveBeenCalled();
  });

  it("turns read-only mode off for a read-only project", async () => {
    const props = renderPanel({ project: project({ local_read_only: true }) });
    const toggle = screen.getByRole("switch", { name: "Read only on this computer" });
    expect(toggle.getAttribute("aria-checked")).toBe("true");
    fireEvent.click(toggle);
    await waitFor(() => expect(props.onReadOnlyChange).toHaveBeenCalledWith(false));
  });

  it("saves the committed hint as a normal project edit", () => {
    const props = renderPanel();
    fireEvent.click(screen.getByRole("switch", { name: "Read only for new checkouts" }));
    expect(props.setProject).toHaveBeenCalledWith(expect.objectContaining({ read_only: true }));
    expect(props.setDirty).toHaveBeenCalledWith(true);
    expect(props.onReadOnlyChange).not.toHaveBeenCalled();
  });

  it("locks the settings that are saved to the folder while read only", () => {
    renderPanel({ project: project({ local_read_only: true, read_only: true }) });
    expect(
      (screen.getByRole("switch", { name: "Read only for new checkouts" }) as HTMLButtonElement).disabled,
    ).toBe(true);
    expect(
      (screen.getByRole("switch", { name: "Manage .gitignore for this project" }) as HTMLButtonElement).disabled,
    ).toBe(true);
    expect((screen.getByRole("button", { name: "Silent" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("shows an inherited read-only state that is changed on the parent", () => {
    renderPanel({ project: project({ read_only_owner: "repo" }) });
    const toggle = screen.getByRole("switch", { name: "Read only on this computer" }) as HTMLButtonElement;
    expect(toggle.getAttribute("aria-checked")).toBe("true");
    expect(toggle.disabled).toBe(true);
    expect(screen.getByText(/which is read only, so this project is too/)).toBeTruthy();
  });

  it("does not turn read only on for a project without a folder", () => {
    renderPanel({ project: project({ directory: "" }) });
    expect(
      (screen.getByRole("switch", { name: "Read only on this computer" }) as HTMLButtonElement).disabled,
    ).toBe(true);
  });

  it("waits for unsaved edits before turning read only on", () => {
    renderPanel({ hasUnsavedChanges: true });
    expect(
      (screen.getByRole("switch", { name: "Read only on this computer" }) as HTMLButtonElement).disabled,
    ).toBe(true);
    expect(screen.getByText(/Save your changes first/)).toBeTruthy();
  });
});

describe("SettingsPanel rules folder setting", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({ read_settings: { rules_folder_default: true } });
  });

  it("shows the global default and follows it while unset", async () => {
    renderPanel();
    const useDefault = await screen.findByRole("radio", { name: "Use default (On)" });
    expect(useDefault.getAttribute("aria-checked")).toBe("true");
    expect(screen.getByText("Experimental")).toBeTruthy();
  });

  it("saves a project choice as a normal project edit", async () => {
    const props = renderPanel();
    fireEvent.click(await screen.findByRole("radio", { name: "Off" }));
    expect(props.setProject).toHaveBeenCalledWith(expect.objectContaining({ rules_folder: false }));
    expect(props.setDirty).toHaveBeenCalledWith(true);
  });

  it("clears the project choice to follow the default again", async () => {
    const props = renderPanel({ project: project({ rules_folder: true }) });
    expect(screen.getByRole("radio", { name: "On" }).getAttribute("aria-checked")).toBe("true");
    fireEvent.click(await screen.findByRole("radio", { name: "Use default (On)" }));
    const saved = (props.setProject as ReturnType<typeof vi.fn>).mock.calls[0][0] as Project;
    expect(saved.rules_folder).toBeUndefined();
  });

  it("is locked while the project is read only", async () => {
    renderPanel({ project: project({ local_read_only: true }) });
    const on = (await screen.findByRole("radio", { name: "On" })) as HTMLButtonElement;
    expect(on.disabled).toBe(true);
  });
});
