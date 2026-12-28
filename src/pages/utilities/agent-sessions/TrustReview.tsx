/**
 * The review a user accepts before a session starts in a folder: the
 * folder's own agent settings and what its git repository would run. One
 * answer covers both. Its lists are shared with the orchestrator's trust
 * panel and the Git area's notice.
 */
import { Loader2, ShieldAlert } from "lucide-react";
import {
  settingFiles,
  settingLabel,
  sortTrustSettings,
  type FolderGit,
  type FolderTrust,
  type RepoSetting,
  type SetFolderTrust,
  type SettingTone,
} from "../../../lib/agentSessions";
import type { GitTrustItem } from "../../../lib/gitTrust";
import { displayKey, localRemotesText } from "../../workspace/projects/git/writeLogic";

const TONE_CLASS: Record<SettingTone, string> = {
  danger: "text-danger",
  warning: "text-warning",
  neutral: "text-text-muted",
};

/**
 * Ask the user to trust a folder, listing what its own settings and git do.
 * When `trust` carries the worktree's project folder, that is shown and
 * trusted too, and the review says what only the project folder has.
 */
export function TrustReview({
  trust,
  busy,
  onTrust,
  onCancel,
}: {
  trust: FolderTrust;
  busy: boolean;
  onTrust: () => void;
  onCancel: () => void;
}) {
  return (
    <div className="rounded-lg border border-border-strong/40 ui2:border-line bg-bg-input p-4 space-y-3">
      <div className="flex items-center gap-2 text-[13px] font-medium text-text-base">
        <ShieldAlert size={15} className="text-warning" />
        {trust.project ? "Trust this worktree and its project folder?" : "Trust this folder?"}
      </div>
      <p className="text-[12px] text-text-muted">
        The agent applies the folder's own settings as soon as it starts. Git actions in Automatic, such as commit, run
        the repository's own hooks and settings. Trust it only if you trust everyone who can change it.
      </p>
      <p className="font-mono text-[11px] text-text-muted break-all">{trust.folder}</p>
      <TrustSettingsList settings={trust.settings} />
      <FolderGitList git={trust.git} />
      {trust.project && <ProjectFolderReview worktree={trust} project={trust.project} />}
      <p className="text-[11px] text-text-muted">
        You are asked once per folder on this computer. You are asked again before git actions if its git settings or
        hooks change.
      </p>

      <ReviewButtons label="Trust and start" busy={busy} onTrust={onTrust} onCancel={onCancel} />
    </div>
  );
}

/**
 * Ask the user to trust the folders of a session that works on several
 * repositories. Each folder has its own section, and one answer covers the
 * ones shown. `action` says what happens next, such as "Trust and start".
 */
export function SetTrustReview({
  folders,
  busy,
  action = "Trust and start",
  onTrust,
  onCancel,
}: {
  folders: readonly SetFolderTrust[];
  busy: boolean;
  action?: string;
  onTrust: () => void;
  onCancel: () => void;
}) {
  return (
    <div className="rounded-lg border border-border-strong/40 ui2:border-line bg-bg-input p-4 space-y-3">
      <div className="flex items-center gap-2 text-[13px] font-medium text-text-base">
        <ShieldAlert size={15} className="text-warning" />
        {folders.length === 1 ? "Trust this folder?" : `Trust these ${folders.length} folders?`}
      </div>
      <p className="text-[12px] text-text-muted">
        The agent applies a folder's own settings when it works there. Git actions in Automatic, such as commit, run each
        repository's own hooks and settings. Trust them only if you trust everyone who can change them.
      </p>
      {folders.map(({ repository, trust }) => (
        <section
          key={repository ?? ""}
          aria-label={repository ?? "Session folder"}
          className="space-y-3 border-t border-border-strong/40 ui2:border-line pt-3"
        >
          <h3 className="text-[12px] font-medium text-text-base">{repository ?? "Session folder"}</h3>
          <p className="font-mono text-[11px] text-text-muted break-all">{trust.folder}</p>
          <TrustSettingsList settings={trust.settings} />
          <FolderGitList git={trust.git} />
          {trust.project && <ProjectFolderReview worktree={trust} project={trust.project} />}
        </section>
      ))}
      <p className="text-[11px] text-text-muted">
        You are asked once per folder on this computer. Trusting one repository does not trust another.
      </p>
      <ReviewButtons label={action} busy={busy} onTrust={onTrust} onCancel={onCancel} />
    </div>
  );
}

