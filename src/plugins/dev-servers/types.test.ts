import { describe, expect, it } from "vitest";
import {
  PACKAGE_MANAGERS,
  applyDetectedPackageManager,
  describeServerCommand,
  describeServerDetails,
  packageManagerBadge,
  packageManagerLabel,
  scriptFieldExample,
  scriptFieldHint,
  scriptFieldLabel,
  scriptRequiredMessage,
  serverDisplayName,
  suggestedServerName,
  suggestionSource,
  type PackageManager,
} from "./types";

describe("describeServerCommand", () => {
  it("shows a package manager script as the command it runs", () => {
    expect(describeServerCommand({ package_manager: "pnpm", script: "dev" })).toBe("pnpm run dev");
  });

  // `types.rs` checks the same command lines.
  it.each<[PackageManager, string, string]>([
    ["npm", "dev", "npm run dev"],
    ["pnpm", "dev", "pnpm run dev"],
    ["yarn", "dev", "yarn run dev"],
    ["bun", "dev", "bun run dev"],
    ["deno", "dev", "deno task dev"],
    ["make", "serve", "make serve"],
    ["just", "serve", "just serve"],
    ["task", "web:dev", "task web:dev"],
    ["composer", "dev", "composer run dev"],
    ["cargo", "run --bin api", "cargo run --bin api"],
    ["uv", "uvicorn app:app --reload", "uv run uvicorn app:app --reload"],
    ["poetry", "flask --app 'my app' run", "poetry run flask --app 'my app' run"],
  ])("shows a %s server as the command it runs", (package_manager, script, command) => {
    expect(describeServerCommand({ package_manager, script })).toBe(command);
  });

  it("shows a custom command as typed", () => {
    expect(describeServerCommand({ package_manager: "command", script: "make serve" })).toBe("make serve");
  });
});

describe("packageManagerLabel", () => {
  it("names the custom command choice and keeps package manager names", () => {
    expect(packageManagerLabel("command")).toBe("Custom command");
    expect(packageManagerLabel("yarn")).toBe("yarn");
  });
});

describe("packageManagerBadge", () => {
  it("tags a custom command as custom", () => {
    expect(packageManagerBadge("command")).toBe("custom");
    expect(packageManagerBadge("npm")).toBe("npm");
  });
});

describe("applyDetectedPackageManager", () => {
  it("keeps a runner the user chose", () => {
    expect(applyDetectedPackageManager("command", "pnpm", true)).toBe("command");
    expect(applyDetectedPackageManager("npm", "make", true)).toBe("npm");
  });

  it("takes the detected runner otherwise", () => {
    expect(applyDetectedPackageManager("npm", "yarn", false)).toBe("yarn");
    expect(applyDetectedPackageManager("npm", null, false)).toBe("npm");
  });
});

describe("the script field", () => {
  it("is named after what each runner starts", () => {
    expect(PACKAGE_MANAGERS.map((pm) => [pm, scriptFieldLabel(pm)])).toEqual([
      ["npm", "Script"],
      ["pnpm", "Script"],
      ["yarn", "Script"],
      ["bun", "Script"],
      ["deno", "Script"],
      ["make", "Target"],
      ["just", "Recipe"],
      ["task", "Task"],
      ["composer", "Script"],
      ["cargo", "Arguments"],
      ["uv", "Arguments"],
      ["poetry", "Arguments"],
      ["command", "Command"],
    ]);
  });

  it("has a matching hint, example and required message", () => {
    expect(scriptFieldHint("npm")).toBeNull();
    expect(scriptFieldHint("uv")).toBe("passed to uv run");
    expect(scriptFieldExample("cargo")).toBe("run --bin api");
    expect(scriptRequiredMessage("make")).toBe("Target is required.");
    expect(scriptRequiredMessage("cargo")).toBe("Arguments are required.");
  });
});

describe("suggestions", () => {
  it("name the file they came from", () => {
    expect(suggestionSource("bun")).toBe("package.json");
    expect(suggestionSource("make")).toBe("the Makefile");
    expect(suggestionSource("command")).toBeNull();
  });

  it("leave the name blank when the script is only arguments", () => {
    expect(suggestedServerName("make", "serve")).toBe("serve");
    expect(suggestedServerName("cargo", "run --bin api")).toBe("");
  });
});

describe("serverDisplayName", () => {
  it("uses the server's own name when it has one", () => {
    expect(serverDisplayName({ name: " web ", package_manager: "npm", script: "dev" })).toBe("web");
  });

  it("falls back to the command line when the name is blank", () => {
    expect(serverDisplayName({ name: "", package_manager: "npm", script: "dev" })).toBe("npm run dev");
    expect(serverDisplayName({ name: "  ", package_manager: "command", script: "make serve" })).toBe("make serve");
  });
});

describe("describeServerDetails", () => {
  const base = { package_manager: "npm" as const, script: "dev", subdirectory: "apps/web" };

  it("shows the command, subdirectory and pid for a named server", () => {
    expect(describeServerDetails({ ...base, name: "web" }, 42)).toBe("npm run dev — apps/web — pid 42");
  });

  it("leaves out the command when the name already is the command", () => {
    expect(describeServerDetails({ ...base, name: "npm run dev" }, 42)).toBe("apps/web — pid 42");
    expect(describeServerDetails({ ...base, name: "npm run dev", subdirectory: "" })).toBe("");
  });

  it("names the session worktree a running server runs in", () => {
    const server = { ...base, name: "web", checkout: "/work/shop/.automatic/worktrees/session-1" };
    expect(describeServerDetails(server, 42)).toBe("npm run dev — apps/web — worktree session-1 — pid 42");
    expect(describeServerDetails(server)).toBe("npm run dev — apps/web");
    expect(describeServerDetails({ ...server, checkout: "/work/shop" }, 42)).toBe("npm run dev — apps/web — pid 42");
  });
});
