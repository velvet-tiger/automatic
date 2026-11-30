/**
 * The source badges on the Skills list open one copy of a skill. The backend
 * resolves the folder from the source id and skill name, so the page never
 * builds a path itself.
 */
import { describe, it, expect, beforeEach } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import Skills from "./Skills";

describe("Skills source badges", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({
      get_skills: [{ name: "my-skill", sources: ["library", "agents"], has_resources: false }],
      get_skill_collections: [],
      get_templates: [],
      get_project_summaries: [],
    });
  });

  it("asks the backend to open the skill in the clicked source", async () => {
    render(<Skills />);
    await userEvent.click(await screen.findByTitle("Open ~/.agents skill folder"));
    expect(invokeMock).toHaveBeenCalledWith("open_skill_source_dir", { source: "agents", name: "my-skill" });
    expect(invokeMock).not.toHaveBeenCalledWith("list_skill_directories", expect.anything());
  });

  it("shows the backend refusal", async () => {
    render(<Skills />);
    const badge = await screen.findByTitle("Open library skill folder");
    invokeMock.mockImplementation((cmd: string) =>
      cmd === "open_skill_source_dir"
        ? Promise.reject("Skill 'my-skill' was not found in source 'library'")
        : Promise.resolve(undefined),
    );
    await userEvent.click(badge);
    await waitFor(() =>
      expect(screen.getByText(/Could not open the library folder for 'my-skill'/)).toBeTruthy(),
    );
  });
});
