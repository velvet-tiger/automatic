import { describe, expect, it } from "vitest";
import {
  applyDetectedPackageManager,
  describeServerCommand,
  describeServerDetails,
  packageManagerBadge,
  packageManagerLabel,
  serverDisplayName,
} from "./types";

describe("describeServerCommand", () => {
  it("shows a package manager script as the command it runs", () => {
    expect(describeServerCommand({ package_manager: "pnpm", script: "dev" })).toBe("pnpm run dev");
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
  it("keeps a custom command when a lockfile is detected", () => {
    expect(applyDetectedPackageManager("command", "pnpm")).toBe("command");
  });

  it("takes the detected package manager otherwise", () => {
    expect(applyDetectedPackageManager("npm", "yarn")).toBe("yarn");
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
});
