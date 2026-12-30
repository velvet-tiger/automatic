import { useEffect, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { GitBranch, RefreshCw } from "lucide-react";
import { setAgentSessionsEnabled, useAgentSessionsEnabled } from "../../lib/agentSessionsSetting";
import { setOrchestratorsEnabled, useOrchestratorsEnabled } from "../../lib/orchestratorsSetting";
import { setAgentMapEnabled, useAgentMapEnabled } from "../../lib/agentMapSetting";
import {
  AGENT_LABELS,
  agentChoicesIn,
  FALLBACK_SESSION_DEFAULTS,
  previewArchiveRetention,
  type ArchiveRetentionPreview,
  type AgentChoice,
  type AgentId,
  type SessionDefaults,
} from "../../lib/agentSessions";
import { loadSessionDefaults, saveSessionDefaults, useSessionDefaults } from "../../lib/sessionDefaultsSetting";
import { FooterSelect } from "../../components/FooterSelect";
import {
  setPullRequestRefreshMinutes,
  usePullRequestRefreshRates,
  type RefreshMinutes,
  type RefreshWhen,
} from "../../lib/pullRequestRefreshSetting";
import { usePlugin } from "../../plugins/usePlugin";
import ModeSelect from "../utilities/agent-sessions/ModeSelect";
import ModelPicker, { useAgentModels } from "../utilities/agent-sessions/ModelPicker";
import {
  UI2_BARE,
  UI2_PAGE_INTRO,
  UI2_PAGE_TITLE,
  UI2_PLAIN_PILL,
  UI2_PRIMARY_BUTTON,
  UI2_SETTING_ROW,
} from "../../lib/ui2Classes";

/** The settings.json field for session notifications. Missing means on. */
const NOTIFICATIONS_FIELD = "session_notifications_enabled";
/** The settings.json field that archives a session once its worktree and branch are gone. Missing means off. */
const ARCHIVE_FINISHED_FIELD = "agent_sessions_auto_archive_complete";
/** The settings.json field that removes a session's worktree when the session is archived. Missing means on. */
const ARCHIVE_REMOVES_WORKTREE_FIELD = "agent_sessions_archive_removes_worktree";

/** The settings.json field for how many days an unused archived session is kept. Missing or null means for good. */
const DELETE_ARCHIVED_FIELD = "agent_sessions_delete_archived_after_days";

/** What macOS lets Automatic show, as `agent_session_notification_permission` reports it. */
type NotificationPermission = "not_asked" | "allowed" | "denied" | "unavailable";

/**
 * Settings > Workspace: the beta switch that turns on agent sessions, and
 * the Sessions area of each project in the Workspace section that holds them.
 * Also how often the pull request list refreshes, while the Pull Requests
 * plugin is on.
 */
export default function SettingsWorkspace() {
  const enabled = useAgentSessionsEnabled();
  const pullsEnabled = usePlugin("github_prs");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const toggle = async (value: boolean) => {
    setError(null);
    setSaving(true);
    try {
      await setAgentSessionsEnabled(value);
    } catch (e: unknown) {
      setError(`Could not save the setting: ${String(e)}`);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div>
      <h2 className={`text-lg font-medium mb-1 text-text-base ${UI2_PAGE_TITLE}`}>Workspace</h2>
      <p className={`text-[13px] text-text-muted mb-6 ${UI2_PAGE_INTRO} ui2:mb-5`}>
        Chat with coding agents in your projects, from inside Automatic.
      </p>

      <label className={`flex items-start gap-3 p-4 rounded-lg border border-border-strong/40 bg-bg-input cursor-pointer ${UI2_SETTING_ROW} ui2:mt-0 ui2:flex-row-reverse ui2:gap-6`}>
        <input
          type="checkbox"
          checked={enabled === true}
          disabled={saving || enabled === null}
          onChange={(e) => void toggle(e.target.checked)}
          className="mt-0.5 h-4 w-4 accent-brand cursor-pointer disabled:cursor-not-allowed"
        />
        <span className="flex-1 min-w-0">
          <span className="flex flex-wrap items-center gap-2">
            <span className="text-[13px] font-medium text-text-base">Enable agents</span>
            <span className={`text-[10px] font-semibold uppercase tracking-wide px-1.5 py-0.5 rounded bg-brand/15 text-brand border border-brand/30 ${UI2_PLAIN_PILL} ui2:normal-case ui2:tracking-normal`}>
              Beta
            </span>
            <span className="text-[10px] font-semibold uppercase tracking-wide px-1.5 py-0.5 rounded bg-warning/15 text-warning border border-warning/30 ui2:text-warning-text">
              Experimental
            </span>
          </span>
          <span className="block text-[12px] text-text-muted mt-1 leading-relaxed">
            Adds a Sessions area to each project in Workspace, where you can chat with Claude Code or Codex in the project's folder. Sessions run
            through the CLI you installed and signed in to, so they use your own Claude or ChatGPT plan. This feature is
            still changing and may not work as expected.
          </span>
          <span className="block text-[12px] text-text-muted mt-1 leading-relaxed">
            Turning it off hides the Sessions areas. Your saved sessions are kept.
          </span>
        </span>
      </label>

      {error && <p className="mt-3 text-[13px] text-danger ui2:text-danger-text">{error}</p>}

      {enabled === true && <OrchestratorsToggle />}
      {enabled === true && <AgentMapToggle />}
      {enabled === true && <SessionNotificationsToggle />}
      {enabled === true && <ArchiveFinishedToggle />}
      {enabled === true && <ArchiveRemovesWorktreeToggle />}
      {enabled === true && <ArchiveRetentionSetting />}
      {enabled === true && <SessionDefaultsCard />}
      {pullsEnabled && <PullRequestRefreshCard />}
    </div>
  );
}

/**
 * The beta switch for the Agent Map. Shown only while agents are on, and
 * the Map area shows only while it is on too. Saves at once, with every
 * other setting unchanged, and shows its own save error.
 */
function AgentMapToggle() {
  const enabled = useAgentMapEnabled();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const toggle = async (value: boolean) => {
    setError(null);
    setSaving(true);
    try {
      await setAgentMapEnabled(value);
    } catch (e: unknown) {
      setError(`Could not save the setting: ${String(e)}`);
    } finally {
      setSaving(false);
    }
  };

  return (
    <>
      <label className={`mt-4 flex items-start gap-3 p-4 rounded-lg border border-border-strong/40 bg-bg-input cursor-pointer ${UI2_SETTING_ROW} ui2:mt-0 ui2:flex-row-reverse ui2:gap-6`}>
        <input
          type="checkbox"
          checked={enabled === true}
          disabled={saving || enabled === null}
          onChange={(e) => void toggle(e.target.checked)}
          className="mt-0.5 h-4 w-4 accent-brand cursor-pointer disabled:cursor-not-allowed"
        />
        <span className="flex-1 min-w-0">
          <span className="flex flex-wrap items-center gap-2">
            <span className="text-[13px] font-medium text-text-base">Enable agent map</span>
            <span className={`text-[10px] font-semibold uppercase tracking-wide px-1.5 py-0.5 rounded bg-brand/15 text-brand border border-brand/30 ${UI2_PLAIN_PILL} ui2:normal-case ui2:tracking-normal`}>
              Beta
            </span>
          </span>
          <span className="block text-[12px] text-text-muted mt-1 leading-relaxed">
            Adds a Map area to the Workspace's All and group pages. It shows your projects, orchestrators, sessions and
            their subagents as a live map.
          </span>
        </span>
      </label>
      {error && <p className="mt-3 text-[13px] text-danger ui2:text-danger-text">{error}</p>}
    </>
  );
}

/**
 * The beta switch for orchestrators. Shown only while agents are on, and
 * orchestrators run only while it is on too. Saves at once, with every other
 * setting unchanged, and shows its own save error.
 */
function OrchestratorsToggle() {
  const enabled = useOrchestratorsEnabled();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const toggle = async (value: boolean) => {
    setError(null);
    setSaving(true);
    try {
      await setOrchestratorsEnabled(value);
    } catch (e: unknown) {
      setError(`Could not save the setting: ${String(e)}`);
    } finally {
      setSaving(false);
    }
  };

  return (
    <>
      <label className={`mt-4 flex items-start gap-3 p-4 rounded-lg border border-border-strong/40 bg-bg-input cursor-pointer ${UI2_SETTING_ROW} ui2:mt-0 ui2:flex-row-reverse ui2:gap-6`}>
        <input
          type="checkbox"
          checked={enabled === true}
          disabled={saving || enabled === null}
          onChange={(e) => void toggle(e.target.checked)}
          className="mt-0.5 h-4 w-4 accent-brand cursor-pointer disabled:cursor-not-allowed"
        />
        <span className="flex-1 min-w-0">
          <span className="flex flex-wrap items-center gap-2">
            <span className="text-[13px] font-medium text-text-base">Enable orchestrators</span>
            <span className={`text-[10px] font-semibold uppercase tracking-wide px-1.5 py-0.5 rounded bg-brand/15 text-brand border border-brand/30 ${UI2_PLAIN_PILL} ui2:normal-case ui2:tracking-normal`}>
              Beta
            </span>
            <span className="text-[10px] font-semibold uppercase tracking-wide px-1.5 py-0.5 rounded bg-warning/15 text-warning border border-warning/30 ui2:text-warning-text">
              Experimental
            </span>
          </span>
          <span className="block text-[12px] text-text-muted mt-1 leading-relaxed">
            Adds Orchestrators to the Sessions area. An orchestrator is an agent that watches your other sessions and
            answers routine questions for them. This feature is still changing and may not work as expected.
          </span>
          <span className="block text-[12px] text-text-muted mt-1 leading-relaxed">
            Turning it off stops every orchestrator. Your orchestrators are kept.
          </span>
        </span>
      </label>
      {error && <p className="mt-3 text-[13px] text-danger ui2:text-danger-text">{error}</p>}
    </>
  );
}

/**
 * The switch for system notifications when a session finishes a turn or
 * waits for the user. Shown only while agents are on.
 */
function SessionNotificationsToggle() {
  return (
    <>
      <SettingToggle
        field={NOTIFICATIONS_FIELD}
        defaultOn
        title="Notify me when a session needs me"
        description="Shows a system notification when an agent finishes, asks a question or needs your approval, while Automatic is in the background. The first one may ask you to allow notifications from Automatic."
      />
      <NotificationPermissionNotice />
    </>
  );
}

/**
 * The switch that archives a session once its worktree and branch have both
 * been removed. Shown only while agents are on.
 */
function ArchiveFinishedToggle() {
  return (
    <SettingToggle
      field={ARCHIVE_FINISHED_FIELD}
      defaultOn={false}
      title="Archive finished sessions"
      description="When a session's worktree and branch have both been removed, move the session to Archived."
    />
  );
}

/**
 * The switch that removes the worktree Automatic made for a session when the
 * session is archived. Shown only while agents are on.
 */
function ArchiveRemovesWorktreeToggle() {
  return (
    <SettingToggle
      field={ARCHIVE_REMOVES_WORKTREE_FIELD}
      defaultOn
      title="Remove the worktree when archiving"
      description="Archiving a session removes the worktree Automatic made for it, if it has no changes. Its branch is deleted if merged."
    />
  );
}

/** How long archived sessions can be kept, in days. The offered numbers match `ARCHIVED_SESSION_DAYS` in settings.rs. */
type RetentionChoice = "never" | "14" | "30" | "90";

const RETENTION_CHOICES: { value: RetentionChoice; label: string }[] = [
  { value: "never", label: "Never" },
  { value: "14", label: "After 14 days" },
  { value: "30", label: "After 30 days" },
  { value: "90", label: "After 90 days" },
];

/** The choice for a saved value. A number Automatic does not offer deletes nothing, so it reads as Never. */
function retentionChoice(saved: unknown): RetentionChoice {
  return RETENTION_CHOICES.find((c) => c.value === String(saved))?.value ?? "never";
}

/** `bytes` as whole megabytes, for the clean-up's size. */
function megabytes(bytes: number): string {
  const size = Math.round(bytes / 1_000_000);
  return size < 1 ? "less than 1 MB" : `${size.toLocaleString()} MB`;
}

/**
 * How long unused archived sessions are kept. Never saves at once. A period
 * first shows what it would delete now, and saves only when the user confirms,
 * because a deleted session cannot be brought back.
 */
function ArchiveRetentionSetting() {
  const [choice, setChoice] = useState<RetentionChoice | null>(null);
  /** The period waiting for the user to confirm it, with what it would delete now. */
  const [pending, setPending] = useState<{ choice: RetentionChoice; preview: ArchiveRetentionPreview } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    invoke<Record<string, unknown>>("read_settings")
      .then((settings) => {
        if (!cancelled) setChoice(retentionChoice(settings[DELETE_ARCHIVED_FIELD]));
      })
      .catch((e: unknown) => {
        if (!cancelled) setError(`Could not read the setting: ${String(e)}`);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const save = async (next: RetentionChoice) => {
    setError(null);
    setBusy(true);
    try {
      const current = await invoke<Record<string, unknown>>("read_settings");
      const days = next === "never" ? null : Number(next);
      await invoke("write_settings", { settings: { ...current, [DELETE_ARCHIVED_FIELD]: days } });
      setChoice(next);
      setPending(null);
    } catch (e: unknown) {
      setError(`Could not save the setting: ${String(e)}`);
    } finally {
      setBusy(false);
    }
  };

  const choose = async (next: RetentionChoice) => {
    setPending(null);
    if (next === "never") return save(next);
    setError(null);
    setBusy(true);
    try {
      setPending({ choice: next, preview: await previewArchiveRetention(Number(next)) });
    } catch (e: unknown) {
      setError(`Could not check the archived sessions: ${String(e)}`);
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <div className={`mt-4 p-4 rounded-lg border border-border-strong/40 bg-bg-input ${UI2_SETTING_ROW} ui2:mt-0`}>
        <div className="flex w-full items-start gap-6">
          <div className="flex-1 min-w-0">
            <div className="text-[13px] font-medium text-text-base">Delete archived sessions</div>
            <p className="text-[12px] text-text-muted mt-1 leading-relaxed">
              Deletes an archived session for good, with its conversation and attachments, once it has gone unused for this
              long. Sessions that still have a worktree, are linked to an open session, or whose project folder cannot be found are kept.
            </p>
          </div>
          <FooterSelect
            label="Delete archived sessions"
            align="end"
            value={choice ?? "never"}
            options={RETENTION_CHOICES}
            onChange={(next) => void choose(next)}
            disabled={choice === null || busy}
          />
        </div>
        {pending && (
          <div role="alert" className="mt-3 w-full text-[12px] text-text-base">
            <p className="leading-relaxed">
              {pending.preview.sessions === 0
                ? `No archived session has gone unused for ${pending.choice} days yet. Later ones are deleted as they reach that age.`
                : `${pending.preview.sessions.toLocaleString()} archived ${pending.preview.sessions === 1 ? "session" : "sessions"} (${megabytes(pending.preview.bytes)}) will be deleted within a day while Automatic is open. Later ones follow as they reach ${pending.choice} days.`}{" "}
              Deleted sessions cannot be brought back.
            </p>
            <div className="mt-2 flex gap-2">
              <button
                onClick={() => void save(pending.choice)}
                disabled={busy}
                className="px-3 py-1 font-medium text-white bg-danger hover:bg-danger-hover rounded transition-colors disabled:opacity-50"
              >
                Delete after {pending.choice} days
              </button>
              <button
                onClick={() => setPending(null)}
                disabled={busy}
                className="px-3 py-1 text-text-muted hover:text-text-base bg-bg-sidebar hover:bg-surface rounded transition-colors ui2:bg-selected ui2:hover:bg-hovered"
              >
                Cancel
              </button>
            </div>
          </div>
        )}
      </div>
      {error && <p className="mt-3 text-[13px] text-danger ui2:text-danger-text">{error}</p>}
    </>
  );
}

/**
 * A switch for one true or false field in settings.json. Reads the field when
 * it mounts, and saves it with every other setting unchanged. A missing field
 * counts as `defaultOn`.
 */
function SettingToggle({ field, defaultOn, title, description }: {
  field: string;
  defaultOn: boolean;
  title: string;
  description: string;
}) {
  const [on, setOn] = useState<boolean | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    invoke<Record<string, unknown>>("read_settings")
      .then((settings) => {
        const saved = settings[field];
        if (!cancelled) setOn(typeof saved === "boolean" ? saved : defaultOn);
      })
      .catch((e: unknown) => {
        if (!cancelled) setError(`Could not read the setting: ${String(e)}`);
      });
    return () => {
      cancelled = true;
    };
  }, [field, defaultOn]);

  const toggle = async (value: boolean) => {
    setError(null);
    setSaving(true);
    try {
      const current = await invoke<Record<string, unknown>>("read_settings");
      await invoke("write_settings", { settings: { ...current, [field]: value } });
      setOn(value);
    } catch (e: unknown) {
      setError(`Could not save the setting: ${String(e)}`);
    } finally {
      setSaving(false);
    }
  };

  return (
    <>
      <label className={`mt-4 flex items-start gap-3 p-4 rounded-lg border border-border-strong/40 bg-bg-input cursor-pointer ${UI2_SETTING_ROW} ui2:mt-0 ui2:flex-row-reverse ui2:gap-6`}>
        <input
          type="checkbox"
          checked={on === true}
          disabled={saving || on === null}
          onChange={(e) => void toggle(e.target.checked)}
          className="mt-0.5 h-4 w-4 accent-brand cursor-pointer disabled:cursor-not-allowed"
        />
        <span className="flex-1 min-w-0">
          <span className="text-[13px] font-medium text-text-base">{title}</span>
          <span className="block text-[12px] text-text-muted mt-1 leading-relaxed">{description}</span>
        </span>
      </label>
      {error && <p className="mt-3 text-[13px] text-danger ui2:text-danger-text">{error}</p>}
    </>
  );
}

/**
 * A warning, under the notifications switch, when macOS blocks notifications
 * from Automatic, with a button that opens the Notification settings pane.
 * Checks again when the window regains focus.
 */
function NotificationPermissionNotice() {
  const [permission, setPermission] = useState<NotificationPermission | null>(null);
  const [permissionError, setPermissionError] = useState<string | null>(null);
  const [openError, setOpenError] = useState<string | null>(null);

  // Reads macOS's answer now, and again when the window regains focus, since
  // the user may have allowed Automatic in System Settings meanwhile.
  useEffect(() => {
    let cancelled = false;
    const checkPermission = () => {
      invoke<NotificationPermission>("agent_session_notification_permission")
        .then((value) => {
          if (!cancelled) {
            setPermission(value);
            setPermissionError(null);
          }
        })
        .catch((e: unknown) => {
          if (!cancelled) setPermissionError(`Could not check macOS notifications: ${String(e)}`);
        });
    };
    checkPermission();
    window.addEventListener("focus", checkPermission);
    return () => {
      cancelled = true;
      window.removeEventListener("focus", checkPermission);
    };
  }, []);

  const openSettings = async () => {
    setOpenError(null);
    try {
      await invoke("agent_session_open_notification_settings");
    } catch (e: unknown) {
      setOpenError(`Could not open System Settings: ${String(e)}`);
    }
  };

  return (
    <>
      {permission === "denied" && (
        <div
          role="alert"
          className="mt-3 p-4 rounded-lg border border-border-strong/40 bg-bg-input-dark flex items-center justify-between gap-4 ui2:mb-3 ui2:border-line ui2:bg-transparent"
        >
          <span className="text-[12px] text-text-muted leading-relaxed">
            macOS does not let Automatic show notifications. Turn on Allow notifications for Automatic in System
            Settings.
          </span>
          <button
            type="button"
            onClick={() => void openSettings()}
            className={`shrink-0 h-7 px-3 text-[12px] rounded-md bg-brand text-white hover:bg-brand/90 ${UI2_PRIMARY_BUTTON}`}
          >
            Open Notification settings
          </button>
        </div>
      )}
      {permissionError && <p className="mt-3 text-[13px] text-danger ui2:text-danger-text">{permissionError}</p>}
      {openError && <p className="mt-3 text-[13px] text-danger ui2:text-danger-text">{openError}</p>}
    </>
  );
}

/** The agents a new session can start with, each on its Default plan, before settings are read. */
const SESSION_AGENTS: AgentChoice[] = [
  { agent: "claude", plan: null, label: AGENT_LABELS.claude },
  { agent: "codex", plan: null, label: AGENT_LABELS.codex },
  { agent: "cursor", plan: null, label: AGENT_LABELS.cursor },
];

/** Where a new session runs, as the new-session screen names it. */
const WHERE_OPTIONS: { value: "project" | "worktree"; label: string }[] = [
  { value: "project", label: "Project folder" },
  { value: "worktree", label: "New worktree" },
];

/**
 * What a new chat starts with when its project has no last pick: the
 * agent, each agent's model and effort, the permission mode, and where it
 * runs. Shown only while agents are on. Each change saves at once, with
 * every other setting unchanged. Allow all is not offered.
 */
function SessionDefaultsCard() {
  const saved = useSessionDefaults();
  /** Changes not yet saved, shown at once. Null: show what is saved. */
  const [draft, setDraft] = useState<SessionDefaults | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** Saves run one after another, so a later change never lands first. */
  const queue = useRef<Promise<void>>(Promise.resolve());
  const latest = useRef(0);
  const shown = draft ?? saved;
  /** The agents turned on in Settings > Coding agents. Every agent until read. */
  const [offered, setOffered] = useState<AgentChoice[]>(SESSION_AGENTS);

  // Read again each time Settings opens, so the card shows what is on disk.
  useEffect(() => {
    let cancelled = false;
    loadSessionDefaults().catch((e: unknown) => {
      if (!cancelled) setError(`Could not read the setting: ${String(e)}`);
    });
    invoke<Record<string, unknown>>("read_settings")
      .then((settings) => {
        const on = agentChoicesIn(settings, AGENT_LABELS);
        // With every agent off there is nothing better to offer, so all stay listed.
        if (!cancelled) setOffered(on.length > 0 ? on : SESSION_AGENTS);
      })
      .catch((e: unknown) => {
        if (!cancelled) setError(`Could not read the setting: ${String(e)}`);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const change = (patch: Partial<SessionDefaults>) => {
    if (shown === null) return;
    const next: SessionDefaults = { ...shown, ...patch };
    const request = ++latest.current;
    setDraft(next);
    setError(null);
    queue.current = queue.current.then(async () => {
      try {
        await saveSessionDefaults(next);
        if (request === latest.current) setDraft(null);
      } catch (e: unknown) {
        setError(`Could not save the setting: ${String(e)}`);
        if (request === latest.current) setDraft(null);
      }
    });
  };

  const loading = shown === null;
  const agent: AgentId = shown?.agent ?? FALLBACK_SESSION_DEFAULTS.agent;
  // A plan removed since it was saved shows as the Default plan.
  const savedPlan = shown?.plan ?? null;
  const plan = offered.some((a) => a.agent === agent && a.plan === savedPlan) ? savedPlan : null;
  const models = useAgentModels(agent, plan);

  return (
    <>
      <section
        aria-labelledby="session-defaults-heading"
        className={`mt-4 p-4 rounded-lg border border-border-strong/40 bg-bg-input ${UI2_BARE} ui2:mt-3 ui2:border-t ui2:border-line ui2:pt-5 ui2:pb-2`}
      >
        <h3 id="session-defaults-heading" className="text-[13px] font-medium text-text-base">
          New session defaults
        </h3>
        <p className="text-[12px] text-text-muted mt-1 leading-relaxed">
          What a new chat starts with. Each project remembers the model and permission mode you last picked there, and
          that wins over these defaults.
        </p>

        <div className="mt-3 divide-y divide-border-strong/40 text-[12px] text-text-muted ui2:divide-line">
          <DefaultsRow label="Agent and model">
            <ModelPicker
              agents={offered}
              agent={agent}
              plan={plan}
              onAgentChange={(next, nextPlan) => change({ agent: next, plan: nextPlan })}
              models={models}
              value={shown?.[agent] ?? FALLBACK_SESSION_DEFAULTS[agent]}
              onChange={(choice) => change({ [agent]: choice })}
              disabled={loading}
              defaults="edited"
            />
          </DefaultsRow>
          <DefaultsRow label="Permission mode">
            <ModeSelect
              value={shown?.permission_mode ?? FALLBACK_SESSION_DEFAULTS.permission_mode}
              onChange={(mode) => change({ permission_mode: mode })}
              disabled={loading}
              offerAllowAll={false}
            />
          </DefaultsRow>
          <DefaultsRow label="Where">
            <FooterSelect
              label="Where"
              align="end"
              icon={<GitBranch size={13} className="shrink-0" />}
              value={shown?.worktree ? "worktree" : "project"}
              options={WHERE_OPTIONS}
              onChange={(where) => change({ worktree: where === "worktree" })}
              disabled={loading}
            />
          </DefaultsRow>
        </div>
      </section>
      {error && <p className="mt-3 text-[13px] text-danger ui2:text-danger-text">{error}</p>}
    </>
  );
}

/** One labelled picker in the defaults card. */
function DefaultsRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-3 py-1.5">
      <span className="text-text-base">{label}</span>
      <div className="flex min-w-0 justify-end">{children}</div>
    </div>
  );
}

/** The refresh rates offered, in minutes. "none" is No refresh. */
const REFRESH_CHOICES: { value: string; label: string }[] = [
  { value: "none", label: "No refresh" },
  { value: "5", label: "5 minutes" },
  { value: "15", label: "15 minutes" },
  { value: "30", label: "30 minutes" },
  { value: "60", label: "1 hour" },
];

function refreshChoiceValue(minutes: RefreshMinutes): string {
  return minutes === null ? "none" : String(minutes);
}

/**
 * The choices for one rate. A saved rate that is not among them, such as
 * one set by hand in settings.json, is listed too, so the picker shows it
 * as it is.
 */
function refreshChoices(minutes: RefreshMinutes): { value: string; label: string }[] {
  const value = refreshChoiceValue(minutes);
  if (REFRESH_CHOICES.some((c) => c.value === value)) return REFRESH_CHOICES;
  return [...REFRESH_CHOICES, { value, label: `Every ${minutes} minutes` }];
}

/**
 * How often the pull request list refreshes on its own: while a Pull
 * Requests page is open, and while none is. Each change saves at once,
 * with every other setting unchanged.
 */
function PullRequestRefreshCard() {
  const rates = usePullRequestRefreshRates();
  const [error, setError] = useState<string | null>(null);
  /** Saves run one after another, so two changes never read the same settings. */
  const queue = useRef<Promise<void>>(Promise.resolve());

  const change = (when: RefreshWhen, value: string) => {
    const minutes: RefreshMinutes = value === "none" ? null : Number(value);
    setError(null);
    queue.current = queue.current.then(async () => {
      try {
        await setPullRequestRefreshMinutes(when, minutes);
      } catch (e: unknown) {
        setError(`Could not save the setting: ${String(e)}`);
      }
    });
  };

  const row = (when: RefreshWhen, label: string) => {
    const minutes = rates?.[when] ?? null;
    return (
      <DefaultsRow label={label}>
        <FooterSelect
          label={label}
          align="end"
          icon={<RefreshCw size={13} className="shrink-0" />}
          value={refreshChoiceValue(minutes)}
          options={refreshChoices(minutes)}
          onChange={(next) => change(when, next)}
          disabled={rates === null}
        />
      </DefaultsRow>
    );
  };

  return (
    <>
      <section
        aria-labelledby="pull-requests-refresh-heading"
        className={`mt-4 p-4 rounded-lg border border-border-strong/40 bg-bg-input ${UI2_BARE} ui2:mt-3 ui2:border-t ui2:border-line ui2:pt-5 ui2:pb-2`}
      >
        <h3 id="pull-requests-refresh-heading" className="text-[13px] font-medium text-text-base">
          Pull Requests
        </h3>
        <p className="text-[12px] text-text-muted mt-1 leading-relaxed">
          How often Automatic checks GitHub for changes to your pull requests. Opening the page shows the last list at
          once. The refresh button on the page checks now.
        </p>

        <div className="mt-3 divide-y divide-border-strong/40 text-[12px] text-text-muted ui2:divide-line">
          {row("open", "While open")}
          {row("closed", "In the background")}
        </div>
      </section>
      {error && <p className="mt-3 text-[13px] text-danger ui2:text-danger-text">{error}</p>}
    </>
  );
}
