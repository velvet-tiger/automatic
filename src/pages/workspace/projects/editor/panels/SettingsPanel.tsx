import { uiText } from "../../../../../lib/i18n";
// Extracted verbatim from ProjectEditor.tsx (Phase 2E — behavior-preserving).

import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Archive, Copy, Layers, Lock } from "lucide-react";
import { AutoCommitProjectSetting } from "../../../../../components/AutoCommitSetting";
import { RulesFolderProjectSetting } from "../../../../../components/RulesFolderSetting";
import type { ArchiveChange, Project } from "../../types";
import { SettingSwitch } from "../SettingSwitch";
import { MergeBranchCard } from "./MergeBranchCard";
import { WritableFoldersCard } from "./WritableFoldersCard";

interface SettingsPanelProps {
  project: Project;
  setProject: (next: Project) => void;
  setDirty: (v: boolean) => void;
  /**
   * Turn read-only mode on or off on this machine. Takes effect at once,
   * outside the normal save, because a read-only project is never saved.
   */
  onReadOnlyChange: (readOnly: boolean) => Promise<void>;
  /**
   * Called after the project was archived or unarchived on this machine,
   * which takes effect at once, outside the normal save. `missing` lists
   * the items ("kind name") an unarchived project names that the library no
   * longer has. Without it, the Archive card is not shown.
   */
  onArchivedChanged?: (missing: string[]) => Promise<void>;
  /**
   * The editor holds edits not yet saved. Turning read-only on, and
   * archiving or unarchiving, reload the project and would drop them, so
   * they wait until the edits are saved.
   */
  hasUnsavedChanges?: boolean;
  /** local_key of the open project, or null while it is being created. */
  projectKey?: string | null;
  /** Reload this checkout's own settings and the notices, after a change saved at once. */
  onCheckoutChanged?: () => Promise<void>;
  onNavigateToGroup?: (groupName: string) => void;
  /** Changes whenever the problems check reports again. */
  checksVersion?: unknown;
}

