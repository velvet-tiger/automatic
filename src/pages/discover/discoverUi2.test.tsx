/** The Discover pages in UI 2.0: whole-card buttons, one filter row, and facts as plain text. */
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { setUi2 } from "../../lib/ui2";
import Featured from "../community/Featured";
import Discover from "./Discover";
import DiscoverCollections from "./DiscoverCollections";
import DiscoverMcp from "./DiscoverMcp";
import DiscoverTemplates from "./DiscoverTemplates";
import SkillStore from "./SkillStore";

const LOCAL = {
  registry: "npm",
  package: "@example/mcp",
  version: "latest",
  transport: "stdio",
  command: "npx",
  args: ["-y", "@example/mcp"],
};
const KEY = { name: "EXAMPLE_KEY", description: "Token.", secret: true };

function server(title: string, over: Record<string, unknown>) {
  return {
    slug: title.toLowerCase(),
    name: title,
    title,
    description: `${title} description.`,
    provider: "Example Inc",
    classification: "official",
    repository_url: null,
    remote: null,
    local: LOCAL,
    auth: { method: "none", note: null, env_vars: [] },
    ...over,
  };
}

const SERVERS = [
  server("Alpha", { auth: { method: "api_key", note: null, env_vars: [{ ...KEY, optional: false }] } }),
  server("Beta", { classification: "community", auth: { method: "api_key", note: null, env_vars: [{ ...KEY, optional: true }] } }),
  server("Gamma", { classification: "community" }),
];

const TEMPLATE = {
  name: "laravel",
  display_name: "Laravel API",
  description: "An API.",
  category: "Backend",
  tags: ["php", "rest"],
  skills: ["a", "b"],
  mcp_servers: ["x"],
  providers: [],
  agents: [],
  project_files: [],
};

const COLLECTION = {
  id: "c1",
  name: "Web starter",
  slug: "web-starter",
  description: "A set for web work.",
  author: { type: "local" },
  icon: null,
  tags: [],
  skills: [{ name: "a", display_name: "Skill A", description: "First.", source: "acme/skills", id: "acme/skills/a", kind: "github" }],
  mcp_servers: [],
  templates: [],
};

const FEATURED = {
  id: "f1",
  name: "Demo tool",
  type: "tool",
  description: "A short line.",
  about: "The whole story.",
  icon: null,
  author: { name: "Acme", url: "https://example.com" },
  creator: null,
  links: { website: null, github: null },
  marketplace_target: null,
  app_target: null,
  plugin_target: null,
  external_url: null,
  tags: [],
};

beforeEach(() => {
  setUi2(true);
  mockInvoke({
    search_discover_mcp: JSON.stringify(SERVERS),
    search_collections: "[]",
    list_bundled_templates: JSON.stringify([TEMPLATE]),
    search_bundled_templates: JSON.stringify([TEMPLATE]),
    get_templates: [],
    list_mcp_server_configs: ["gamma"],
    get_skills: [],
  });
});

afterEach(() => {
  act(() => setUi2(false));
  resetInvokeMock();
  localStorage.clear();
});

const cards = () => ["Alpha", "Beta", "Gamma"].filter((t) => screen.queryByText(t) !== null);

describe("Discover overview", () => {
  it("opens a catalogue from anywhere on its card, and shows its count", async () => {
    const onNavigate = vi.fn();
    render(<Discover onNavigate={onNavigate} />);
    fireEvent.click(await screen.findByRole("button", { name: /^MCP Servers\s*3/ }));
    expect(onNavigate).toHaveBeenCalledWith("discover-mcp");
    expect(screen.getAllByRole("button")).toHaveLength(4);
  });
});

describe("DiscoverMcp landing", () => {
  it("says how each server is used, and which are added", async () => {
    render(<DiscoverMcp />);
    const alpha = await screen.findByRole("button", { name: /^Alpha/ });
    expect(alpha).toHaveTextContent("Local · Needs sign-in");
    expect(screen.getByRole("button", { name: /^Beta/ })).toHaveTextContent("Local · Optional sign-in");
    expect(screen.getByRole("button", { name: /^Gamma/ })).toHaveTextContent("Added");
    expect(alpha).not.toHaveTextContent("Added");
  });

  it("filters by kind and by use in one row, and counts what is left", async () => {
    render(<DiscoverMcp />);
    await screen.findByText("Alpha");
    fireEvent.click(screen.getByRole("button", { name: "Community" }));
    expect(cards()).toEqual(["Beta", "Gamma"]);
    expect(screen.getByText("2 of 3")).toBeInTheDocument();

    const signIn = screen.getByRole("button", { name: "Needs sign-in" });
    fireEvent.click(signIn);
    expect(signIn).toHaveAttribute("aria-pressed", "true");
    expect(cards()).toEqual(["Beta"]);

    fireEvent.click(signIn);
    fireEvent.click(screen.getByRole("button", { name: "All" }));
    expect(cards()).toEqual(["Alpha", "Beta", "Gamma"]);
  });

  it("keeps the search when the look changes", async () => {
    render(<DiscoverMcp />);
    await screen.findByText("Alpha");
    fireEvent.change(screen.getByRole("textbox", { name: "Search servers" }), { target: { value: "gam" } });
    expect(cards()).toEqual(["Gamma"]);
    act(() => setUi2(false));
    expect(screen.getByRole("textbox")).toHaveValue("gam");
    expect(cards()).toEqual(["Gamma"]);
  });
});

it("lists what a template sets up as plain text", async () => {
  render(<DiscoverTemplates />);
  const card = await screen.findByRole("button", { name: /^Laravel API/ });
  expect(card).toHaveTextContent("2 skills · 1 server");
  expect(card).toHaveTextContent("php, rest");
});