/** The two answers to a trust review. */
function ReviewButtons({ label, busy, onTrust, onCancel }: { label: string; busy: boolean; onTrust: () => void; onCancel: () => void }) {
  return (
    <div className="flex justify-end gap-2">
      <button
        onClick={onCancel}
        disabled={busy}
        className="px-3 py-1.5 rounded-md text-[12px] border border-border-strong/40 ui2:border-line text-text-base hover:bg-surface-hover"
      >
        Cancel
      </button>
      <button
        onClick={onTrust}
        disabled={busy}
        className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] bg-brand hover:bg-brand-hover text-white disabled:opacity-40"
      >
        {busy && <Loader2 size={12} className="animate-spin" />}
        {label}
      </button>
    </div>
  );
}

/** The rows of `rows` that `shown` does not have. */
function onlyIn<T>(rows: readonly T[], shown: readonly T[], keyOf: (row: T) => string): T[] {
  const known = new Set(shown.map(keyOf));
  return rows.filter((row) => !known.has(keyOf(row)));
}

const settingKey = (s: RepoSetting) => JSON.stringify([s.file, s.kind, s.detail, s.addedByAutomatic]);
const gitItemKey = (i: GitTrustItem) => JSON.stringify([i.kind, i.name, i.detail, i.submodule]);

/**
 * What `project`'s git shows that `worktree`'s, listed above it, does not.
 * Null when there is nothing more to show.
 */
function projectGitAdds(project: FolderGit | null, worktree: FolderGit | null): FolderGit | null {
  if (project?.state === "unavailable" && worktree?.state === "unavailable" && project.reason === worktree.reason) return null;
  if (project?.state !== "scanned" || worktree?.state !== "scanned") return project;
  const items = onlyIn(project.scan.items, worktree.scan.items, gitItemKey);
  const localRemotes = onlyIn(project.scan.localRemotes, worktree.scan.localRemotes, (r) => JSON.stringify([r.name, r.path]));
  if (items.length === 0 && localRemotes.length === 0) return null;
  return { state: "scanned", scan: { ...project.scan, items, localRemotes } };
}

/** The project folder of the worktree under review, and what only it has. */
function ProjectFolderReview({ worktree, project }: { worktree: FolderTrust; project: FolderTrust }) {
  const settings = onlyIn(project.settings, worktree.settings, settingKey);
  const git = projectGitAdds(project.git, worktree.git);
  const adds = settings.length > 0 || (git?.state === "scanned" && git.scan.items.length > 0);
  // The rows leave out values and file contents, so only the fingerprints
  // can say that two folders are the same.
  const settingsDiffer = project.fingerprint !== worktree.fingerprint;
  const gitDiffers =
    project.git?.state === "scanned" && worktree.git?.state === "scanned" && project.git.scan.fingerprint !== worktree.git.scan.fingerprint;
  return (
    <section aria-label="Project folder" className="space-y-3 border-t border-border-strong/40 ui2:border-line pt-3">
      <p className="text-[12px] text-text-base">
        The project folder is not trusted yet either, so this review covers both. New worktrees with the same settings
        then start without another review.
      </p>
      <p className="font-mono text-[11px] text-text-muted break-all">{project.folder}</p>
      {settingsDiffer && (
        <p className="text-[12px] text-warning break-words">
          Its agent settings are not the same as the worktree's
          {worktree.projectDiffers.length > 0 && <>. These files differ: <span className="font-mono text-[11px]">{worktree.projectDiffers.join(", ")}</span></>}
          . This review does not show every value in them, so open the files to compare them.
        </p>
      )}
      {gitDiffers && (
        <p className="text-[12px] text-warning">
          Its git settings or hooks are not the same as the worktree's. This review does not show what is inside a hook,
          or a password in an address.
        </p>
      )}
      {settings.length === 0 && git === null ? (
        !settingsDiffer &&
        !gitDiffers && (
          <p className="text-[12px] text-text-base">It has no settings or hooks beyond those listed above.</p>
        )
      ) : (
        <>
          {adds && <p className="text-[12px] text-text-base">Only the project folder has these:</p>}
          {settings.length > 0 && <TrustSettingsList settings={settings} />}
          {git !== null && <FolderGitList git={git} />}
        </>
      )}
    </section>
  );
}

