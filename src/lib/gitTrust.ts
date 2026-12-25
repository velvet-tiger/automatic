/** What git would run in a repository, as the backend's `GitTrustScan` sends it. */

/** A repository-scope git setting or hook file that git actions would run. */
export interface GitTrustItem {
  kind: "setting" | "hook";
  /** The setting, such as `core.sshcommand`, or the hook's file name. */
  name: string;
  /** The setting's value, or the hook file's path. */
  detail: string;
  /** The submodule's path when the setting or hook is a submodule's. */
  submodule: string | null;
  /** Known to run a program, read other files or send traffic elsewhere. Shown first. */
  risky: boolean;
}

/** A remote whose address is a folder on this computer. */
export interface LocalRemote {
  name: string;
  path: string;
}

export interface GitTrustScan {
  items: GitTrustItem[];
  hooksTruncated: boolean;
  /** Why git actions can never run here, such as a hook too large to check. */
  untrustable: string | null;
  hooksPath: string;
  /** Submodule git folders the scan read. */
  submodules: number;
  /** Remotes that are folders on this computer. */
  localRemotes: LocalRemote[];
  /** Sent back unchanged to trust the folder. */
  fingerprint: string;
}