it("keeps the number of templates in view while a search narrows them", async () => {
  const other = { ...TEMPLATE, name: "rails", display_name: "Rails API" };
  mockInvoke({
    list_bundled_templates: JSON.stringify([TEMPLATE, other]),
    search_bundled_templates: JSON.stringify([other]),
    get_templates: [],
  });
  render(<DiscoverTemplates />);
  await screen.findByRole("button", { name: /^Laravel API/ });
  fireEvent.change(screen.getByRole("textbox", { name: "Search templates" }), { target: { value: "rails" } });
  expect(await screen.findByText("1 of 2")).toBeInTheDocument();
});

describe("Opening an item", () => {
  it("opens a skill, and offers sample searches as plain buttons beside a link to skills.sh", async () => {
    mockInvoke({ get_skill_sources: "{}", get_skills: [], search_remote_skills: [], fetch_remote_skill_content: "# How to use it" });
    render(<SkillStore />);
    expect(screen.getByRole("link", { name: "skills.sh" })).toHaveAttribute("href", "https://skills.sh");
    expect(screen.getByText("Try").parentElement!.querySelector("[aria-pressed]")).toBeNull();

    fireEvent.click(screen.getAllByRole("button", { name: /installs/ })[0]);
    expect(await screen.findByText("How to use it")).toBeInTheDocument();
  });

  it("opens a collection", async () => {
    mockInvoke({ search_collections: JSON.stringify([COLLECTION]), get_skill_sources: "{}", list_mcp_server_configs: [] });
    render(<DiscoverCollections />);
    fireEvent.click(await screen.findByRole("button", { name: /^Web starter/ }));
    expect(await screen.findByText("Skill A")).toBeInTheDocument();
  });

  it("opens a featured item", async () => {
    mockInvoke({ get_featured_community: JSON.stringify([FEATURED]) });
    render(<Featured onNavigateToTab={() => {}} />);
    fireEvent.click(await screen.findByRole("button", { name: /Demo tool/ }));
    expect(await screen.findByText("The whole story.")).toBeInTheDocument();
  });
});

describe.each([
  ["old look", false],
  ["UI 2.0", true],
])("Item pages in the %s", (_name, ui2) => {
  beforeEach(() => act(() => setUi2(ui2)));

  const calls = (command: string) => invokeMock.mock.calls.filter(([c]) => c === command);

  it("adds a server from its page and offers the way back", async () => {
    mockInvoke({
      search_discover_mcp: JSON.stringify(SERVERS),
      list_mcp_server_configs: [],
      validate_mcp_server_config: { findings: [], docker_fix_available: false, remote_equivalent: null },
      save_mcp_server_config: null,
      get_skills: [],
    });
    render(<DiscoverMcp />);
    fireEvent.click(await screen.findByText("Alpha"));
    expect(await screen.findByRole("heading", { level: 1, name: "Alpha" })).toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: "Add to MCP Servers" })).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "Add to MCP Servers" }));
    await waitFor(() => expect(calls("save_mcp_server_config")).toHaveLength(1));
    expect(await screen.findByText(/Added to MCP Servers/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: ui2 ? "MCP Servers" : "Back to directory" }));
    expect(await screen.findByText("Gamma")).toBeInTheDocument();
  });

  it("asks for the address before it offers to add a server that needs one", async () => {
    const remote = { transport: "http", url: "https://<account>.example.com/mcp", headers: {} };
    mockInvoke({
      search_discover_mcp: JSON.stringify([server("Delta", { remote, local: null })]),
      list_mcp_server_configs: [],
      get_skills: [],
    });
    render(<DiscoverMcp />);
    fireEvent.click(await screen.findByText("Delta"));
    const add = await screen.findByRole("button", { name: "Add to MCP Servers" });
    expect(add).toBeDisabled();
    // The button follows the fields it depends on.
    const field = screen.getAllByRole("textbox")[0]!;
    expect(field.compareDocumentPosition(add) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("imports a template from its page", async () => {
    mockInvoke({
      list_bundled_templates: JSON.stringify([TEMPLATE]),
      get_templates: [],
      check_template_dependencies: JSON.stringify({ skills: [], missing_mcp_servers: [] }),
      import_bundled_template: null,
    });
    render(<DiscoverTemplates />);
    fireEvent.click(await screen.findByText("Laravel API"));
    fireEvent.click(await screen.findByRole("button", { name: "Import Template" }));
    await waitFor(() => expect(calls("import_bundled_template")).toHaveLength(1));
  });

  it("offers to import a skill once", async () => {
    const result = { id: "acme/skills/demo", name: "demo", source: "acme/skills", installs: 10 };
    mockInvoke({ get_skill_sources: "{}", get_skills: [], search_remote_skills: [], fetch_remote_skill_content: "# How to use it" });
    // The app clears the request once it is used, as this does.
    function Host() {
      const [request, setRequest] = useState<typeof result | null>(result);
      return <SkillStore initialSkillResult={request} onInitialSkillResultConsumed={() => setRequest(null)} />;
    }
    render(<Host />);
    expect(await screen.findByText("How to use it")).toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: /^Import/ })).toHaveLength(1);
  });

  it("keeps Import All and each skill's own Import on a collection", async () => {
    mockInvoke({ search_collections: JSON.stringify([COLLECTION]), get_skill_sources: "{}", list_mcp_server_configs: [] });
    render(<DiscoverCollections />);
    fireEvent.click(await screen.findByText("Web starter"));
    expect(await screen.findByRole("button", { name: "Import All" })).toHaveClass("bg-brand");
    expect(screen.getByRole("button", { name: "Import" }).classList.contains("bg-brand")).toBe(!ui2);
  });
});
