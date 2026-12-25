/** Folder reviews as the backend sends them, for tests. */
import type { FolderGit, FolderTrust } from "../lib/agentSessions";
import type { GitTrustItem } from "../lib/gitTrust";

export const NO_REPOSITORY: FolderGit = { state: "noRepository" };

export const sshSetting = (detail: string): GitTrustItem => ({
  kind: "setting",
  name: "core.sshcommand",
  detail,
  submodule: null,
  risky: true,
});

export const hook = (name: string): GitTrustItem => ({
  kind: "hook",
  name,
  detail: `/repo/.git/hooks/${name}`,
  submodule: null,
  risky: true,
});

/** A repository that could be scanned, with `items` to run. */
export function scannedGit(fingerprint: string, items: GitTrustItem[] = []): FolderGit {
  return {
    state: "scanned",
    scan: { items, hooksTruncated: false, untrustable: null, hooksPath: "/repo/.git/hooks", submodules: 0, localRemotes: [], fingerprint },
  };
}

/** An untrusted folder with no settings, in no repository, unless `over` says so. */
export function untrustedFolder(folder: string, fingerprint: string, over: Partial<FolderTrust> = {}): FolderTrust {
  return { folder, trusted: false, settings: [], fingerprint, git: NO_REPOSITORY, project: null, projectDiffers: [], ...over };
}
