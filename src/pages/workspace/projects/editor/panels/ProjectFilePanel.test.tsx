import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { resetInvokeMock } from "../../../../../test/tauriMock";
import { ProjectFilePanel } from "./ProjectFilePanel";
import { emptyProject } from "../../helpers";
import type { ProjectFileInfo } from "../../types";

const files: ProjectFileInfo[] = [
  { filename: "AGENTS.md", agents: ["Codex"], exists: true },
  { filename: "CLAUDE.md", agents: ["Claude Code"], exists: true, imports: "AGENTS.md" },
];

function renderPanel(activeFile: string, overrides: Partial<Parameters<typeof ProjectFilePanel>[0]> = {}) {
  const props = {
    project: {
      ...emptyProject("alpha"),
      directory: "/Users/me/code/alpha",
      agents: ["claude", "codex"],
      instruction_mode: "per-agent",
    },
    setProject: vi.fn(),
    setDirty: vi.fn(),
    selectedKey: "alpha",
    projectFiles: files,
    activeProjectFile: activeFile,
    setActiveProjectFile: vi.fn(),
    projectFileContent: "# Shared",
    setProjectFileContent: vi.fn(),
    projectFileEditing: false,
    setProjectFileEditing: vi.fn(),
    projectFileDirty: false,
    setProjectFileDirty: vi.fn(),
    projectFileSaving: false,
    projectFileGenerating: false,
    projectFileUpdating: false,
    agentFeaturesEnabled: true,
    availableTemplates: [],
    showTemplatePicker: false,
    setShowTemplatePicker: vi.fn(),
    loadProjectFiles: vi.fn().mockResolvedValue(undefined),
    loadProjectFileContent: vi.fn().mockResolvedValue(undefined),
    notifyProjectUpdated: vi.fn(),
    handleGenerateInstruction: vi.fn(),
    handleUpdateInstruction: vi.fn(),
    handleSaveProjectFile: vi.fn(),
    handleApplyTemplate: vi.fn(),
    setUnifiedSourcePicker: vi.fn(),
    ...overrides,
  };
  render(<ProjectFilePanel {...props} />);
  return props;
}

describe("ProjectFilePanel", () => {
  beforeEach(() => resetInvokeMock());

  it("shows a CLAUDE.md that imports AGENTS.md as read-only", () => {
    renderPanel("CLAUDE.md");
    expect(screen.getByText("CLAUDE.md imports AGENTS.md")).toBeInTheDocument();
    expect(screen.getByText(/Edit AGENTS\.md instead/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Edit$/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /Generate/ })).toBeNull();
  });

  it("opens AGENTS.md from the notice", async () => {
    const user = userEvent.setup();
    const props = renderPanel("CLAUDE.md");
    await user.click(screen.getByRole("button", { name: /Open AGENTS\.md/ }));
    expect(props.setActiveProjectFile).toHaveBeenCalledWith("AGENTS.md");
    expect(props.loadProjectFileContent).toHaveBeenCalledWith("alpha", "AGENTS.md");
  });

  it("keeps AGENTS.md editable", () => {
    renderPanel("AGENTS.md");
    expect(screen.queryByText("CLAUDE.md imports AGENTS.md")).toBeNull();
    expect(screen.getByRole("button", { name: /^Edit$/ })).toBeInTheDocument();
  });
});
