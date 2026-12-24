import { describe, it, expect, beforeEach } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import Profiles from "./Profiles";
import { setLanguage, useLanguage } from "../../lib/i18n";

describe("Profiles (smoke)", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({
      get_project_profiles: [],
      get_recently_added_items: [],
      list_agents: [],
      get_subagents: [],
      get_user_commands: [],
      get_hooks: [],
      get_skills: [],
      list_mcp_server_configs: [],
      get_rules: [],
      get_project_summaries: [],
    });
  });

  it("renders the empty state without throwing", async () => {
    render(<Profiles />);
    await waitFor(() => {
      expect(screen.getByText(/No profiles yet/i)).toBeInTheDocument();
    });
  });

  it("lists profiles with their summary", async () => {
    mockInvoke({
      get_project_profiles: ["baseline"],
      read_project_profile: JSON.stringify({
        name: "baseline",
        description: "Shared baseline",
        skills: ["react"],
        mcp_servers: [],
        providers: [],
        agents: [],
        rules: ["automatic-process", "automatic-prose"],
      }),
      get_recently_added_items: [],
      list_agents: [],
      get_subagents: [],
      get_user_commands: [],
      get_hooks: [],
      get_skills: [],
      list_mcp_server_configs: [],
      get_rules: [],
      get_project_summaries: [],
    });
    render(<Profiles />);
    await waitFor(() => {
      expect(screen.getByText("baseline")).toBeInTheDocument();
      expect(screen.getByText("1 skill · 2 rules")).toBeInTheDocument();
    });
  });

  it("keeps a profile draft and Codex option values across language changes", async () => {
    function Editor() {
      useLanguage();
      return <Profiles />;
    }
    mockInvoke({
      get_project_profiles: ["Projects"],
      read_project_profile: JSON.stringify({ name: "Projects", skills: ["test"] }),
      list_codex_plugins: { "game@local": false },
      get_projects_referencing_profile: [], get_groups_referencing_profile: [],
    });
    const view = render(<Editor />);
    try {
      fireEvent.click(await screen.findByText("Projects"));
      fireEvent.click(await screen.findByText(/Codex plugins/));
      const plugin = await screen.findByLabelText("game@local");
      fireEvent.change(plugin, { target: { value: "on" } });
      const description = screen.getByPlaceholderText(/What is this profile for/);
      fireEvent.change(description, { target: { value: "Save" } });
      act(() => setLanguage("zh-CN"));
      expect(screen.getByLabelText("game@local")).toHaveValue("on");
      expect(plugin).toHaveDisplayValue("开启");
      expect(screen.getByRole("columnheader", { name: "名称" })).toBeInTheDocument();
      expect(screen.getByPlaceholderText(/这套环境配置/)).toHaveValue("Save");
      expect(screen.getAllByText("Projects").length).toBeGreaterThan(0);
      expect(invokeMock.mock.calls.some(([cmd]) => cmd === "save_project_profile")).toBe(false);
    } finally {
      view.unmount();
      setLanguage("en");
    }
  });

  it("saves explicit Codex plugin choices and clears inherited ones", async () => {
    mockInvoke({
      get_project_profiles: ["game"],
      read_project_profile: JSON.stringify({
        name: "game", codex_plugins: { "old@local": true }, skills: ["test"],
      }),
      list_codex_plugins: { "game@local": false, "docs@local": true },
      get_projects_referencing_profile: [], get_groups_referencing_profile: [],
    });
    render(<Profiles />);
    fireEvent.click(await screen.findByText("game"));
    fireEvent.click(await screen.findByText(/Codex plugins · 1 override/));
    expect(await screen.findByLabelText("old@local")).toHaveValue("on");
    for (const [id, value] of [["game@local", "on"], ["docs@local", "off"], ["old@local", "inherit"]]) {
      fireEvent.change(await screen.findByLabelText(id), { target: { value } });
    }
    fireEvent.click(screen.getByRole("button", { name: /Save/ }));
    await waitFor(() => {
      const save = invokeMock.mock.calls.find(([cmd]) => cmd === "save_project_profile");
      expect(save).toBeDefined();
      expect(JSON.parse((save![1] as { data: string }).data)).toMatchObject({
        codex_plugins: { "game@local": true, "docs@local": false }, skills: ["test"],
      });
      expect((save![1] as { data: string }).data).not.toContain("old@local");
    });
  });

  it("adds a context in the editor and saves it with the profile's other fields", async () => {
    mockInvoke({
      get_project_profiles: ["baseline"],
      read_project_profile: JSON.stringify({
        name: "baseline",
        description: "",
        skills: [],
        mcp_servers: [],
        providers: [],
        agents: [],
        contexts: ["standards"],
        future_field: { kept: true },
      }),
      list_contexts: [
        { slug: "standards", display_name: "Coding standards", description: "", location: "local", sources: [] },
        { slug: "product", display_name: "Product docs", description: "", location: "local", sources: [] },
      ],
      get_recently_added_items: [],
      list_agents: [],
      get_subagents: [],
      get_user_commands: [],
      get_hooks: [],
      get_skills: [],
      list_mcp_server_configs: [],
      get_rules: [],
      get_project_summaries: [],
      get_projects_referencing_profile: [],
      get_groups_referencing_profile: [],
    });
    render(<Profiles />);
    await waitFor(() => expect(screen.getByText("1 context")).toBeInTheDocument());

    fireEvent.click(screen.getByText("baseline"));
    const product = await screen.findByRole("button", { name: /Product docs/ });
    expect(screen.getByRole("button", { name: /Coding standards/ })).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(product);
    fireEvent.click(await screen.findByRole("button", { name: /Save/ }));

    await waitFor(() => {
      const save = invokeMock.mock.calls.find(([cmd]) => cmd === "save_project_profile");
      expect(save).toBeDefined();
      const saved = JSON.parse((save![1] as { data: string }).data);
      expect(saved.contexts).toEqual(["standards", "product"]);
      expect(saved.future_field).toEqual({ kept: true });
    });
  });
});
