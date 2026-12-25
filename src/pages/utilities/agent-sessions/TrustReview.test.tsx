/** The folder review: agent settings and git together, and the project folder a worktree needs trusted with it. */
import { describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import "../../../test/tauriMock";
import { reviewFingerprint, type FolderTrust, type RepoSetting } from "../../../lib/agentSessions";
import { hook, scannedGit, sshSetting, untrustedFolder } from "../../../test/folderTrust";
import { TrustReview } from "./TrustReview";

const allow = (file: string, detail: string): RepoSetting => ({ file, kind: "allowedTool", detail, addedByAutomatic: false });
const show = (trust: FolderTrust) => render(<TrustReview trust={trust} busy={false} onTrust={vi.fn()} onCancel={vi.fn()} />);

describe("TrustReview", () => {
  it("lists agent settings and what git would run, and says a git change asks again", () => {
    show(untrustedFolder("/w", "s", { settings: [allow(".claude/settings.json", "Bash(ls)")], git: scannedGit("g", [sshSetting("ssh -i k")]) }));
    expect(screen.getByText("Bash(ls)")).toBeTruthy();
    expect(screen.getByText("core.sshCommand")).toBeTruthy();
    expect(screen.getByText("ssh -i k")).toBeTruthy();
    expect(screen.getByText(/asked once per folder.*asked again before git actions if its git settings or hooks change/s)).toBeTruthy();
    expect(screen.queryByRole("region", { name: "Project folder" })).toBeNull();
  });

  it("says why git could not be checked, and still offers trust", () => {
    show(untrustedFolder("/w", "s", { git: { state: "unavailable", reason: "Update git to 2.31." } }));
    expect(screen.getByText(/git actions stay read-only here.*Update git to 2\.31\./s)).toBeTruthy();
    expect((screen.getByRole("button", { name: "Trust and start" }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("says when the folder is in no repository", () => {
    show(untrustedFolder("/w", "s"));
    expect(screen.getByText("This folder is not in a git repository.")).toBeTruthy();
  });

  it("shows only what the project folder has beyond its worktree", () => {
    const shared = allow(".claude/settings.json", "Bash(ls)");
    show(
      untrustedFolder("/w", "s", {
        settings: [shared],
        git: scannedGit("g1", [hook("pre-commit")]),
        project: untrustedFolder("/p", "s2", {
          settings: [shared, allow(".claude/settings.local.json", "Bash(rm *)")],
          git: scannedGit("g2", [hook("pre-commit"), sshSetting("ssh -i k")]),
        }),
      }),
    );
    expect(screen.getByText("Trust this worktree and its project folder?")).toBeTruthy();
    const section = screen.getByRole("region", { name: "Project folder" });
    expect(within(section).getByText("/p")).toBeTruthy();
    expect(within(section).getByText("Bash(rm *)")).toBeTruthy();
    expect(within(section).getByText("ssh -i k")).toBeTruthy();
    expect(screen.getAllByText("Bash(ls)")).toHaveLength(1);
    expect(screen.getAllByText("pre-commit hook")).toHaveLength(1);
  });

  it("shows a project row again when its detail differs from the worktree's", () => {
    show(
      untrustedFolder("/w", "s", {
        git: scannedGit("g1", [sshSetting("ssh -i one")]),
        project: untrustedFolder("/p", "s", { git: scannedGit("g2", [sshSetting("ssh -i two")]) }),
      }),
    );
    expect(within(screen.getByRole("region", { name: "Project folder" })).getByText("ssh -i two")).toBeTruthy();
  });

  it("says when the project folder holds repositories but is none itself", () => {
    show(untrustedFolder("/w", "s", { git: scannedGit("g1"), project: untrustedFolder("/p", "s") }));
    const section = screen.getByRole("region", { name: "Project folder" });
    expect(within(section).getByText("This folder is not in a git repository.")).toBeTruthy();
    expect(within(section).queryByText("Only the project folder has these:")).toBeNull();
  });

  it("says so when the project folder adds nothing", () => {
    show(untrustedFolder("/w", "s", { git: scannedGit("g1"), project: untrustedFolder("/p", "s", { git: scannedGit("g1") }) }));
    expect(screen.getByText("It has no settings or hooks beyond those listed above.")).toBeTruthy();
    expect(screen.queryByText(/not the same as the worktree's/)).toBeNull();
  });

  it("names the files that differ when every row is the same", () => {
    const env: RepoSetting = { file: ".claude/settings.json", kind: "env", detail: "Sets FOO", addedByAutomatic: false };
    show(
      untrustedFolder("/w", "s1", {
        settings: [env],
        git: scannedGit("g"),
        project: untrustedFolder("/p", "s2", { settings: [env], git: scannedGit("g") }),
        projectDiffers: [".claude/settings.json", ".codex/rules/a.rules"],
      }),
    );
    const section = screen.getByRole("region", { name: "Project folder" });
    expect(within(section).getByText(/agent settings are not the same as the worktree's.*open the files to compare/s)).toBeTruthy();
    expect(within(section).getByText(".claude/settings.json, .codex/rules/a.rules")).toBeTruthy();
    expect(within(section).queryByText(/git settings or hooks are not the same/)).toBeNull();
    expect(within(section).queryByText(/no settings or hooks beyond/)).toBeNull();
  });

  it("says that git differs when every row is the same", () => {
    const git = (print: string) => scannedGit(print, [hook("pre-commit")]);
    show(untrustedFolder("/w", "s", { git: git("g1"), project: untrustedFolder("/p", "s", { git: git("g2") }) }));
    const section = screen.getByRole("region", { name: "Project folder" });
    expect(within(section).getByText(/git settings or hooks are not the same as the worktree's/)).toBeTruthy();
    expect(within(section).queryByText(/agent settings are not the same/)).toBeNull();
    expect(within(section).queryByText(/no settings or hooks beyond/)).toBeNull();
  });
});

describe("reviewFingerprint", () => {
  it("changes with the settings, git, git state and project folder", () => {
    const base = untrustedFolder("/w", "s", { git: scannedGit("g") });
    const others: FolderTrust[] = [
      { ...base, fingerprint: "s2" },
      { ...base, git: scannedGit("g2") },
      { ...base, git: { state: "noRepository" } },
      { ...base, git: { state: "unavailable", reason: "x" } },
      { ...base, project: untrustedFolder("/p", "p") },
      { ...base, project: untrustedFolder("/p", "p", { git: scannedGit("g") }) },
    ];
    const prints = [base, ...others].map(reviewFingerprint);
    expect(new Set(prints).size).toBe(prints.length);
    expect(reviewFingerprint({ ...base })).toBe(prints[0]);
  });
});
