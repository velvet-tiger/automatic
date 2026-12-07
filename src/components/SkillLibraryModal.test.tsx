import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { mockInvoke, resetInvokeMock } from "../test/tauriMock";
import { SkillLibraryModal } from "./SkillLibraryModal";

const librarySkills = [
  { name: "alpha", sources: ["library"], has_resources: false, description: "Alpha does things" },
  { name: "beta", sources: ["library"], has_resources: false, description: "Beta checks code" },
  { name: "gamma", sources: ["library"], has_resources: false },
];

// Skill collections group library skills by source, usually a GitHub
// repository. "delta" is in the collection but not in the library. It must be
// skipped, never imported. "gone/repo" names only deleted skills, so it is hidden.
const skillCollections = [
  { name: "acme/starter-skills", skills: ["alpha", "beta", "delta"] },
  { name: "gone/repo", skills: ["omega"] },
];

function setup(selected: string[] = []) {
  mockInvoke({
    get_skills: librarySkills,
    get_skill_collections: skillCollections,
    read_skill: "---\nname: alpha\n---\n\n# Alpha body\n",
  });
  const onAddMany = vi.fn();
  const onClose = vi.fn();
  render(
    <SkillLibraryModal
      availableSkills={librarySkills.map((s) => s.name)}
      selectedSkills={selected}
      onAddMany={onAddMany}
      onReadSkill={(name) => Promise.resolve(`---\nname: ${name}\n---\n\n# ${name} body\n`)}
      onClose={onClose}
    />,
  );
  return { onAddMany, onClose };
}

describe("SkillLibraryModal", () => {
  beforeEach(() => {
    resetInvokeMock();
  });

  it("lists library skills with their descriptions", async () => {
    setup();
    expect(await screen.findByText("Alpha does things")).toBeInTheDocument();
    expect(screen.getByText("beta")).toBeInTheDocument();
  });

  it("searches by description text", async () => {
    setup();
    await screen.findByText("alpha");
    await userEvent.type(screen.getByPlaceholderText(/search skills/i), "checks code");
    expect(screen.queryByText("alpha")).not.toBeInTheDocument();
    expect(screen.getByText("beta")).toBeInTheDocument();
  });

  it("filters to skills not yet added", async () => {
    setup(["alpha"]);
    await screen.findByText("beta");
    await userEvent.selectOptions(screen.getByRole("combobox"), "not-added");
    expect(screen.queryByText("alpha")).not.toBeInTheDocument();
    expect(screen.getByText("beta")).toBeInTheDocument();
  });

  it("adds one skill through its row button", async () => {
    const { onAddMany } = setup();
    await screen.findByText("beta");
    await userEvent.click(screen.getByRole("button", { name: "Add beta" }));
    expect(onAddMany).toHaveBeenCalledWith(["beta"]);
  });

  it("adds only library skills from a collection and reports the rest", async () => {
    const { onAddMany } = setup(["alpha"]);
    await userEvent.click(await screen.findByRole("button", { name: /collections/i }));
    await userEvent.click(await screen.findByText("acme/starter-skills"));

    expect(await screen.findByText(/1 skill is not in your library and will be skipped/)).toBeInTheDocument();
    const addButton = screen.getByRole("button", { name: /Add 1 skill$/ });
    await userEvent.click(addButton);
    expect(onAddMany).toHaveBeenCalledWith(["beta"]);
    expect(onAddMany).not.toHaveBeenCalledWith(expect.arrayContaining(["delta"]));
  });

  it("lists skill collections, not Discover collections, and hides empty ones", async () => {
    setup();
    const tab = await screen.findByRole("button", { name: "Collections (1)" });
    await userEvent.click(tab);
    expect(await screen.findByText("acme/starter-skills")).toBeInTheDocument();
    expect(screen.queryByText("gone/repo")).not.toBeInTheDocument();
  });

  it("finds a collection by the name of a skill in it", async () => {
    setup();
    await userEvent.click(await screen.findByRole("button", { name: /collections/i }));
    await screen.findByText("acme/starter-skills");
    await userEvent.type(screen.getByPlaceholderText(/search collections/i), "beta");
    expect(screen.getByText("acme/starter-skills")).toBeInTheDocument();
    await userEvent.clear(screen.getByPlaceholderText(/search collections/i));
    await userEvent.type(screen.getByPlaceholderText(/search collections/i), "nomatch");
    expect(screen.queryByText("acme/starter-skills")).not.toBeInTheDocument();
  });

  it("closes on Escape", async () => {
    const { onClose } = setup();
    await screen.findByText("beta");
    await userEvent.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("shows the skill body in the detail pane without frontmatter", async () => {
    setup();
    await userEvent.click(await screen.findByText("alpha"));
    const dialog = screen.getByRole("dialog");
    await waitFor(() => expect(within(dialog).getByText("alpha body")).toBeInTheDocument());
    expect(within(dialog).queryByText(/^name: alpha/)).not.toBeInTheDocument();
  });
});
