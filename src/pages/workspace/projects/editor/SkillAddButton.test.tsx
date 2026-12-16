/**
 * The project editor's "Add to project" button installs a suggested GitHub
 * skill through `import_remote_skill`, which fetches and scans the whole
 * skill folder in the engine.
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../../../test/tauriMock";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { SkillAddButton } from "./SkillAddButton";
import type { ProjectRecommendation } from "../types";

const REC: ProjectRecommendation = {
  id: 1,
  project: "p",
  kind: "skill",
  title: "demo",
  body: "",
  priority: "normal",
  status: "pending",
  source: "ai",
  metadata: JSON.stringify({ id: "example/skills/demo", name: "demo", source: "example/skills" }),
} as ProjectRecommendation;

function importCalls() {
  return invokeMock.mock.calls.filter(([cmd]) => cmd === "import_remote_skill");
}

describe("SkillAddButton", () => {
  beforeEach(() => resetInvokeMock());

  it("installs with source, id and name, then adds the skill", async () => {
    mockInvoke({ import_remote_skill: { blocked: false, findings: [], checks: [] } });
    const onAdd = vi.fn().mockResolvedValue(true);
    render(<SkillAddButton rec={REC} alreadyAdded={false} onAdd={onAdd} />);
    fireEvent.click(screen.getByRole("button", { name: /Add to project/ }));
    await waitFor(() => expect(onAdd).toHaveBeenCalledWith("demo"));
    expect(importCalls()[0][1]).toEqual({
      source: "example/skills",
      id: "example/skills/demo",
      name: "demo",
    });
  });

  it("shows a blocked install and does not add the skill", async () => {
    mockInvoke({
      import_remote_skill: {
        blocked: true,
        findings: [{ severity: "error", code: "remote-shell", message: "scripts/setup: pipes curl" }],
        checks: [],
      },
    });
    const onAdd = vi.fn();
    render(<SkillAddButton rec={REC} alreadyAdded={false} onAdd={onAdd} />);
    fireEvent.click(screen.getByRole("button", { name: /Add to project/ }));
    expect(await screen.findByText(/Blocked unsafe skill:/)).toBeInTheDocument();
    expect(onAdd).not.toHaveBeenCalled();
  });

  it("shows warnings as a notice", async () => {
    mockInvoke({
      import_remote_skill: {
        blocked: false,
        findings: [{ severity: "warning", code: "hidden-comment", message: "notes.md: comment" }],
        checks: [],
      },
    });
    render(<SkillAddButton rec={REC} alreadyAdded={false} onAdd={() => true} />);
    fireEvent.click(screen.getByRole("button", { name: /Add to project/ }));
    expect(await screen.findByText(/Security findings for skill:/)).toBeInTheDocument();
  });
});