/** What a folder's own agent settings do, riskiest first, and the files they came from. */
export function TrustSettingsList({ settings }: { settings: RepoSetting[] }) {
  if (settings.length === 0) {
    return <p className="text-[12px] text-text-base">This folder has no agent settings of its own.</p>;
  }
  return (
    <>
      <div className="rounded-md border border-border-strong/40 ui2:border-line divide-y divide-border-strong/40 ui2:divide-line max-h-72 overflow-y-auto custom-scrollbar">
        {sortTrustSettings(settings).map((setting, i) => (
          <SettingRow key={i} setting={setting} />
        ))}
      </div>
      <p className="text-[11px] text-text-muted">From {settingFiles(settings).join(", ")}.</p>
    </>
  );
}

function SettingRow({ setting }: { setting: RepoSetting }) {
  const { label, tone } = settingLabel(setting.kind);
  return (
    <div className="flex gap-3 px-3 py-1.5 text-[12px]">
      <span className={`shrink-0 w-[120px] ${TONE_CLASS[tone]}`}>{label}</span>
      <span className="font-mono text-[11px] text-text-base break-all">
        {setting.detail}
        {setting.addedByAutomatic && (
          <span className="ml-2 font-sans text-text-muted">(marked as written by Automatic)</span>
        )}
      </span>
    </div>
  );
}

/** What git would run in a folder under review, or why that is not known. Nothing when it was not read. */
export function FolderGitList({ git }: { git: FolderGit | null }) {
  switch (git?.state) {
    case undefined:
      return null;
    case "noRepository":
      return <p className="text-[12px] text-text-base">This folder is not in a git repository.</p>;
    case "unavailable":
      return (
        <p className="text-[12px] text-warning break-words">
          Automatic could not check this folder's git repository, so git actions stay read-only here. Sessions can still
          start. {git.reason}
        </p>
      );
    case "scanned": {
      const remotes = localRemotesText(git.scan.localRemotes);
      return (
        <div className="space-y-2">
          <GitItemList items={git.scan.items} hooksPath={git.scan.hooksPath} truncated={git.scan.hooksTruncated} />
          {remotes !== null && <p className="text-[11px] text-text-muted break-words">{remotes}</p>}
        </div>
      );
    }
  }
}

/** The repository's settings and hooks that git actions would run. */
export function GitItemList({ items, hooksPath, truncated }: { items: GitTrustItem[]; hooksPath: string; truncated: boolean }) {
  if (items.length === 0) {
    return (
      <p className="text-[12px] text-text-base">
        Neither this repository nor its submodules set anything of their own that runs a program. Git runs with your own git settings and hooks.
      </p>
    );
  }
  return (
    <div>
      <ul aria-label="What git would run" className="rounded-md border border-border-strong/40 ui2:border-line divide-y divide-border-strong/40 ui2:divide-line max-h-60 overflow-y-auto custom-scrollbar bg-bg-input">
        {items.map((item, i) => (
          <li key={i} className="flex gap-3 px-3 py-1.5 text-[12px]">
            <span className={`shrink-0 w-[160px] font-mono break-all ${item.risky ? "text-warning" : "text-text-base"}`}>
              {item.kind === "hook" ? `${item.name} hook` : displayKey(item.name)}
              {item.submodule !== null && <span className="block font-sans text-[11px] text-text-muted">in submodule {item.submodule}</span>}
            </span>
            <span className="font-mono text-[11px] text-text-base break-all">{item.detail}</span>
          </li>
        ))}
      </ul>
      <p className="mt-1 text-[11px] text-text-muted">
        Settings that can run a program or send traffic elsewhere show first, in orange. Hooks from {hooksPath}
        {truncated ? ". There are more hooks than show here." : "."}
      </p>
    </div>
  );
}