export function SettingsPanel({
  project,
  setProject,
  setDirty,
  onReadOnlyChange,
  onArchivedChanged,
  hasUnsavedChanges = false,
  projectKey = null,
  onCheckoutChanged,
  onNavigateToGroup,
  checksVersion,
}: SettingsPanelProps) {
  const ownReadOnly = project.local_read_only === true;
  const inheritedFrom = project.read_only_owner;
  // Read-only here, on its own or through a read-only parent folder.
  const readOnly = ownReadOnly || Boolean(inheritedFrom);
  const hasFolder = Boolean(project.directory);
  // Turning it on needs a folder and no pending edits; turning it off is
  // always allowed. An inherited state is changed on the parent project.
  const toggleDisabled =
    Boolean(inheritedFrom) || (!ownReadOnly && (!hasFolder || hasUnsavedChanges));
  const [readOnlyBusy, setReadOnlyBusy] = useState(false);
  const archived = project.local_archived === true;
  const [archiveBusy, setArchiveBusy] = useState(false);
  const [archiveError, setArchiveError] = useState<string | null>(null);
  // The global rules folder default, so "Use default" can say what it means.
  const [rulesFolderDefault, setRulesFolderDefault] = useState<boolean | null>(null);
  // The global commit default, so "Follow global setting" can say what it means.
  const [autoCommitDefault, setAutoCommitDefault] = useState<boolean | null>(null);
  const [autoCommitBusy, setAutoCommitBusy] = useState(false);
  const [autoCommitError, setAutoCommitError] = useState<string | null>(null);
  useEffect(() => {
    let cancelled = false;
    const load = async () => {
      try {
        const settings = await invoke<
          { rules_folder_default?: boolean; auto_commit_default?: boolean } | undefined
        >("read_settings");
        if (cancelled) return;
        setRulesFolderDefault(settings?.rules_folder_default === true);
        setAutoCommitDefault(settings?.auto_commit_default === true);
      } catch (e: unknown) {
        // The choices still work; only the default labels lack their state.
        console.error("Failed to read the project setting defaults", e);
      }
    };
    void load();
    return () => {
      cancelled = true;
    };
  }, []);

  const changeAutoCommit = async (value: boolean | null) => {
    if (!projectKey || !onCheckoutChanged) return;
    setAutoCommitBusy(true);
    setAutoCommitError(null);
    try {
      await invoke("set_project_auto_commit", { name: projectKey, autoCommit: value });
      await onCheckoutChanged();
    } catch (e: unknown) {
      setAutoCommitError(uiText("Automatic could not save this setting. {0}", String(e)));
    } finally {
      setAutoCommitBusy(false);
    }
  };

  const toggleReadOnly = async () => {
    setReadOnlyBusy(true);
    try {
      await onReadOnlyChange(!ownReadOnly);
    } finally {
      setReadOnlyBusy(false);
    }
  };

  const toggleArchived = async () => {
    if (!projectKey || !onArchivedChanged) return;
    setArchiveBusy(true);
    setArchiveError(null);
    let missing: string[] = [];
    try {
      const reply = await invoke<ArchiveChange>("set_project_archived", { name: projectKey, archived: !archived });
      missing = reply.missing;
      // The flag changed. Only the follow-up refresh of the folder failed.
      if (reply.refresh_error) setArchiveError(reply.refresh_error);
    } catch (e: unknown) {
      setArchiveError(uiText("Automatic could not {0} this project. {1}", archived ? "unarchive" : "archive", String(e)));
    }
    // Reload either way, so the page shows what is stored.
    try {
      await onArchivedChanged(missing);
    } finally {
      setArchiveBusy(false);
    }
  };

  return (
    <section className="flex gap-6">
      <div className="flex-1 min-w-0 space-y-4">
        {/* Section header */}
        <div className="flex items-center gap-2">
          <Layers size={13} className="text-text-muted" />
          <span className="text-[11px] font-semibold text-text-muted tracking-wider uppercase">{uiText("Project Settings")}</span>
        </div>

        {/* Read only (this machine) */}
        <div className="bg-bg-input border border-border-strong/40 rounded-lg overflow-hidden">
          <div className="px-4 py-3 flex items-center justify-between gap-4">
            <div className="min-w-0">
              <div className="flex items-center gap-1.5 text-[13px] font-medium text-text-base">
                <Lock size={12} className="text-text-muted" />
                {uiText("Read only")}
              </div>
              <div className="text-[11px] text-text-muted mt-0.5 leading-relaxed">
                {uiText("Automatic reads this project's settings and still serves them to agents, but never changes any file in the project folder. This applies on this computer only.")}
                {inheritedFrom && (
                  <> {uiText("This folder is inside “")}{inheritedFrom}{uiText("”, which is read only, so this project is too. Change it on “")}{inheritedFrom}&rdquo;.</>
                )}
                {!readOnly && !hasFolder && uiText(" Choose a folder for this project first.")}
                {!readOnly && hasFolder && hasUnsavedChanges && uiText(" Save your changes first.")}
              </div>
            </div>
            <SettingSwitch
              checked={readOnly}
              disabled={readOnlyBusy || toggleDisabled}
              label={uiText("Read only on this computer")}
              onToggle={() => void toggleReadOnly()}
            />
          </div>
        </div>

        {/* Archive (this machine) */}
        {projectKey && onArchivedChanged && (
          <div className="bg-bg-input border border-border-strong/40 rounded-lg overflow-hidden">
            <div className="px-4 py-3 flex items-center justify-between gap-4">
              <div className="min-w-0">
                <div className="flex items-center gap-1.5 text-[13px] font-medium text-text-base">
                  <Archive size={12} className="text-text-muted" />
                  {archived ? uiText("Archived") : uiText("Archive")}
                </div>
                <div className="text-[11px] text-text-muted mt-0.5 leading-relaxed">
                  {archived
                    ? uiText("Automatic does not sync this project, and project lists hide it. Files already in the folder stay as they are.")
                    : uiText("Stop syncing this project and hide it from project lists. Nothing in the folder is deleted. This applies on this computer only.")}
                  {hasUnsavedChanges && uiText(" Save your changes first.")}
                </div>
              </div>
              <button
                type="button"
                onClick={() => void toggleArchived()}
                disabled={archiveBusy || hasUnsavedChanges}
                className="flex flex-shrink-0 items-center gap-1.5 px-3 py-1.5 text-[11px] font-medium rounded-md border border-border-strong/40 bg-bg-input text-text-muted hover:text-text-base hover:border-border-strong/60 transition-colors disabled:cursor-not-allowed disabled:opacity-60"
              >
                {archived ? uiText("Unarchive project") : uiText("Archive project")}
              </button>
            </div>
            {archiveError && <p className="px-4 pb-3 text-[11px] text-danger">{archiveError}</p>}
          </div>
        )}

        {/* Read-only hint for new checkouts (committed) */}
        <div className="bg-bg-input border border-border-strong/40 rounded-lg overflow-hidden">
          <div className="px-4 py-3 flex items-center justify-between gap-4">
            <div className="min-w-0">
              <div className="text-[13px] font-medium text-text-base">{uiText("Read only for new checkouts")}</div>
              <div className="text-[11px] text-text-muted mt-0.5 leading-relaxed">
                {uiText("Saved in")}{" "}
                <code className="bg-bg-sidebar px-1 rounded text-[10px]">.automatic.json</code>{uiText(". Anyone who adds this project from a copy of the repository starts in read-only mode. It does not make this computer read only.")}
                {readOnly && uiText(" Turn off read only above to change it.")}
              </div>
            </div>
            <SettingSwitch
              checked={project.read_only === true}
              disabled={readOnly}
              label={uiText("Read only for new checkouts")}
              onToggle={() => {
                setProject({ ...project, read_only: !project.read_only, updated_at: new Date().toISOString() });
                setDirty(true);
              }}
            />
          </div>
        </div>

        {/* Sync Mode */}
        <div className="bg-bg-input border border-border-strong/40 rounded-lg overflow-hidden">
          <div className="px-4 py-3 border-b border-border-strong/30 flex items-center justify-between gap-4">
            <div className="min-w-0">
              <div className="text-[13px] font-medium text-text-base">{uiText("Sync Mode")}</div>
              <div className="text-[11px] text-text-muted mt-0.5 leading-relaxed">
                {project.mode === 'silent'
                  ? <>{uiText("Files are written to")} <code className="bg-bg-sidebar px-1 rounded text-[10px]">.automatic/silent/</code> {uiText("only. The exception is Claude Code's personal")} <code className="bg-bg-sidebar px-1 rounded text-[10px]">.claude/settings.local.json</code>{uiText(", which lists the other folders it may edit.")}</>
                  : uiText("Files are written directly into the project directory (CLAUDE.md, .agents/, .claude/, etc.).")}
              </div>
            </div>
            <div className="flex gap-1.5 flex-shrink-0">
              <button
                disabled={readOnly}
                onClick={() => {
                  if (project.mode !== 'normal') {
                    setProject({ ...project, mode: 'normal', updated_at: new Date().toISOString() });
                    setDirty(true);
                  }
                }}
                className={`px-3 py-1.5 rounded text-[12px] font-medium border transition-colors disabled:opacity-50 disabled:cursor-not-allowed ${
                  (project.mode ?? 'normal') === 'normal'
                    ? 'bg-brand/10 border-brand/30 text-brand'
                    : 'bg-bg-sidebar border-border-strong/30 text-text-muted hover:text-text-base'
                }`}
              >
                {uiText("Normal")}
              </button>
              <button
                disabled={readOnly}
                onClick={() => {
                  if (project.mode !== 'silent') {
                    setProject({ ...project, mode: 'silent', updated_at: new Date().toISOString() });
                    setDirty(true);
                  }
                }}
                className={`px-3 py-1.5 rounded text-[12px] font-medium border transition-colors disabled:opacity-50 disabled:cursor-not-allowed ${
                  project.mode === 'silent'
                    ? 'bg-brand/10 border-brand/30 text-brand'
                    : 'bg-bg-sidebar border-border-strong/30 text-text-muted hover:text-text-base'
                }`}
              >
                {uiText("Silent")}
              </button>
            </div>
          </div>
          {project.mode === 'silent' && (
            <div className="px-4 py-3 bg-bg-sidebar/50 space-y-2">
              <p className="text-[11px] text-text-muted leading-relaxed">
                {uiText("Silent mode is designed for existing codebases where Automatic's normal output files (instruction files, skills, agent configs) cannot be added to the project root. All synced content is mirrored under")}{" "}
                <code className="bg-bg-input px-1 rounded text-[10px]">.automatic/silent/</code>.
              </p>
              <p className="text-[11px] text-text-muted">
                {uiText("Use the prompt below to tell an agent where to find Automatic's output:")}
              </p>
              <button
                onClick={() => {
                  const silentDir = `${project.directory}/.automatic/silent`;
                  const prompt = [
                    `This project uses Automatic in Silent mode.`,
                    `All Automatic-generated config is stored under \`.automatic/silent/\` rather than the project root.`,
                    ``,
                    `When looking for agent configuration, check:`,
                    `- Instruction files (CLAUDE.md, AGENTS.md, etc.): \`.automatic/silent/\``,
                    `- Skills: \`.automatic/silent/.agents/skills/\``,
                    `- Sub-agents: \`.automatic/silent/.claude/agents/\` (or equivalent for your agent)`,
                    `- MCP config: \`.automatic/silent/.claude/\` (or equivalent)`,
                    `- Commands: \`.automatic/silent/.agents/commands/\``,
                    ``,
                    `Full path: \`${silentDir}\``,
                  ].join('\n');
                  navigator.clipboard.writeText(prompt).catch(() => {});
                }}
                className="flex items-center gap-1.5 px-3 py-1.5 text-[11px] font-medium rounded-md border border-border-strong/40 bg-bg-input text-text-muted hover:text-text-base hover:border-border-strong/60 transition-colors"
              >
                <Copy size={11} />
                {uiText("Copy agent prompt")}
              </button>
            </div>
          )}
        </div>

        {/* Manage .gitignore */}
        <div className="bg-bg-input border border-border-strong/40 rounded-lg overflow-hidden">
          <div className="px-4 py-3 flex items-center justify-between gap-4">
            <div className="min-w-0">
              <div className="text-[13px] font-medium text-text-base">{uiText("Manage .gitignore")}</div>
              <div className="text-[11px] text-text-muted mt-0.5 leading-relaxed">
                {uiText("Keep a managed block in the project's")}{" "}
                <code className="bg-bg-sidebar px-1 rounded text-[10px]">.gitignore</code> {uiText("listing every file Automatic writes (instruction files and agent config directories), so generated config is not committed. For Claude Code, a block in")}{" "}
                <code className="bg-bg-sidebar px-1 rounded text-[10px]">.worktreeinclude</code> {uiText("copies that config into the worktrees Claude creates. Turning this off removes both blocks on the next sync.")}
              </div>
            </div>
            <SettingSwitch
              checked={!!project.manage_gitignore}
              disabled={readOnly}
              label={uiText("Manage .gitignore for this project")}
              onToggle={() => {
                setProject({ ...project, manage_gitignore: !project.manage_gitignore, updated_at: new Date().toISOString() });
                setDirty(true);
              }}
            />
          </div>
        </div>

        <RulesFolderProjectSetting
          value={project.rules_folder ?? undefined}
          globalDefault={rulesFolderDefault}
          disabled={readOnly}
          onChange={(value) => {
            setProject({ ...project, rules_folder: value, updated_at: new Date().toISOString() });
            setDirty(true);
          }}
        />

        {projectKey && hasFolder && (
          <MergeBranchCard
            projectKey={projectKey}
            value={project.merge_branch}
            disabled={readOnly}
            onChange={(value) => {
              setProject({ ...project, merge_branch: value, updated_at: new Date().toISOString() });
              setDirty(true);
            }}
          />
        )}

        {projectKey && onCheckoutChanged && (
          <div className="space-y-2">
            <AutoCommitProjectSetting
              value={project.local_auto_commit}
              globalDefault={autoCommitDefault}
              disabled={autoCommitBusy}
              onChange={(value) => void changeAutoCommit(value)}
            />
            {autoCommitError && <p className="text-[11px] text-danger">{autoCommitError}</p>}
          </div>
        )}

        {projectKey && onCheckoutChanged && (
          <WritableFoldersCard
            project={project}
            projectKey={projectKey}
            onChanged={onCheckoutChanged}
            onNavigateToGroup={onNavigateToGroup}
            checksVersion={checksVersion}
          />
        )}
      </div>

      {/* Help sidebar */}
      <div className="w-52 flex-shrink-0">
        <div className="rounded-md bg-bg-input border border-border-strong/30 px-3 py-2.5 text-[11px] text-text-muted space-y-1.5 sticky top-0">
          <p className="font-medium text-text-base text-[12px]">{uiText("Read only")}</p>
          <p className="leading-relaxed">
            {uiText("Use this for a repository someone else set up. Automatic loads its committed settings, and agents can still use the Automatic MCP service, but no file in the folder is changed.")}
          </p>
          <p className="font-medium text-text-base text-[12px] pt-1">{uiText("Sync Mode")}</p>
          <p className="leading-relaxed">
            <strong className="text-text-base font-medium">{uiText("Normal")}</strong> {uiText("— the default. Automatic writes CLAUDE.md, .agents/, .claude/ and other config files directly into your project directory.")}
          </p>
          <p className="leading-relaxed">
            <strong className="text-text-base font-medium">{uiText("Silent")}</strong> {uiText("— for codebases where you can't add Automatic's files to the project root. All output is redirected to")}{" "}
            <code className="bg-bg-sidebar px-1 rounded text-[10px]">.automatic/silent/</code>{uiText(". Copy the agent prompt to tell your agent where to look.")}
          </p>
        </div>
      </div>
    </section>
  );
}
