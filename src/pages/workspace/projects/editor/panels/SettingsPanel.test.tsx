import { describe, it, expect, vi, beforeEach } from "vitest";
import { mockInvoke, resetInvokeMock } from "../../../../../test/tauriMock";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { SettingsPanel } from "./SettingsPanel";
import type { Project } from "../../types";
import { choose, shownText } from "../../../../../test/footerPickers";
import { invokeMock } from "../../../../../test/tauriMock";
import { branchesReply } from "../../git/fixtures";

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

describe("SettingsPanel commit setting", () => {
  const PICKER = "Commit Automatic's changes";

  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({ read_settings: { auto_commit_default: true } });
  });

  function renderForCheckout(overrides: Partial<Project> = {}) {
    const onCheckoutChanged = vi.fn().mockResolvedValue(undefined);
    const props = renderPanel({ project: project(overrides), projectKey: "app-key", onCheckoutChanged });
    return { ...props, onCheckoutChanged };
  }

  function commitSettingCalls() {
    return invokeMock.mock.calls.filter(([cmd]) => cmd === "set_project_auto_commit");
  }

  it("follows the global setting while the project has no choice", async () => {
    renderForCheckout();
    await waitFor(() => expect(shownText(PICKER)).toBe("Follow global setting (On)"));
  });

  it("shows the project's own choice", () => {
    renderForCheckout({ local_auto_commit: false });
    expect(shownText(PICKER)).toBe("Off");
  });

  it("saves a choice through its own command, not a project save", async () => {
    const props = renderForCheckout();
    await choose(PICKER, "Off");
    await waitFor(() => expect(props.onCheckoutChanged).toHaveBeenCalled());
    expect(commitSettingCalls()).toEqual([["set_project_auto_commit", { name: "app-key", autoCommit: false }]]);
    expect(props.setProject).not.toHaveBeenCalled();
    expect(props.setDirty).not.toHaveBeenCalled();
  });

  it("clears the choice to follow the global setting again", async () => {
    renderForCheckout({ local_auto_commit: true });
    await choose(PICKER, /Follow global setting/);
    await waitFor(() =>
      expect(commitSettingCalls()).toEqual([["set_project_auto_commit", { name: "app-key", autoCommit: null }]]),
    );
  });

  it("is not shown while the project is being created", () => {
    renderPanel();
    expect(screen.queryByRole("button", { name: PICKER })).toBeNull();
  });
});

describe("SettingsPanel archive action", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({ read_settings: {}, set_project_archived: { missing: [], refresh_error: null } });
  });

  function renderArchive(overrides: Partial<Project> = {}) {
    const onArchivedChanged = vi.fn().mockResolvedValue(undefined);
    const props = renderPanel({ project: project(overrides), projectKey: "app-key", onArchivedChanged });
    return { ...props, onArchivedChanged };
  }

  const archiveCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "set_project_archived");

  it("archives the project at once, outside the normal save", async () => {
    const props = renderArchive();
    fireEvent.click(screen.getByRole("button", { name: "Archive project" }));
    await waitFor(() => expect(props.onArchivedChanged).toHaveBeenCalled());
    expect(archiveCalls()).toEqual([["set_project_archived", { name: "app-key", archived: true }]]);
    expect(props.setProject).not.toHaveBeenCalled();
    expect(props.setDirty).not.toHaveBeenCalled();
  });

  it("unarchives an archived project", async () => {
    const props = renderArchive({ local_archived: true });
    expect(screen.getByText(/Automatic does not sync this project/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Unarchive project" }));
    await waitFor(() => expect(props.onArchivedChanged).toHaveBeenCalled());
    expect(archiveCalls()).toEqual([["set_project_archived", { name: "app-key", archived: false }]]);
  });

  it("shows the error when the change fails", async () => {
    mockInvoke({
      read_settings: {},
      set_project_archived: () => {
        throw new Error("disk full");
      },
    });
    const props = renderArchive();
    fireEvent.click(screen.getByRole("button", { name: "Archive project" }));
    await waitFor(() => expect(screen.getByText(/could not archive this project/)).toBeTruthy());
    // The project is read again either way, so the page shows what is stored.
    expect(props.onArchivedChanged).toHaveBeenCalledWith([]);
  });

  it("shows a failed file refresh without saying the unarchive failed", async () => {
    mockInvoke({
      read_settings: {},
      set_project_archived: {
        missing: ["skill gone"],
        refresh_error: "The project is unarchived, but its files could not be updated: disk full",
      },
    });
    const props = renderArchive({ local_archived: true });
    fireEvent.click(screen.getByRole("button", { name: "Unarchive project" }));
    await waitFor(() => expect(props.onArchivedChanged).toHaveBeenCalledWith(["skill gone"]));
    expect(screen.getByText(/The project is unarchived, but its files could not be updated: disk full/)).toBeTruthy();
    expect(screen.queryByText(/could not unarchive/)).toBeNull();
  });

  it("passes on the library items an unarchived project still names", async () => {
    mockInvoke({ read_settings: {}, set_project_archived: { missing: ["skill gone"], refresh_error: null } });
    const props = renderArchive({ local_archived: true });
    fireEvent.click(screen.getByRole("button", { name: "Unarchive project" }));
    await waitFor(() => expect(props.onArchivedChanged).toHaveBeenCalledWith(["skill gone"]));
  });

  it("waits for unsaved edits to be saved, since the change reloads the project", () => {
    const onArchivedChanged = vi.fn().mockResolvedValue(undefined);
    renderPanel({ projectKey: "app-key", onArchivedChanged, hasUnsavedChanges: true });
    const button = screen.getByRole("button", { name: "Archive project" }) as HTMLButtonElement;
    expect(button.disabled).toBe(true);
    expect(screen.getAllByText(/Save your changes first/)).toHaveLength(2);
    fireEvent.click(button);
    expect(archiveCalls()).toEqual([]);
  });

  it("is not shown without a project key", () => {
    renderPanel({ onArchivedChanged: vi.fn() });
    expect(screen.queryByRole("button", { name: "Archive project" })).toBeNull();
  });
});

