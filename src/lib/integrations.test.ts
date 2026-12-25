import { describe, expect, it } from "vitest";
import { account, connectionStatus, integration } from "../test/integrationFixtures";
import {
  accountServerTitles,
  accountToShow,
  freeAccountName,
  isAdded,
  joinWords,
  matchesIntegrationSearch,
  needsAccount,
  needsSignInAgain,
  partFacts,
  permissionInWords,
  readableName,
  serverHost,
  withLiveStatus,
} from "./integrations";

describe("integrations", () => {
  it("counts an integration as added once it has an account, a project, or needs neither", () => {
    expect(isAdded(integration())).toBe(false);
    expect(isAdded(integration({ connections: [account("a", "Work")] }))).toBe(true);
    expect(isAdded(integration({ projects: [{ name: "web", local_key: "w", connection_id: null }] }))).toBe(true);
    expect(isAdded(integration({ sign_in: [] }))).toBe(true);
    expect(needsAccount(integration({ sign_in: [{ method: "none", scopes: null }] }))).toBe(false);
  });

  it("titles the servers it created, and leaves the user's own names alone", () => {
    const mine = account("b", "Side", { server: "my-linear", adopted: true });
    const items = [integration({ connections: [account("a", "Work", { server: "linear-work-91aaa57e" }), mine] })];
    expect([...accountServerTitles(items)]).toEqual([["linear-work-91aaa57e", "Linear: Work"]]);
  });

  it("describes what is included, leaving out empty kinds", () => {
    const skills = [{ name: "a", description: "" }, { name: "b", description: "" }];
    expect(partFacts(integration({ skills }))).toEqual(["1 MCP server", "2 skills"]);
    expect(partFacts(integration({ skills: [], rules: ["r"] }))).toEqual(["1 MCP server", "1 rule"]);
  });

  it("asks for a new sign-in only where one helps", () => {
    for (const state of ["sign_in_needed", "token_expired", "token_rejected"] as const) {
      expect(needsSignInAgain(connectionStatus(state))).toBe(true);
    }
    for (const state of ["signed_in", "api_key", "open", "unreachable", "check_failed"] as const) {
      expect(needsSignInAgain(connectionStatus(state))).toBe(false);
    }
  });

  it("shows the account that needs a sign-in before any other", () => {
    const good = account("a", "Good");
    const down = account("b", "Down", { status: connectionStatus("unreachable") });
    const expired = account("c", "Expired", { status: connectionStatus("token_expired") });
    expect(accountToShow([good, down, expired])).toBe(expired);
    expect(accountToShow([good, down])).toBe(down);
    expect(accountToShow([good])).toBe(good);
    expect(accountToShow([])).toBeUndefined();
  });

  it("puts a live result over the listed status", () => {
    const item = integration({ connections: [account("a", "Work"), account("b", "Home")] });
    const [live] = withLiveStatus([item], { "server-a": connectionStatus("token_expired") });
    expect(live!.connections.map((c) => c.status.state)).toEqual(["token_expired", "signed_in"]);
  });

  it("numbers a repeated account name, ignoring case", () => {
    expect(freeAccountName("My account", [])).toBe("My account");
    expect(freeAccountName("My account", [account("a", "my ACCOUNT"), account("b", "My account 2")])).toBe("My account 3");
  });

  it("words names and lists for reading", () => {
    expect(readableName("linear-basic_rules")).toBe("Linear basic rules");
    expect(joinWords(["a"])).toBe("a");
    expect(joinWords(["a", "b", "c"])).toBe("a, b and c");
  });

  it("searches name, category and description", () => {
    expect(matchesIntegrationSearch(integration(), " LIN ")).toBe(true);
    expect(matchesIntegrationSearch(integration(), "planning")).toBe(true);
    expect(matchesIntegrationSearch(integration(), "sentry")).toBe(false);
  });
});

describe("what a sign-in gives access to", () => {
  it.each([
    ["user-details.read", "Read user details"],
    ["read:org", "Read org"],
    ["issues:create", "Create issues"],
    ["write", "Write"],
    ["offline_access", "Stay signed in"],
    ["repo", "Repo"],
  ])("puts %s in words", (scope, words) => {
    expect(permissionInWords(scope)).toBe(words);
  });

  it("shows the real host of a server", () => {
    const at = (url: string) => serverHost({ name: "x", url, needs_sign_in: true });
    expect(at("https://mcp.linear.app@evil.example:8443/mcp")).toBe("evil.example:8443");
    expect(at("https://mcp.lіnear.app/mcp")).toMatch(/^mcp\.xn--/);
    expect(at("not a url")).toBe("not a url");
  });
});
