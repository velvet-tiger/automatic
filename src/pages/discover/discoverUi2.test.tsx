/** The Discover pages in UI 2.0: whole-card buttons, one filter row, and facts as plain text. */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { mockInvoke, resetInvokeMock } from "../../test/tauriMock";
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