describe("SettingsPanel merge branch setting", () => {
  const PICKER = "Merge into";

  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({ read_settings: {}, git_branches: branchesReply() });
  });

  function renderMerge(overrides: Partial<Project> = {}) {
    return renderPanel({ project: project(overrides), projectKey: "app-key" });
  }

  it("detects the branch while the project has no setting", async () => {
    renderMerge();
    await waitFor(() => expect(shownText(PICKER)).toBe("Detect automatically"));
    expect(invokeMock.mock.calls.filter(([cmd]) => cmd === "git_branches")).toEqual([["git_branches", { project: "app-key" }]]);
  });

  // The test DOM has no layout, so this checks for the class that cuts the list off.
  it("opens the branch list outside any clipping card", async () => {
    renderMerge();
    const picker = screen.getByRole("button", { name: PICKER }) as HTMLButtonElement;
    await waitFor(() => expect(picker.disabled).toBe(false));
    fireEvent.click(picker);
    expect(screen.getByRole("listbox", { name: PICKER }).closest(".overflow-hidden")).toBeNull();
  });

  it("saves a chosen branch as a project edit", async () => {
    const props = renderMerge();
    await waitFor(() => expect((screen.getByRole("button", { name: PICKER }) as HTMLButtonElement).disabled).toBe(false));
    await choose(PICKER, "session/1");
    expect(props.setProject).toHaveBeenCalledWith(expect.objectContaining({ merge_branch: "session/1" }));
    expect(props.setDirty).toHaveBeenCalledWith(true);
  });

  it("clears the setting to detect the branch again", async () => {
    const props = renderMerge({ merge_branch: "main" });
    await waitFor(() => expect((screen.getByRole("button", { name: PICKER }) as HTMLButtonElement).disabled).toBe(false));
    await choose(PICKER, "Detect automatically");
    expect(props.setProject).toHaveBeenCalledWith(expect.objectContaining({ merge_branch: undefined }));
  });

  it("says when the saved branch is missing", async () => {
    renderMerge({ merge_branch: "dev" });
    await waitFor(() => expect(shownText(PICKER)).toBe("dev (missing)"));
    expect(screen.getByText(/This repository has no branch named dev/)).toBeTruthy();
  });

  it("is locked while the project is read only", async () => {
    renderMerge({ local_read_only: true });
    await waitFor(() => expect(invokeMock.mock.calls.some(([cmd]) => cmd === "git_branches")).toBe(true));
    expect((screen.getByRole("button", { name: PICKER }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("is not shown for a folder that is not a git repository", async () => {
    mockInvoke({ read_settings: {}, git_branches: null });
    renderMerge();
    await waitFor(() => expect(screen.queryByRole("button", { name: PICKER })).toBeNull());
  });
});
