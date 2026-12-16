/**
 * The Discover skill store and collections install GitHub skills through
 * `import_remote_skill`, which fetches and scans the whole skill folder in
 * the engine. These tests pin the arguments the UI sends and how it shows a
 * blocked install and a warning.
 */
import { useState } from "react";
import { describe, it, expect, beforeEach, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import SkillStore from "./SkillStore";
import DiscoverCollections from "./DiscoverCollections";

vi.mock("../../lib/analytics", () => ({
  trackSkillInstalled: vi.fn(),
  trackSkillUpdated: vi.fn(),
}));

const PREVIEW = "---\nname: demo\ndescription: Demo skill\n---\n\n# Demo\n";
const SKILL = { id: "example/skills/demo", name: "demo", source: "example/skills", installs: 3 };

const BLOCKED = {
  blocked: true,
  findings: [
    { severity: "error", code: "prompt-override", message: "references/evil.md: overrides the prompt" },
  ],
  checks: [],
};
const WARNED = {
  blocked: false,
  findings: [{ severity: "warning", code: "hidden-comment", message: "notes.md: hidden comment" }],
  checks: [],
};
const CLEAN = { blocked: false, findings: [], checks: [] };

/** Opens SKILL in the store the way the app does: the caller clears the
 * request once the store has consumed it. */
function StoreWithSkill() {
  const [request, setRequest] = useState<typeof SKILL | null>(SKILL);
  return (
    <SkillStore
      initialSkillResult={request}
      onInitialSkillResultConsumed={() => setRequest(null)}
    />
  );
}

function importCalls() {
  return invokeMock.mock.calls.filter(([cmd]) => cmd === "import_remote_skill");
}

describe("SkillStore import", () => {
  beforeEach(() => resetInvokeMock());

  async function openAndImport(result: unknown) {
    mockInvoke({
      fetch_remote_skill_content: PREVIEW,
      get_skill_sources: "{}",
      search_remote_skills: [],
      import_remote_skill: result,
    });
    render(<StoreWithSkill />);
    const button = await screen.findByRole("button", { name: /^Import$/ });
    await waitFor(() => expect(button).not.toBeDisabled());
    fireEvent.click(button);
    await waitFor(() => expect(importCalls()).toHaveLength(1));
  }

  it("sends source, id, name and the previewed SKILL.md, and no content", async () => {
    await openAndImport(CLEAN);
    expect(importCalls()[0][1]).toEqual({
      source: "example/skills",
      id: "example/skills/demo",
      name: "demo",
      previewed: PREVIEW,
    });
  });

  it("shows a blocked install as an error", async () => {
    await openAndImport(BLOCKED);
    expect(await screen.findByText(/Blocked unsafe skill:/)).toBeInTheDocument();
    expect(screen.getByText(/references\/evil.md: overrides the prompt/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Import$/ })).toBeInTheDocument();
  });

  it("shows warnings as a notice after installing", async () => {
    await openAndImport(WARNED);
    expect(await screen.findByText(/Security findings for skill:/)).toBeInTheDocument();
    expect(screen.getByText(/notes.md: hidden comment/)).toBeInTheDocument();
  });
});

describe("SkillStore update", () => {
  beforeEach(() => resetInvokeMock());

  async function openAndUpdate(result: unknown) {
    mockInvoke({
      fetch_remote_skill_content: PREVIEW,
      get_skill_sources: JSON.stringify({
        demo: { source: "example/skills", id: "example/skills/demo", kind: "github" },
      }),
      search_remote_skills: [],
      import_remote_skill: result,
    });
    render(<StoreWithSkill />);
    const button = await screen.findByRole("button", { name: /^Update$/ });
    await waitFor(() => expect(button).not.toBeDisabled());
    fireEvent.click(button);
    await waitFor(() => expect(importCalls()).toHaveLength(1));
  }

  it("sends source, id, name and the previewed SKILL.md", async () => {
    await openAndUpdate(CLEAN);
    expect(importCalls()[0][1]).toEqual({
      source: "example/skills",
      id: "example/skills/demo",
      name: "demo",
      previewed: PREVIEW,
    });
  });

  it("shows a blocked update as an error", async () => {
    await openAndUpdate(BLOCKED);
    expect(await screen.findByText(/Blocked unsafe skill:/)).toBeInTheDocument();
    expect(screen.getByText(/references\/evil.md: overrides the prompt/)).toBeInTheDocument();
  });

  it("shows warnings as a notice after updating", async () => {
    await openAndUpdate(WARNED);
    expect(await screen.findByText(/Security findings for skill:/)).toBeInTheDocument();
    expect(screen.getByText(/notes.md: hidden comment/)).toBeInTheDocument();
  });
});

const COLLECTION = {
  id: "example/skills",
  name: "Example",
  slug: "example",
  description: "Example collection",
  author: { type: "provider", name: "Example" },
  icon: null,
  tags: [],
  skills: [
    {
      name: "demo",
      display_name: "Demo",
      description: "Demo skill",
      source: "example/skills",
      id: "example/skills/demo",
      kind: "github",
    },
    {
      name: "other",
      display_name: "Other",
      description: "Other skill",
      source: "example/skills",
      id: "example/skills/other",
      kind: "github",
    },
  ],
  mcp_servers: [],
  templates: [],
};

describe("DiscoverCollections import", () => {
  beforeEach(() => resetInvokeMock());

  async function openCollection(result: (args: Record<string, unknown> | undefined) => unknown) {
    mockInvoke({
      search_collections: JSON.stringify([COLLECTION]),
      get_skill_sources: "{}",
      list_mcp_server_configs: [],
      import_remote_skill: result,
    });
    render(<DiscoverCollections />);
    fireEvent.click(await screen.findByText("Example"));
    await screen.findByText("Demo");
  }

  function rowOf(name: string): HTMLElement {
    return screen.getByText(name).closest("div.rounded-lg") as HTMLElement;
  }

  it("imports one skill with source, id and name", async () => {
    await openCollection(() => CLEAN);
    fireEvent.click(within(rowOf("Demo")).getByRole("button", { name: /Import/ }));
    await waitFor(() => expect(importCalls()).toHaveLength(1));
    expect(importCalls()[0][1]).toEqual({
      source: "example/skills",
      id: "example/skills/demo",
      name: "demo",
    });
    expect(await within(rowOf("Demo")).findByText("Installed")).toBeInTheDocument();
  });

  it("shows a blocked skill as an error and leaves it not installed", async () => {
    await openCollection(() => BLOCKED);
    fireEvent.click(within(rowOf("Demo")).getByRole("button", { name: /Import/ }));
    expect(await screen.findByText(/Blocked unsafe skill:/)).toBeInTheDocument();
    expect(within(rowOf("Demo")).getByRole("button", { name: /Import/ })).toBeInTheDocument();
  });

  it("Import All reports blocked and warned skills", async () => {
    await openCollection((args) => (args?.name === "demo" ? BLOCKED : WARNED));
    fireEvent.click(screen.getByRole("button", { name: /Import All/ }));
    await waitFor(() => expect(importCalls()).toHaveLength(2));
    expect(await screen.findByText(/1 skill could not be imported/)).toBeInTheDocument();
    expect(screen.getByText(/1 imported skill had security warnings: other/)).toBeInTheDocument();
    expect(screen.getByText(/Blocked unsafe skill:/)).toBeInTheDocument();
  });
});
