import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask, message } from "@tauri-apps/plugin-dialog";
import { availableThemes, getStoredTheme, onThemeChanged, setStoredTheme, Theme } from "../lib/theme";
import {
  useProjectNavLayout,
  setProjectNavLayout,
  type ProjectNavLayout,
} from "../lib/projectNavLayout";

import { getVersion } from "@tauri-apps/api/app";
import { setAnalyticsEnabled, trackSettingChanged } from "../lib/analytics";
import { useUpdate } from "../contexts/UpdateContext";
import { useTaskLog } from "../contexts/TaskLogContext";
import { AgentSelector, type AgentInfo } from "../components/AgentSelector";
import SettingsPlugins from "../plugins/SettingsPlugins";
import { MarkdownPreview } from "../components/MarkdownPreview";
import { flag } from "../lib/flags";
import { handleExternalLinkClick } from "../lib/externalLinks";
import { Bot, Sparkles, AppWindow, Palette, Puzzle, Shield, FileText, LifeBuoy, X, RefreshCw, UserCircle, LogOut, Terminal, Scale, SquareTerminal, Cpu, Briefcase } from "lucide-react";
import SettingsAgents from "./settings/Agents";
import { leftInPlaceNotice } from "./settings/CustomGatewaySection";
import SettingsCommandLine from "./settings/CommandLine";
import SettingsWorkspace from "./settings/Workspace";
import SettingsCodingAgents from "./settings/CodingAgents";
import SettingsWorkTypes from "./settings/WorkTypes";
import { useAgentSessionsEnabled } from "../lib/agentSessionsSetting";
import { ClaudeFoldersSettings } from "./settings/ClaudeFoldersSettings";
import OpenSourceLicences from "./settings/OpenSourceLicences";
import { SettingsMenu, type SettingsMenuGroup } from "./settings/SettingsMenu";
import SettingsTypography from "./settings/Typography";
import Ui2Setting from "./settings/Ui2Setting";
import { AutoCommitDefaultToggle } from "../components/AutoCommitSetting";
import { RulesFolderDefaultToggle } from "../components/RulesFolderSetting";
import {
  UI2_BARE,
  UI2_BOX,
  UI2_BUTTON,
  UI2_LINK,
  UI2_OPTION,
  UI2_OPTION_OFF,
  UI2_OPTION_ON,
  UI2_PAGE_INTRO,
  UI2_PAGE_TITLE,
  UI2_PRIMARY_BUTTON,
  UI2_SETTING_HEADING,
  UI2_SETTING_ROW,
  UI2_SETTING_SECTION,
  UI2_SETTING_SIDE_BUTTON,
  UI2_SETTING_SPLIT,
  UI2_SETTING_TEXT,
  UI2_SETTING_WIDE,
  UI2_SWITCH_OFF,
} from "../lib/ui2Classes";
import { useUi2 } from "../lib/ui2";

type SettingsPage =
  | "account"
  | "sync"
  | "providers"
  | "agents"
  | "appearance"
  | "app"
  | "workspace"
  | "coding-agents"
  | "work-types"
  | "plugins"
  | "cli"
  | "support";

/** Every page a deep link may open. A page hidden from the nav still opens. */
const VALID_PAGES: SettingsPage[] = [
  "account",
  "sync",
  "providers",
  "agents",
  "appearance",
  "app",
  "workspace",
  "coding-agents",
  "work-types",
  "plugins",
  "cli",
  "support",
];

// The release workflow publishes each version's CHANGELOG section as the release body.
const LATEST_RELEASE_URL = "https://github.com/velvet-tiger/automatic/releases/latest";
const NEW_ISSUE_URL = "https://github.com/velvet-tiger/automatic/issues/new";

interface AccountProfile {
  user_id: string;
  email: string | null;
  display_name: string;
}

interface AccountStatus {
  signed_in: boolean;
  profile?: AccountProfile;
  webapp_url: string;
}

/** Matches `core::AgentFolderLinks`. */
type AgentFolderLinks = "inside_projects" | "anywhere" | "none";

interface AppSettings {
  sync_mode: string;
  analytics_enabled: boolean;
  default_agents: string[];
  nvm_enabled: boolean;
  agent_folder_links: AgentFolderLinks;
  rules_folder_default: boolean;
  auto_commit_default: boolean;
}

const AGENT_FOLDER_LINK_OPTIONS: { value: AgentFolderLinks; label: string; description: string }[] = [
  {
    value: "inside_projects",
    label: "Only inside my projects (Recommended)",
    description: "Agents can link folders and files inside a registered project's folder.",
  },
  {
    value: "anywhere",
    label: "Anywhere",
    description: "Agents can link any folder except your home folder, system folders, app data folders and hidden folders.",
  },
  {
    value: "none",
    label: "Not allowed",
    description: "Only you can link folders and files, from the context editor.",
  },
];

function parseAgentFolderLinks(value: unknown): AgentFolderLinks {
  return value === "anywhere" || value === "none" ? value : "inside_projects";
}

const PAGES: { id: SettingsPage; label: string; icon: React.ReactNode; description: string }[] = [
  ...(flag("authentication")
    ? [
        {
          id: "account" as SettingsPage,
          label: "Account",
          icon: <UserCircle size={15} />,
          description: "Sign in to tryautomatic.app",
        },
      ]
    : []),
  {
    id: "sync",
    label: "Sync",
    icon: <RefreshCw size={15} />,
    description: "Sync mode & defaults",
  },
  {
    id: "providers",
    label: "Providers",
    icon: <Bot size={15} />,
    description: "Default providers",
  },
  {
    id: "agents",
    label: "Agents",
    icon: <Sparkles size={15} />,
    description: "API keys for in-app AI features",
  },
  {
    id: "appearance",
    label: "Appearance",
    icon: <Palette size={15} />,
    description: "Theme & color scheme",
  },
  {
    id: "app",
    label: "App",
    icon: <AppWindow size={15} />,
    description: "Updates & reset",
  },
  {
    id: "workspace",
    label: "Workspace",
    icon: <SquareTerminal size={15} />,
    description: "Agent sessions (beta)",
  },
  {
    id: "coding-agents",
    label: "Coding agents",
    icon: <Cpu size={15} />,
    description: "Sign-in, version & path",
  },
  {
    id: "work-types",
    label: "Work types",
    icon: <Briefcase size={15} />,
    description: "How new sessions work",
  },
  {
    id: "plugins",
    label: "Plugins",
    icon: <Puzzle size={15} />,
    description: "Enable & disable features",
  },
  {
    id: "cli",
    label: "Command Line",
    icon: <Terminal size={15} />,
    description: "Install the automatic CLI",
  },
  {
    id: "support",
    label: "Support",
    icon: <LifeBuoy size={15} />,
    description: "Get help",
  },
];

/** How the UI 2.0 menu groups the pages. Every page id must appear once. */
const MENU_GROUPS: readonly SettingsMenuGroup<SettingsPage>[] = [
  { title: "General", pages: ["account", "appearance", "app", "plugins"] },
  { title: "Projects", pages: ["sync", "providers"] },
  { title: "Agents", pages: ["agents", "workspace", "coding-agents", "work-types"] },
  { title: "Help and tools", pages: ["cli", "support"] },
];

/** Pages that show only while agents are on. */
const AGENT_SESSION_PAGES: readonly SettingsPage[] = ["coding-agents", "work-types"];

interface SettingsProps {
  onOpenWizard?: () => void;
  initialPage?: string | null;
  onInitialPageConsumed?: () => void;
}

export default function Settings({ onOpenWizard, initialPage, onInitialPageConsumed }: SettingsProps) {
  const ui2 = useUi2();
  const agentSessionsEnabled = useAgentSessionsEnabled();
  const [activePage, setActivePage] = useState<SettingsPage>(() => {
    if (initialPage && VALID_PAGES.includes(initialPage as SettingsPage)) {
      return initialPage as SettingsPage;
    }
    return "sync";
  });
  // Handle deep-link navigation when initialPage changes after mount
  useEffect(() => {
    if (!initialPage) return;
    if (VALID_PAGES.includes(initialPage as SettingsPage)) {
      setActivePage(initialPage as SettingsPage);
    }
    onInitialPageConsumed?.();
  }, [initialPage, onInitialPageConsumed]);
  // These pages show only while agents are on, so a link to one opens the
  // first page instead when they are off.
  useEffect(() => {
    if (AGENT_SESSION_PAGES.includes(activePage) && agentSessionsEnabled === false) setActivePage("sync");
  }, [activePage, agentSessionsEnabled]);

  const [settings, setSettings] = useState<AppSettings>({
    sync_mode: "symlink",
    analytics_enabled: true,
    default_agents: [],
    nvm_enabled: false,
    agent_folder_links: "inside_projects",
    rules_folder_default: false,
    auto_commit_default: false,
  });
  const [loading, setLoading] = useState(true);
  const [availableAgents, setAvailableAgents] = useState<AgentInfo[]>([]);
  const [showEraseDataModal, setShowEraseDataModal] = useState(false);
  const [showTermsModal, setShowTermsModal] = useState(false);
  const [showPrivacyModal, setShowPrivacyModal] = useState(false);
  const [showLicencesModal, setShowLicencesModal] = useState(false);
  const [eraseInput, setEraseInput] = useState("");
  const [eraseError, setEraseError] = useState<string | null>(null);
  const [eraseNotice, setEraseNotice] = useState<string | null>(null);
  const [erasingData, setErasingData] = useState(false);
  const eraseConfirmationMatches = eraseInput.trim().toLowerCase() === "erase";
  const [reinstallStatus, setReinstallStatus] = useState<"idle" | "running" | "done" | "error">("idle");
  const [reinstallError, setReinstallError] = useState("");
  const [analyticsConfigured, setAnalyticsConfigured] = useState<boolean | null>(null);
  const [newsletterEmail, setNewsletterEmail] = useState("");
  const [unsubscribeStatus, setUnsubscribeStatus] = useState<"idle" | "running" | "done" | "error">("idle");
  const [unsubscribeError, setUnsubscribeError] = useState("");

  // ── Account (webapp sign-in) state ──────────────────────────────────────
  const [accountStatus, setAccountStatus] = useState<AccountStatus | null>(null);
  const [accountBusy, setAccountBusy] = useState<"idle" | "signing-in" | "signing-out">("idle");
  const [accountError, setAccountError] = useState("");

  const [currentTheme, setCurrentTheme] = useState<Theme>(getStoredTheme);
  // The sidebar switcher can change the theme while Settings is open.
  useEffect(() => onThemeChanged(setCurrentTheme), []);

  const followSystem = currentTheme === "system";
  const projectNavLayout = useProjectNavLayout();

  const handleThemeChange = (theme: Theme) => {
    setCurrentTheme(theme);
    setStoredTheme(theme);
  };

  const handleFollowSystemToggle = () => {
    if (followSystem) {
      // Fall back to the default dark theme when opting out of system following
      handleThemeChange("dark");
    } else {
      handleThemeChange("system");
    }
  };

  // Update state — sourced from the shared UpdateContext
  const [appVersion, setAppVersion] = useState<string>("");
  const { status: updateStatus, updateInfo, errorMessage: updateError, checkAndDownload, restartApp } = useUpdate();
  const { log, update } = useTaskLog();

  useEffect(() => {
    async function loadSettings() {
      try {
        const raw: any = await invoke("read_settings");
        const agents = await invoke<AgentInfo[]>("list_agents");
        agents.sort((a, b) => a.label.localeCompare(b.label));
        setSettings({
          sync_mode: raw.sync_mode ?? raw.skill_sync_mode ?? "symlink",
          analytics_enabled: raw.analytics_enabled ?? true,
          default_agents: raw.default_agents ?? [],
          nvm_enabled: raw.nvm_enabled ?? false,
          agent_folder_links: parseAgentFolderLinks(raw.agent_folder_links),
          rules_folder_default: raw.rules_folder_default === true,
          auto_commit_default: raw.auto_commit_default === true,
        });
        setAvailableAgents(agents);
        setNewsletterEmail(raw.onboarding?.email ?? "");

        // Check if analytics API key was compiled into this build
        try {
          const configured = await invoke<boolean>("is_analytics_configured");
          setAnalyticsConfigured(configured);
        } catch {
          setAnalyticsConfigured(false);
        }
      } catch (e) {
        console.error("Failed to read settings", e);
      } finally {
        setLoading(false);
      }
    }
    loadSettings();
    getVersion()
      .then(setAppVersion)
      .catch(() => {});

    if (flag("authentication")) {
      // A failed read is not "signed out": the tokens may be stored. The
      // error is shown and no sign-in button is offered.
      invoke<AccountStatus>("account_status")
        .then(setAccountStatus)
        .catch((e) => setAccountError(String(e)));
    }
  }, []);

  async function handleSignIn() {
    setAccountBusy("signing-in");
    setAccountError("");
    try {
      const profile = await invoke<AccountProfile>("account_login");
      setAccountStatus((prev) => ({
        signed_in: true,
        profile,
        webapp_url: prev?.webapp_url ?? "",
      }));
    } catch (e) {
      setAccountError(String(e));
    } finally {
      setAccountBusy("idle");
    }
  }

  async function handleSignOut() {
    setAccountBusy("signing-out");
    setAccountError("");
    try {
      await invoke("account_logout");
      setAccountStatus((prev) => ({
        signed_in: false,
        webapp_url: prev?.webapp_url ?? "",
      }));
    } catch (e) {
      setAccountError(String(e));
      // The error says what happened. The status says what is stored now: a
      // sign-out that could not remove a token leaves the user signed in, so
      // the sign-out button is still there to try again.
      invoke<AccountStatus>("account_status")
        .then(setAccountStatus)
        .catch(() => {});
    } finally {
      setAccountBusy("idle");
    }
  }

  // `AppSettings` holds only the fields this page edits. Merge them into the
  // stored settings so fields owned by other pages (wizard state, agent
  // models, library version, …) are not reset to their defaults.
  async function persistSettings(updated: AppSettings) {
    try {
      const current: Record<string, unknown> = await invoke("read_settings");
      await invoke("write_settings", { settings: { ...current, ...updated } });
    } catch (e) {
      console.error("Failed to write settings", e);
    }
  }

  async function updateSyncMode(mode: string) {
    const updated = { ...settings, sync_mode: mode };
    setSettings(updated);
    trackSettingChanged("sync_mode", mode);
    await persistSettings(updated);
  }

  async function updateAnalyticsEnabled(enabled: boolean) {
    const updated = { ...settings, analytics_enabled: enabled };
    setSettings(updated);
    setAnalyticsEnabled(enabled);
    if (enabled) {
      trackSettingChanged("analytics_enabled", enabled);
    }
    await persistSettings(updated);
  }

  async function updateNvmEnabled(enabled: boolean) {
    const updated = { ...settings, nvm_enabled: enabled };
    setSettings(updated);
    trackSettingChanged("nvm_enabled", enabled);
    await persistSettings(updated);
  }

  async function updateRulesFolderDefault(enabled: boolean) {
    const updated = { ...settings, rules_folder_default: enabled };
    setSettings(updated);
    trackSettingChanged("rules_folder_default", enabled);
    await persistSettings(updated);
  }

  async function updateAutoCommitDefault(enabled: boolean) {
    const updated = { ...settings, auto_commit_default: enabled };
    setSettings(updated);
    trackSettingChanged("auto_commit_default", enabled);
    await persistSettings(updated);
  }

  async function updateAgentFolderLinks(value: AgentFolderLinks) {
    const updated = { ...settings, agent_folder_links: value };
    setSettings(updated);
    trackSettingChanged("agent_folder_links", value);
    await persistSettings(updated);
  }

  async function addDefaultAgent(id: string) {
    if (settings.default_agents.includes(id)) return;
    const updated = { ...settings, default_agents: [...settings.default_agents, id] };
    setSettings(updated);
    await persistSettings(updated);
  }

  async function removeDefaultAgent(index: number) {
    const updated = {
      ...settings,
      default_agents: settings.default_agents.filter((_, i) => i !== index),
    };
    setSettings(updated);
    await persistSettings(updated);
  }

  async function reinstallDefaultSkills() {
    setReinstallStatus("running");
    setReinstallError("");
    try {
      await invoke("reinstall_default_skills");
      setReinstallStatus("done");
      setTimeout(() => setReinstallStatus("idle"), 3000);
    } catch (e) {
      setReinstallError(String(e));
      setReinstallStatus("error");
    }
  }

  async function resetToFactorySettings() {
    const confirmed = await ask(
      "Reset all app settings to factory defaults? This will reset theme, analytics, default agents, and onboarding preferences.",
      { title: "Reset App Settings", kind: "warning" }
    );

    if (!confirmed) {
      return;
    }

    try {
      await invoke("reset_settings");
      const defaults: AppSettings = {
        sync_mode: "symlink",
        analytics_enabled: true,
        default_agents: [],
        nvm_enabled: false,
        agent_folder_links: "inside_projects",
        rules_folder_default: false,
        auto_commit_default: false,
      };
      setSettings(defaults);
      setAnalyticsEnabled(true);
      setCurrentTheme("system");
      setStoredTheme("system");
    } catch (e) {
      console.error("Failed to reset settings", e);
      await message(`Automatic could not reset your settings. ${String(e)}`, { title: "Reset Failed", kind: "error" });
    }
  }

  async function reinstallDefaults() {
    const confirmed = await ask(
      "Reinstall all bundled defaults? This will overwrite your Rules, Templates, Skills, bundled agents, Discover catalogues, and the Automatic MCP server with the versions shipped in this release. Projects and other data are not affected.",
      { title: "Reinstall Defaults", kind: "warning" }
    );

    if (!confirmed) {
      return;
    }

    const entryId = log("Reinstalling defaults…", "running");
    try {
      await invoke("reinstall_defaults");
      update(entryId, "Defaults reinstalled — Rules, Templates, Skills, bundled agents, Discover catalogues, and MCP server restored.", "success");
    } catch (e) {
      update(entryId, `Failed to reinstall defaults: ${e}`, "error");
    }
  }

  async function handleUnsubscribe() {
    if (!newsletterEmail) return;
    setUnsubscribeStatus("running");
    setUnsubscribeError("");
    try {
      await invoke("unsubscribe_newsletter", { email: newsletterEmail });
      // Clear the stored email in settings
      const raw: Record<string, unknown> = await invoke("read_settings");
      const onboarding = (raw.onboarding ?? {}) as Record<string, unknown>;
      onboarding.email = "";
      raw.onboarding = onboarding;
      await invoke("write_settings", { settings: raw });
      setNewsletterEmail("");
      setUnsubscribeStatus("done");
    } catch (e) {
      setUnsubscribeError(String(e));
      setUnsubscribeStatus("error");
    }
  }

  async function eraseAllData() {
    if (!eraseConfirmationMatches) {
      return;
    }

    setErasingData(true);
    setEraseError(null);
    try {
      const erased = await invoke<{ left_in_claude_code: string[] } | undefined>("erase_app_data");
      const defaults: AppSettings = {
        sync_mode: "symlink",
        analytics_enabled: true,
        default_agents: [],
        nvm_enabled: false,
        agent_folder_links: "inside_projects",
        rules_folder_default: false,
        auto_commit_default: false,
      };
      setSettings(defaults);
      setAnalyticsEnabled(true);
      setCurrentTheme("system");
      setStoredTheme("system");
      setEraseInput("");
      const leftInPlace = erased?.left_in_claude_code ?? [];
      if (leftInPlace.length > 0) {
        // The modal stays open so this is seen.
        setEraseNotice(`App data was erased. ${leftInPlaceNotice(leftInPlace)}`);
      } else {
        setShowEraseDataModal(false);
      }
    } catch (e) {
      console.error("Failed to erase app data", e);
      setEraseError(String(e));
    } finally {
      setErasingData(false);
    }
  }

  if (loading) {
    return <div className="flex-1 p-8 bg-bg-base">Loading...</div>;
  }

  const pages = PAGES.filter((page) => !AGENT_SESSION_PAGES.includes(page.id) || agentSessionsEnabled === true);

  return (
    <div className="flex flex-1 h-full bg-bg-base overflow-hidden text-text-base">
      {/* Sub-page sidebar */}
      {ui2 ? (
        <SettingsMenu groups={MENU_GROUPS} entries={pages} active={activePage} onSelect={setActivePage} />
      ) : (
      <div className="w-52 flex-shrink-0 border-r border-border-strong/40 flex flex-col py-3">
        <div className="px-3 mb-2">
          <span className="text-[11px] font-medium text-text-muted uppercase tracking-wider">
            Settings
          </span>
        </div>
        <nav className="flex flex-col gap-0.5 px-2">
          {pages.map((page) => {
            const isActive = activePage === page.id;
            return (
              <button
                key={page.id}
                onClick={() => setActivePage(page.id)}
                className={`flex items-center gap-2.5 px-2.5 py-2 rounded-md text-left transition-colors w-full ${
                  isActive
                    ? "bg-surface-active text-text-base"
                    : "text-text-muted hover:bg-surface-hover hover:text-text-base"
                }`}
              >
                <span className={isActive ? "text-brand" : "text-text-muted"}>
                  {page.icon}
                </span>
                <div className="flex flex-col min-w-0">
                  <span className="text-[13px] font-medium leading-tight">{page.label}</span>
                  <span className="text-[11px] text-text-muted leading-tight truncate">
                    {page.description}
                  </span>
                </div>
              </button>
            );
          })}
        </nav>
      </div>
      )}

      {/* Content area */}
      <div className="flex-1 overflow-y-auto h-full">
        {/* These have a list beside a detail pane, so they need more width. */}
        <div className={`p-8 ui2:px-8 ui2:py-7 ${AGENT_SESSION_PAGES.includes(activePage) ? "max-w-5xl" : "max-w-2xl"}`}>

          {/* ── Account page (gated by `authentication` flag) ─────────── */}
          {activePage === "account" && flag("authentication") && (
            <div>
              <h2 className="text-lg font-medium mb-1 text-text-base">Account</h2>
              <p className="text-[13px] text-text-muted mb-6">
                Sign in to your Automatic account to sync your library to the cloud.
              </p>

              {accountStatus === null ? (
                !accountError && <div className="text-[13px] text-text-muted">Loading…</div>
              ) : accountStatus.signed_in && accountStatus.profile ? (
                <div className="p-4 rounded-lg border border-border-strong/40 bg-bg-input-dark mb-4">
                  <div className="flex items-start justify-between gap-4">
                    <div className="min-w-0">
                      <div className="text-[13px] font-medium text-text-base truncate">
                        {accountStatus.profile.display_name}
                      </div>
                      {accountStatus.profile.email && (
                        <div className="text-[12px] text-text-muted truncate">
                          {accountStatus.profile.email}
                        </div>
                      )}
                      <div className="text-[11px] text-text-muted/80 mt-2">
                        Signed in to {accountStatus.webapp_url}
                      </div>
                    </div>
                    <button
                      onClick={handleSignOut}
                      disabled={accountBusy !== "idle"}
                      className="flex items-center gap-1.5 shrink-0 px-3 py-1.5 rounded-lg border border-border-strong/40 bg-bg-input-dark text-[12px] text-text-muted hover:border-danger hover:text-danger hover:bg-danger/10 transition-all disabled:opacity-50 disabled:cursor-not-allowed"
                    >
                      <LogOut size={13} />
                      {accountBusy === "signing-out" ? "Signing out…" : "Sign out"}
                    </button>
                  </div>
                </div>
              ) : (
                <div className="p-4 rounded-lg border border-border-strong/40 bg-bg-input-dark mb-4">
                  <p className="text-[13px] text-text-muted mb-3 leading-relaxed">
                    You are not signed in. Signing in opens your browser to
                    authorize Automatic desktop via{" "}
                    <span className="text-text-base font-mono text-[12px]">
                      {accountStatus.webapp_url}
                    </span>
                    .
                  </p>
                  <button
                    onClick={handleSignIn}
                    disabled={accountBusy !== "idle"}
                    className="px-4 py-2 rounded-lg bg-brand hover:bg-brand-hover text-white text-[13px] font-medium transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
                  >
                    {accountBusy === "signing-in" ? "Waiting for browser…" : "Sign in with Automatic"}
                  </button>
                </div>
              )}

              {accountError && (
                <div className="p-3 rounded-lg border border-danger bg-danger/10 text-[12px] text-danger">
                  {accountError}
                </div>
              )}
            </div>
          )}

          {/* ── Sync page ──────────────────────────────────────────── */}
          {activePage === "sync" && (
            <div>
              <h2 className={`text-lg font-medium mb-1 text-text-base ${UI2_PAGE_TITLE}`}>Sync</h2>
              <p className={`text-[13px] text-text-muted mb-6 ${UI2_PAGE_INTRO} ui2:mb-5`}>Configure how items are synced to your project agent directories.</p>

              <div className={`mb-8 ${UI2_SETTING_SECTION}`}>
                <h3 className={`text-sm font-medium mb-2 text-text-base ${UI2_SETTING_HEADING}`}>Sync Mode</h3>
                <p className={`text-[13px] text-text-muted mb-4 leading-relaxed ${UI2_SETTING_TEXT}`}>
                  Choose how skills and other items are applied to your project
                  agent directories. Symlinking ensures updates are immediately
                  reflected without needing a re-sync, while copying physically
                  duplicates the files.
                </p>

                <div className="flex flex-col gap-2">
                  <button
                    onClick={() => updateSyncMode("symlink")}
                    className={`flex flex-col items-start gap-1 p-4 rounded-lg border text-left transition-all ${UI2_OPTION} ${
                      settings.sync_mode === "symlink"
                        ? `border-brand bg-brand/10 ${UI2_OPTION_ON}`
                        : `border-border-strong/40 bg-bg-input-dark hover:border-border-strong hover:bg-surface-hover ${UI2_OPTION_OFF}`
                    }`}
                  >
                    <div className="text-[13px] font-medium text-text-base">
                      Symlink (Recommended)
                    </div>
                    <div className="text-[12px] text-text-muted">
                      Creates a reference to the global file. Updates apply instantly.
                    </div>
                  </button>

                  <button
                    onClick={() => updateSyncMode("copy")}
                    className={`flex flex-col items-start gap-1 p-4 rounded-lg border text-left transition-all ${UI2_OPTION} ${
                      settings.sync_mode === "copy"
                        ? `border-brand bg-brand/10 ${UI2_OPTION_ON}`
                        : `border-border-strong/40 bg-bg-input-dark hover:border-border-strong hover:bg-surface-hover ${UI2_OPTION_OFF}`
                    }`}
                  >
                    <div className="text-[13px] font-medium text-text-base">Copy</div>
                    <div className="text-[12px] text-text-muted">
                      Creates an independent physical copy of the files in the project.
                    </div>
                  </button>
                </div>
              </div>

              <ClaudeFoldersSettings />

              <RulesFolderDefaultToggle
                enabled={settings.rules_folder_default}
                onChange={(enabled) => void updateRulesFolderDefault(enabled)}
              />

              <AutoCommitDefaultToggle
                enabled={settings.auto_commit_default}
                onChange={(enabled) => void updateAutoCommitDefault(enabled)}
              />

              {/* Default Skills */}
              <div className={`mb-8 ${UI2_SETTING_SECTION} ${UI2_SETTING_SPLIT}`}>
                <h3 className={`text-sm font-medium mb-2 text-text-base ${UI2_SETTING_HEADING}`}>Default Skills</h3>
                <p className={`text-[13px] text-text-muted mb-4 leading-relaxed ${UI2_SETTING_TEXT}`}>
                  Reinstall all bundled default skills, overwriting any local edits with the
                  versions shipped in this release.
                </p>

                {reinstallStatus === "done" && (
                  <div className={`mb-3 p-3 rounded-lg border border-success bg-success/10 text-[13px] text-success ${UI2_SETTING_WIDE} ui2:mt-3 ui2:mb-0 ui2:text-success-text`}>
                    Default skills reinstalled successfully.
                  </div>
                )}
                {reinstallStatus === "error" && reinstallError && (
                  <div className={`mb-3 p-3 rounded-lg border border-danger bg-danger/10 text-[13px] text-danger ${UI2_SETTING_WIDE} ui2:mt-3 ui2:mb-0 ui2:text-danger-text`}>
                    {reinstallError}
                  </div>
                )}

                <button
                  onClick={reinstallDefaultSkills}
                  disabled={reinstallStatus === "running"}
                  className={`px-4 py-2 rounded-lg border border-border-strong/40 bg-bg-input-dark text-[13px] text-text-base hover:border-border-strong hover:bg-surface-hover transition-all disabled:opacity-50 disabled:cursor-not-allowed ${UI2_SETTING_SIDE_BUTTON} ${UI2_BUTTON} ui2:py-0 ui2:text-[12px]`}
                >
                  {reinstallStatus === "running" ? "Reinstalling..." : "Reinstall Default Skills"}
                </button>
              </div>
            </div>
          )}

          {/* ── Providers page ─────────────────────────────────────────── */}
          {activePage === "providers" && (
            <div>
              <h2 className={`text-lg font-medium mb-1 text-text-base ${UI2_PAGE_TITLE}`}>Providers</h2>
              <p className={`text-[13px] text-text-muted mb-6 ${UI2_PAGE_INTRO} ui2:mb-5`}>Configure default provider behaviour for new projects.</p>

              <div className={`mb-8 ${UI2_SETTING_SECTION}`}>
                <h3 className={`text-sm font-medium mb-2 text-text-base ${UI2_SETTING_HEADING}`}>Default Providers</h3>
                <p className={`text-[13px] text-text-muted mb-4 leading-relaxed ${UI2_SETTING_TEXT}`}>
                  These providers are automatically pre-selected when creating a new
                  project. You can add or remove providers per-project after creation.
                </p>
                <div data-ui2-panel className={`p-4 rounded-lg border border-border-strong/40 bg-bg-input-dark ${UI2_BARE}`}>
                  <AgentSelector
                    agentIds={settings.default_agents}
                    availableAgents={availableAgents}
                    onAdd={addDefaultAgent}
                    onRemove={removeDefaultAgent}
                    label="Default Providers"
                    emptyMessage="No default providers. New projects will start with no providers selected."
                  />
                </div>
              </div>
            </div>
          )}

          {/* ── Agents page ────────────────────────────────────────────── */}
          {activePage === "agents" && <SettingsAgents />}

          {/* ── App page ────────────────────────────────────────────── */}
          {/* ── Workspace page ─────────────────────────────────────────── */}
          {activePage === "workspace" && <SettingsWorkspace />}

          {/* ── Coding agents page ─────────────────────────────────────── */}
          {activePage === "coding-agents" && agentSessionsEnabled === true && <SettingsCodingAgents />}

          {/* ── Work types page ────────────────────────────────────────── */}
          {activePage === "work-types" && agentSessionsEnabled === true && <SettingsWorkTypes />}

          {/* ── Plugins page ────────────────────────────────────────────── */}
          {activePage === "plugins" && <SettingsPlugins />}

          {/* ── Command Line page ──────────────────────────────────────── */}
          {activePage === "cli" && <SettingsCommandLine />}

          {/* ── Support page ──────────────────────────────────────────── */}
          {activePage === "support" && (
            <div>
              <h2 className={`text-lg font-medium mb-1 text-text-base ${UI2_PAGE_TITLE}`}>Support</h2>
              <p className={`text-[13px] text-text-muted mb-8 ${UI2_PAGE_INTRO} ui2:mb-5`}>
                Need help? Choose one of the options below to get in touch.
              </p>

              <div className="space-y-3 ui2:space-y-0 ui2:pb-4">
                <a
                  href="https://github.com/velvet-tiger/automatic/issues"
                  target="_blank"
                  rel="noopener noreferrer"
                  className={`block w-full text-left bg-bg-input border border-border-strong/40 rounded-lg p-5 hover:border-border-strong transition-colors group no-underline ${UI2_SETTING_ROW}`}
                >
                  <div className="flex items-start gap-4">
                    <div className="mt-0.5 text-text-muted group-hover:text-text-base transition-colors">
                      <svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"><circle cx="12" cy="12" r="10"/><line x1="12" y1="8" x2="12" y2="12"/><line x1="12" y1="16" x2="12.01" y2="16"/></svg>
                    </div>
                    <div className="flex-1 min-w-0">
                      <div className="flex items-center gap-2 mb-1">
                        <span className="text-[14px] font-medium text-text-base">GitHub Issues</span>
                      </div>
                      <p className="text-[13px] text-text-muted leading-relaxed">
                        Report bugs, request features, or browse existing issues on our GitHub repository.
                      </p>
                    </div>
                  </div>
                </a>

                <a
                  href="https://discord.gg/bAhmvZTmcC"
                  target="_blank"
                  rel="noopener noreferrer"
                  className={`block w-full text-left bg-bg-input border border-border-strong/40 rounded-lg p-5 hover:border-border-strong transition-colors group no-underline ${UI2_SETTING_ROW}`}
                >
                  <div className="flex items-start gap-4">
                    <div className="mt-0.5 text-text-muted group-hover:text-text-base transition-colors">
                      <svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"><path d="M7.9 20A9 9 0 1 0 4 16.1L2 22Z"/></svg>
                    </div>
                    <div className="flex-1 min-w-0">
                      <div className="flex items-center gap-2 mb-1">
                        <span className="text-[14px] font-medium text-text-base">Discord Community</span>
                      </div>
                      <p className="text-[13px] text-text-muted leading-relaxed">
                        Join our Discord server to chat with the team and other users, ask questions, and share feedback.
                      </p>
                    </div>
                  </div>
                </a>
              </div>

              {/* Analytics opt-in toggle */}
              <div className={`mt-8 ${UI2_SETTING_SECTION}`}>
                <h3 className={`text-sm font-medium mb-2 text-text-base ${UI2_SETTING_HEADING}`}>Usage Analytics</h3>
                <button
                  onClick={() => updateAnalyticsEnabled(!settings.analytics_enabled)}
                  className={`flex items-center justify-between w-full p-4 rounded-lg border text-left transition-all ${UI2_SETTING_ROW} ${
                    settings.analytics_enabled
                      ? "border-brand bg-brand/10"
                      : "border-border-strong/40 bg-bg-input-dark hover:border-border-strong hover:bg-surface-hover"
                  }`}
                >
                  <div>
                    <div className="text-[13px] font-medium text-text-base">
                      Anonymous usage analytics
                    </div>
                    <div className="text-[12px] text-text-muted">
                      {settings.analytics_enabled
                        ? "Enabled — thank you for helping improve Automatic"
                        : "Disabled — no usage data is collected"}
                    </div>
                  </div>
                  <div
                    className={`relative flex-shrink-0 w-10 h-5 rounded-full transition-colors ${
                      settings.analytics_enabled ? "bg-brand" : `bg-surface-active ${UI2_SWITCH_OFF}`
                    }`}
                  >
                    <div
                      className={`absolute top-0.5 w-4 h-4 rounded-full bg-white shadow transition-all ${
                        settings.analytics_enabled ? "left-5" : "left-0.5"
                      }`}
                    />
                  </div>
                </button>

                {settings.analytics_enabled && analyticsConfigured === false && (
                  <div className="mt-3 p-3 rounded-lg border border-warning/40 bg-warning/10 text-[12px] text-warning ui2:text-warning-text">
                    Analytics is enabled but no API key was compiled into this build.
                    Events will not be sent. This is expected in local development.
                  </div>
                )}
              </div>

              {/* Newsletter subscription management */}
              <div className={`mt-8 ${UI2_SETTING_SECTION}`}>
                <h3 className={`text-sm font-medium mb-2 text-text-base ${UI2_SETTING_HEADING}`}>Newsletter</h3>
                {newsletterEmail ? (
                  <div className={`p-4 rounded-lg border border-border-strong/40 bg-bg-input-dark ${UI2_BOX}`}>
                    <p className="text-[13px] text-text-muted mb-3">
                      You are subscribed to the Automatic newsletter
                      as <span className="text-text-base font-medium">{newsletterEmail}</span>.
                    </p>
                    {unsubscribeStatus === "done" && (
                      <div className="mb-3 p-3 rounded-lg border border-success bg-success/10 text-[13px] text-success ui2:text-success-text">
                        Successfully unsubscribed.
                      </div>
                    )}
                    {unsubscribeStatus === "error" && unsubscribeError && (
                      <div className="mb-3 p-3 rounded-lg border border-danger bg-danger/10 text-[13px] text-danger ui2:text-danger-text">
                        {unsubscribeError}
                      </div>
                    )}
                    <button
                      onClick={handleUnsubscribe}
                      disabled={unsubscribeStatus === "running"}
                      className={`px-4 py-2 rounded-lg border border-border-strong/40 bg-bg-input-dark text-[13px] text-text-base hover:border-danger hover:bg-danger/10 hover:text-danger transition-all disabled:opacity-50 disabled:cursor-not-allowed ${UI2_BUTTON} ui2:py-0 ui2:text-[12px]`}
                    >
                      {unsubscribeStatus === "running" ? "Unsubscribing..." : "Unsubscribe"}
                    </button>
                  </div>
                ) : (
                  <p className="text-[13px] text-text-muted">
                    {unsubscribeStatus === "done"
                      ? "You have been unsubscribed from the Automatic newsletter."
                      : "You are not subscribed to the Automatic newsletter."}
                  </p>
                )}
              </div>

              <div className="mt-8 pt-6 border-t border-border-strong/20 ui2:mt-0 ui2:border-line ui2:pt-5 flex items-center gap-4">
                <button
                  onClick={() => setShowPrivacyModal(true)}
                  className="text-[13px] text-text-muted hover:text-text-base transition-colors"
                >
                  <Shield size={14} className="inline-block mr-1.5 -mt-0.5" />
                  Privacy Policy
                </button>
                <button
                  onClick={() => setShowTermsModal(true)}
                  className="text-[13px] text-text-muted hover:text-text-base transition-colors"
                >
                  <FileText size={14} className="inline-block mr-1.5 -mt-0.5" />
                  Terms of Service
                </button>
                <button
                  onClick={() => setShowLicencesModal(true)}
                  className="text-[13px] text-text-muted hover:text-text-base transition-colors"
                >
                  <Scale size={14} className="inline-block mr-1.5 -mt-0.5" />
                  Open-source licences
                </button>
              </div>
            </div>
          )}

          {/* ── Appearance page ──────────────────────────────────────── */}
          {activePage === "appearance" && (
            <div>
              <h2 className={`text-lg font-medium mb-1 text-text-base ${UI2_PAGE_TITLE}`}>Appearance</h2>
              <p className={`text-[13px] text-text-muted mb-6 ${UI2_PAGE_INTRO} ui2:mb-5`}>
                Choose the color scheme, layout and fonts for the application interface.
              </p>

              <Ui2Setting />

              {/* Follow system toggle */}
              <button
                onClick={handleFollowSystemToggle}
                className={`flex items-center justify-between w-full p-4 rounded-lg border text-left transition-all mb-4 ${UI2_SETTING_ROW} ${
                  followSystem
                    ? "border-brand bg-brand/10"
                    : "border-border-strong/40 bg-bg-input-dark hover:border-border-strong hover:bg-surface-hover"
                }`}
              >
                <div>
                  <div className="text-[13px] font-medium text-text-base">Follow system</div>
                  <div className="text-[12px] text-text-muted">
                    {followSystem
                      ? "Automatically switches between Dark and Light based on your OS setting"
                      : "Using a manually selected theme"}
                  </div>
                </div>
                <div
                  className={`relative flex-shrink-0 w-10 h-5 rounded-full transition-colors ${
                    followSystem ? "bg-brand" : `bg-surface-active ${UI2_SWITCH_OFF}`
                  }`}
                >
                  <div
                    className={`absolute top-0.5 w-4 h-4 rounded-full bg-white shadow transition-all ${
                      followSystem ? "left-5" : "left-0.5"
                    }`}
                  />
                </div>
              </button>

              {/* Manual theme grid — disabled when following system */}
              <div className={`grid grid-cols-2 gap-4 transition-opacity ui2:mb-5 ${followSystem ? "opacity-40 pointer-events-none" : ""}`}>
                {availableThemes(new Date()).map((theme) => {
                  const isActive = !followSystem && currentTheme === theme.id;
                  return (
                    <button
                      key={theme.id}
                      onClick={() => handleThemeChange(theme.id)}
                      className={`flex flex-col text-left p-4 rounded-xl border transition-all ${UI2_OPTION} ${
                        isActive
                          ? `border-brand bg-brand/10 ring-1 ring-brand/50 ${UI2_OPTION_ON} ui2:ring-0`
                          : `border-border-strong/40 bg-bg-input-dark hover:border-border-strong hover:bg-surface-hover ${UI2_OPTION_OFF}`
                      }`}
                    >
                      <div className="flex items-center gap-3 mb-2">
                        <div
                          className="w-4 h-4 rounded-full border border-black/20"
                          style={{ backgroundColor: theme.colors.primary }}
                        />
                        <div
                          className="w-4 h-4 rounded-full border border-black/20 -ml-5"
                          style={{ backgroundColor: theme.colors.surface }}
                        />
                        <span className="text-[13px] font-medium text-text-base">
                          {theme.name}
                        </span>
                      </div>
                      <span className="text-[12px] text-text-muted line-clamp-2">
                        {theme.description}
                      </span>
                    </button>
                  );
                })}
              </div>

              {/* Project navigation layout */}
              <div className={`mt-10 ${UI2_SETTING_SECTION}`}>
                <h3 className={`text-sm font-medium mb-2 text-text-base ${UI2_SETTING_HEADING}`}>Project navigation</h3>
                <p className={`text-[13px] text-text-muted mb-4 leading-relaxed ${UI2_SETTING_TEXT}`}>
                  Choose where the primary project navigation (Summary, Instructions, Rules, and so on) appears when a project is open.
                </p>
                <div className="grid grid-cols-2 gap-4">
                  {(["horizontal", "sidebar"] as ProjectNavLayout[]).map((layout) => {
                    const isActive = projectNavLayout === layout;
                    const label = layout === "horizontal" ? "Horizontal tabs" : "Left sidebar";
                    const description =
                      layout === "horizontal"
                        ? "Tabs run along the top of the project pane."
                        : "Nav sits in a vertical sidebar on the left of the project pane.";
                    return (
                      <button
                        key={layout}
                        onClick={() => setProjectNavLayout(layout)}
                        className={`flex flex-col text-left p-4 rounded-xl border transition-all ${UI2_OPTION} ${
                          isActive
                            ? `border-brand bg-brand/10 ring-1 ring-brand/50 ${UI2_OPTION_ON} ui2:ring-0`
                            : `border-border-strong/40 bg-bg-input-dark hover:border-border-strong hover:bg-surface-hover ${UI2_OPTION_OFF}`
                        }`}
                      >
                        <div className="text-[13px] font-medium text-text-base mb-1">{label}</div>
                        <span className="text-[12px] text-text-muted">{description}</span>
                      </button>
                    );
                  })}
                </div>
              </div>

              <SettingsTypography />
            </div>
          )}

          {activePage === "app" && (
            <div>
              <h2 className={`text-lg font-medium mb-1 text-text-base ${UI2_PAGE_TITLE}`}>App</h2>
              <p className={`text-[13px] text-text-muted mb-6 ${UI2_PAGE_INTRO} ui2:mb-5`}>Application updates and reset options.</p>

              {/* Analytics */}
              <div className={`mb-8 ${UI2_SETTING_SECTION}`}>
                <h3 className={`text-sm font-medium mb-2 text-text-base ${UI2_SETTING_HEADING}`}>Analytics</h3>
                <p className={`text-[13px] text-text-muted mb-4 leading-relaxed ${UI2_SETTING_TEXT}`}>
                  Help us improve Automatic by sharing anonymous usage data. No
                  personal information, file contents, or project names are ever
                  collected. Analytics are always disabled during local development.
                </p>

                <button
                  onClick={() => updateAnalyticsEnabled(!settings.analytics_enabled)}
                  className={`flex items-center justify-between w-full p-4 rounded-lg border text-left transition-all ${UI2_SETTING_ROW} ${
                    settings.analytics_enabled
                      ? "border-brand bg-brand/10"
                      : "border-border-strong/40 bg-bg-input-dark hover:border-border-strong hover:bg-surface-hover"
                  }`}
                >
                  <div>
                    <div className="text-[13px] font-medium text-text-base">
                      Anonymous usage analytics
                    </div>
                    <div className="text-[12px] text-text-muted">
                      {settings.analytics_enabled
                        ? "Enabled — thank you for helping improve Automatic"
                        : "Disabled"}
                    </div>
                  </div>

                  {/* Toggle pill */}
                  <div
                    className={`relative flex-shrink-0 w-10 h-5 rounded-full transition-colors ${
                      settings.analytics_enabled ? "bg-brand" : `bg-surface-active ${UI2_SWITCH_OFF}`
                    }`}
                  >
<div
                    className={`absolute top-0.5 w-4 h-4 rounded-full bg-white shadow transition-all ${
                      settings.analytics_enabled ? "left-5" : "left-0.5"
                    }`}
                  />
                </div>
                </button>
                
                {/* Warning if analytics is enabled but not configured */}
                {settings.analytics_enabled && analyticsConfigured === false && (
                  <div className="mt-3 p-3 rounded-lg border border-warning/40 bg-warning/10 text-[12px] text-warning ui2:text-warning-text">
                    Analytics is enabled but no API key was compiled into this build. 
                    Events will not be sent. This is expected in local development.
                  </div>
                )}
              </div>

              {/* Node version (nvm) */}
              <div className={`mb-8 ${UI2_SETTING_SECTION}`}>
                <h3 className={`text-sm font-medium mb-2 text-text-base ${UI2_SETTING_HEADING}`}>Node Version</h3>
                <p className={`text-[13px] text-text-muted mb-4 leading-relaxed ${UI2_SETTING_TEXT}`}>
                  Run Dev Servers with the Node version named in the project's{" "}
                  <code>.nvmrc</code> or <code>.node-version</code> file, using the
                  versions installed by nvm. Projects without a version file are not
                  affected. A server will not start if its version is not installed.
                </p>

                <button
                  onClick={() => updateNvmEnabled(!settings.nvm_enabled)}
                  className={`flex items-center justify-between w-full p-4 rounded-lg border text-left transition-all ${UI2_SETTING_ROW} ${
                    settings.nvm_enabled
                      ? "border-brand bg-brand/10"
                      : "border-border-strong/40 bg-bg-input-dark hover:border-border-strong hover:bg-surface-hover"
                  }`}
                >
                  <div>
                    <div className="text-[13px] font-medium text-text-base">
                      Use nvm for Dev Servers
                    </div>
                    <div className="text-[12px] text-text-muted">
                      {settings.nvm_enabled
                        ? "Enabled. Dev Servers use the project's nvm version."
                        : "Disabled. Dev Servers use the Node on Automatic's PATH."}
                    </div>
                  </div>

                  <div
                    className={`relative flex-shrink-0 w-10 h-5 rounded-full transition-colors ${
                      settings.nvm_enabled ? "bg-brand" : `bg-surface-active ${UI2_SWITCH_OFF}`
                    }`}
                  >
                    <div
                      className={`absolute top-0.5 w-4 h-4 rounded-full bg-white shadow transition-all ${
                        settings.nvm_enabled ? "left-5" : "left-0.5"
                      }`}
                    />
                  </div>
                </button>
              </div>

              {/* Folders agents may link into contexts */}
              <div className={`mb-8 ${UI2_SETTING_SECTION}`}>
                <h3 className={`text-sm font-medium mb-2 text-text-base ${UI2_SETTING_HEADING}`}>Folders Agents Can Link</h3>
                <p className={`text-[13px] text-text-muted mb-4 leading-relaxed ${UI2_SETTING_TEXT}`}>
                  Agents can link folders and files into a context when you ask them to. Every agent the
                  context is attached to can then read the Markdown and text files in them. Choose where
                  agents may link from. Items an agent adds are marked in the context editor.
                </p>

                <div className="flex flex-col gap-2" role="radiogroup" aria-label="Folders agents can link">
                  {AGENT_FOLDER_LINK_OPTIONS.map((option) => (
                    <button
                      key={option.value}
                      role="radio"
                      aria-checked={settings.agent_folder_links === option.value}
                      onClick={() => void updateAgentFolderLinks(option.value)}
                      className={`flex flex-col items-start gap-1 p-4 rounded-lg border text-left transition-all ${UI2_OPTION} ${
                        settings.agent_folder_links === option.value
                          ? `border-brand bg-brand/10 ${UI2_OPTION_ON}`
                          : `border-border-strong/40 bg-bg-input-dark hover:border-border-strong hover:bg-surface-hover ${UI2_OPTION_OFF}`
                      }`}
                    >
                      <div className="text-[13px] font-medium text-text-base">{option.label}</div>
                      <div className="text-[12px] text-text-muted">{option.description}</div>
                    </button>
                  ))}
                </div>
              </div>

              {/* App Updates */}
              <div className={`mb-8 ${UI2_SETTING_SECTION}`}>
                <h3 className={`text-sm font-medium mb-2 text-text-base ${UI2_SETTING_HEADING}`}>App Updates</h3>

                <div className="flex flex-wrap items-center gap-x-3 gap-y-1 mb-4">
                  {appVersion && (
                    <span className="text-[12px] text-text-muted">
                      Version {appVersion}
                    </span>
                  )}
                  {updateStatus === "up-to-date" && (
                    <span className="text-[12px] text-success ui2:text-success-text">Up to date</span>
                  )}
                  <a
                    href={LATEST_RELEASE_URL}
                    onClick={handleExternalLinkClick(LATEST_RELEASE_URL)}
                    className={`text-[12px] text-brand hover:underline ${UI2_LINK}`}
                  >
                    View changelog
                  </a>
                  <a
                    href={NEW_ISSUE_URL}
                    onClick={handleExternalLinkClick(NEW_ISSUE_URL)}
                    className={`text-[12px] text-brand hover:underline ${UI2_LINK}`}
                  >
                    Report an issue
                  </a>
                </div>

                {/* Downloading in background */}
                {updateStatus === "downloading" && updateInfo && (
                  <div className="mb-4 p-4 rounded-lg border border-brand/40 bg-brand/5 text-[13px] text-text-muted">
                    Downloading {updateInfo.version}…
                  </div>
                )}
                {updateStatus === "downloading" && !updateInfo && (
                  <div className={`mb-4 p-4 rounded-lg border border-border-strong/40 bg-bg-input-dark text-[13px] text-text-muted ${UI2_BOX}`}>
                    Downloading update…
                  </div>
                )}

                {/* Ready — prompt restart (also shown via UpdateToast globally) */}
                {updateStatus === "ready" && (
                  <div className="mb-4 p-4 rounded-lg border border-success bg-success/10">
                    <div className="text-[13px] font-medium text-text-base mb-1">
                      Update installed
                      {updateInfo ? ` — v${updateInfo.version}` : ""}
                    </div>
                    {updateInfo?.notes && (
                      <div className={`text-[12px] text-text-muted mb-3 leading-relaxed ${UI2_SETTING_TEXT}`}>
                        <MarkdownPreview content={updateInfo.notes} className="py-1" />
                      </div>
                    )}
                    <p className="text-[12px] text-text-muted mb-3">
                      Restart Automatic to apply the update.
                    </p>
                    <button
                      onClick={restartApp}
                      className="px-3 py-1.5 rounded text-[12px] font-medium bg-success text-white hover:bg-success-active transition-colors"
                    >
                      Restart Now
                    </button>
                  </div>
                )}

                {/* Error */}
                {updateStatus === "error" && updateError && (
                  <div className="mb-4 p-4 rounded-lg border border-danger bg-danger/10 text-[13px] text-danger ui2:text-danger-text">
                    {updateError}
                  </div>
                )}

                {/* Check button — hidden while downloading or ready */}
                {updateStatus !== "downloading" && updateStatus !== "ready" && (
                  <button
                    onClick={checkAndDownload}
                    disabled={updateStatus === "checking"}
                    className={`px-4 py-2 rounded-lg border border-border-strong/40 bg-bg-input-dark text-[13px] text-text-base hover:border-border-strong hover:bg-surface-hover transition-all disabled:opacity-50 disabled:cursor-not-allowed ${UI2_BUTTON} ui2:py-0 ui2:text-[12px]`}
                  >
                    {updateStatus === "checking" ? "Checking…" : "Check for Updates"}
                  </button>
                )}
              </div>

              {/* Setup Wizard */}
              {onOpenWizard && (
                <div className={`mb-8 ${UI2_SETTING_SECTION} ${UI2_SETTING_SPLIT}`}>
                  <h3 className={`text-sm font-medium mb-2 text-text-base ${UI2_SETTING_HEADING}`}>Setup Wizard</h3>
                  <p className={`text-[13px] text-text-muted mb-4 leading-relaxed ${UI2_SETTING_TEXT}`}>
                    Re-run the initial setup wizard to reconfigure your preferences.
                  </p>
                  <button
                    onClick={onOpenWizard}
                    className={`px-4 py-2 rounded-lg border border-border-strong/40 bg-bg-input-dark text-[13px] text-text-base hover:border-border-strong hover:bg-surface-hover transition-all ${UI2_SETTING_SIDE_BUTTON} ${UI2_BUTTON} ui2:py-0 ui2:text-[12px]`}
                  >
                    Run Setup Wizard
                  </button>
                </div>
              )}

              {/* Reset */}
              <div className={`mb-8 ${UI2_SETTING_SECTION} ${UI2_SETTING_SPLIT}`}>
                <h3 className={`text-sm font-medium mb-2 text-text-base ${UI2_SETTING_HEADING}`}>Reset</h3>
                <p className={`text-[13px] text-text-muted mb-4 leading-relaxed ${UI2_SETTING_TEXT}`}>
                  Restore Automatic to factory defaults for app settings.
                </p>
                <button
                  onClick={resetToFactorySettings}
                  className={`px-4 py-2 rounded-lg border border-danger/60 bg-danger/10 text-[13px] text-danger hover:bg-danger/20 transition-all ${UI2_SETTING_SIDE_BUTTON} ${UI2_PRIMARY_BUTTON} ui2:shrink-0 ui2:py-0 ui2:text-[12px] ui2:text-danger-text`}
                >
                  Reset to Factory Settings
                </button>

                <div className={`mt-4 ${UI2_SETTING_WIDE} ui2:flex ui2:items-center ui2:justify-between ui2:gap-8`}>
                  <p className={`text-[13px] text-text-muted mb-3 leading-relaxed ${UI2_SETTING_TEXT} ui2:mb-0`}>
                    Overwrite bundled Rules, Templates, Skills, bundled agents, Discover catalogues, and the Automatic MCP server with the versions shipped in this release. Projects and other data are not affected.
                  </p>
                  <button
                    onClick={reinstallDefaults}
                    className={`px-4 py-2 rounded-lg border border-danger/60 bg-danger/10 text-[13px] text-danger hover:bg-danger/20 transition-all ${UI2_PRIMARY_BUTTON} ui2:shrink-0 ui2:py-0 ui2:text-[12px] ui2:text-danger-text`}
                  >
                    Reinstall Defaults
                  </button>
                </div>

                <div className={`mt-4 ${UI2_SETTING_WIDE} ui2:flex ui2:items-center ui2:justify-between ui2:gap-8`}>
                  <p className={`text-[12px] text-text-muted mb-3 leading-relaxed ${UI2_SETTING_TEXT} ui2:mb-0`}>
                    Permanently delete all local Automatic app data.
                  </p>
                  <button
                    onClick={() => {
                      setEraseInput("");
                      setEraseError(null);
                      setEraseNotice(null);
                      setShowEraseDataModal(true);
                    }}
                    className={`px-4 py-2 rounded-lg border border-danger bg-danger/20 text-[13px] text-danger hover:bg-danger/30 transition-all ${UI2_PRIMARY_BUTTON} ui2:shrink-0 ui2:py-0 ui2:text-[12px] ui2:text-danger-text`}
                  >
                    Erase Data
                  </button>
                </div>
              </div>
            </div>
          )}

        </div>
      </div>

      {showEraseDataModal && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/60"
          onClick={(e) => {
            if (e.target === e.currentTarget && !erasingData) {
              setShowEraseDataModal(false);
              setEraseInput("");
            }
          }}
        >
          <div className="w-full max-w-md mx-4 rounded-xl border border-border-strong/40 bg-bg-input p-5 shadow-2xl">
            <div className="flex items-center justify-between mb-3">
              <h3 className="text-[14px] font-semibold text-text-base">Erase App Data</h3>
              <button
                onClick={() => {
                  if (erasingData) return;
                  setShowEraseDataModal(false);
                  setEraseInput("");
                }}
                className="p-1 rounded text-text-muted hover:text-text-base transition-colors"
              >
                <X size={16} />
              </button>
            </div>

            <p className="text-[12px] text-text-muted leading-relaxed mb-3">
              This permanently deletes local Automatic data (projects registry, memories, activity, plugin/session files, and Discover caches) and restores bundled defaults, including rules, templates, collections, and Discover catalogues.
            </p>
            <p className="text-[12px] text-text-muted leading-relaxed mb-3">
              To confirm, type <span className="font-mono text-text-base">erase</span> below.
            </p>

            <input
              type="text"
              value={eraseInput}
              onChange={(e) => setEraseInput(e.target.value)}
              placeholder="type erase"
              className="w-full text-[13px] text-text-base font-mono bg-bg-base border border-border-strong/40 rounded px-3 py-2 focus:outline-none focus:border-danger"
              autoFocus
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
            />

            {eraseError && (
              <p role="alert" className="text-[12px] text-danger leading-relaxed mt-3 ui2:text-danger-text">{eraseError}</p>
            )}
            {eraseNotice && (
              <p className="text-[12px] text-text-muted leading-relaxed mt-3">{eraseNotice}</p>
            )}

            <div className="flex items-center justify-end gap-2 mt-4">
              <button
                onClick={() => {
                  if (erasingData) return;
                  setShowEraseDataModal(false);
                  setEraseInput("");
                }}
                className="px-3 py-1.5 text-[12px] font-medium rounded bg-bg-sidebar text-text-muted hover:text-text-base hover:bg-surface-hover transition-colors"
              >
                Cancel
              </button>
              <button
                onClick={eraseAllData}
                disabled={erasingData || !eraseConfirmationMatches}
                className="px-3 py-1.5 text-[12px] font-medium rounded bg-danger text-white hover:bg-danger/90 disabled:opacity-50 disabled:cursor-not-allowed transition-colors"
              >
                {erasingData ? "Erasing..." : "Erase Data"}
              </button>
            </div>
          </div>
        </div>
      )}

      {showLicencesModal && <OpenSourceLicences onClose={() => setShowLicencesModal(false)} />}

      {showPrivacyModal && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/60"
          onClick={(e) => {
            if (e.target === e.currentTarget) setShowPrivacyModal(false);
          }}
        >
          <div className="w-full max-w-2xl mx-4 max-h-[80vh] flex flex-col rounded-xl border border-border-strong/40 bg-bg-input shadow-2xl">
            <div className="flex items-center justify-between px-5 py-4 border-b border-border-strong/40">
              <h3 className="text-[14px] font-semibold text-text-base">Privacy Policy</h3>
              <button
                onClick={() => setShowPrivacyModal(false)}
                className="p-1 rounded text-text-muted hover:text-text-base transition-colors"
              >
                <X size={16} />
              </button>
            </div>

            <div className="flex-1 overflow-y-auto px-5 py-5 custom-scrollbar">
              <div className="space-y-6 text-[13px] text-text-muted leading-relaxed">
                <p>
                  Automatic is a desktop application that manages AI agent configuration locally on your machine.
                  Your privacy is important to us. This policy explains what data Automatic collects, how it is
                  used, and how you can control it.
                </p>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">Local-First Architecture</h3>
                  <p>
                    All project configuration, skills, rules, templates, and MCP server settings are stored
                    locally on your machine. Automatic does not upload your project files, source code, or agent
                    configurations to any external server. Data is stored across three locations:
                  </p>
                  <ul className="list-disc list-inside mt-2 space-y-1.5 ml-2">
                    <li>
                      <code className="text-xs bg-bg-input px-1.5 py-0.5 rounded border border-border-strong/40">~/.agents/</code> holds skills
                      installed by other tools, such as npx skills add. Automatic reads them and creates no skills there
                    </li>
                    <li>
                      <code className="text-xs bg-bg-input px-1.5 py-0.5 rounded border border-border-strong/40">~/.automatic/</code> holds the
                      global library of skills, rules, templates, MCP server configs, and project registrations, plus application
                      settings, credentials, and internal state
                    </li>
                    <li>
                      <code className="text-xs bg-bg-input px-1.5 py-0.5 rounded border border-border-strong/40">&lt;project&gt;/.automatic.json</code> — per-project
                      configuration you can commit with your code
                    </li>
                    <li>
                      <code className="text-xs bg-bg-input px-1.5 py-0.5 rounded border border-border-strong/40">&lt;project&gt;/.automatic/</code> — per-project
                      state and files synced into each project directory
                    </li>
                  </ul>
                </div>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">Analytics</h3>
                  <p>
                    Automatic may collect anonymous usage analytics (such as which features are used and how
                    often) to help improve the application. Analytics collection is <strong className="text-text-base">opt-in</strong> and
                    can be enabled or disabled at any time in{" "}
                    <strong className="text-text-base">Settings &gt; Support</strong>.
                  </p>
                  <p className="mt-2">
                    When enabled, analytics data is sent to Amplitude. This data does not include your source
                    code, file contents, project names, or any personally identifiable information beyond an
                    anonymous user identifier.
                  </p>
                </div>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">Network Requests</h3>
                  <p>Automatic may make network requests for the following purposes:</p>
                  <ul className="list-disc list-inside mt-2 space-y-1.5 ml-2">
                    <li>Checking for application updates</li>
                    <li>Browsing the Skill Store, Discover Templates, and Discover MCP Servers</li>
                    <li>Sending anonymous analytics (when opted in)</li>
                    <li>OAuth authentication for credential storage</li>
                  </ul>
                  <p className="mt-2">
                    No data is sent unless you initiate one of these actions or have opted in to analytics.
                  </p>
                </div>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">Credentials &amp; API Keys</h3>
                  <p>
                    API keys and credentials you configure are stored locally using your operating system&apos;s
                    secure credential storage (e.g. macOS Keychain). Automatic does not transmit your API keys
                    to any third party. Keys are only used to authenticate with the services you configure.
                  </p>
                </div>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">Third-Party Services</h3>
                  <p>
                    When you connect MCP servers or AI providers, those services have their own privacy policies.
                    Automatic facilitates the connection but does not control how those services handle your data.
                    We recommend reviewing the privacy policies of any third-party services you connect.
                  </p>
                </div>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">Data Deletion</h3>
                  <p>
                    Since all data is stored locally, you can delete it at any time by removing
                    the <code className="text-xs bg-bg-input px-1.5 py-0.5 rounded border border-border-strong/40">~/.automatic/</code> directory,
                    or using the <strong className="text-text-base">Erase All Data</strong> option in Settings.
                    Per-project data in <code className="text-xs bg-bg-input px-1.5 py-0.5 rounded border border-border-strong/40">.automatic.json</code> files
                    and <code className="text-xs bg-bg-input px-1.5 py-0.5 rounded border border-border-strong/40">.automatic/</code> directories
                    within your projects can be removed individually. Uninstalling Automatic removes the
                    application but does not automatically delete your configuration data.
                  </p>
                </div>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">Contact</h3>
                  <p>
                    If you have questions about this privacy policy, please open an issue at{" "}
                    <a
                      href="https://github.com/velvet-tiger/automatic/issues"
                      target="_blank"
                      rel="noopener noreferrer"
                      className="text-brand hover:underline"
                    >
                      github.com/velvet-tiger/automatic/issues
                    </a>{" "}
                    or reach out on{" "}
                    <a
                      href="https://discord.gg/bAhmvZTmcC"
                      target="_blank"
                      rel="noopener noreferrer"
                      className="text-brand hover:underline"
                    >
                      Discord
                    </a>.
                  </p>
                </div>

                <p className="text-[11px] text-text-muted/60 pt-4 border-t border-border-strong/20">
                  Last updated: March 2026
                </p>
              </div>
            </div>
          </div>
        </div>
      )}

      {showTermsModal && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/60"
          onClick={(e) => {
            if (e.target === e.currentTarget) setShowTermsModal(false);
          }}
        >
          <div className="w-full max-w-2xl mx-4 max-h-[80vh] flex flex-col rounded-xl border border-border-strong/40 bg-bg-input shadow-2xl">
            <div className="flex items-center justify-between px-5 py-4 border-b border-border-strong/40">
              <h3 className="text-[14px] font-semibold text-text-base">Terms of Service</h3>
              <button
                onClick={() => setShowTermsModal(false)}
                className="p-1 rounded text-text-muted hover:text-text-base transition-colors"
              >
                <X size={16} />
              </button>
            </div>

            <div className="flex-1 overflow-y-auto px-5 py-5 custom-scrollbar">
              <div className="space-y-6 text-[13px] text-text-muted leading-relaxed">
                <p>
                  By downloading, installing, or using Automatic (&quot;the Software&quot;), you agree to be bound by
                  these Terms of Service (&quot;Terms&quot;). If you do not agree, do not use the Software.
                </p>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">1. License</h3>
                  <p>
                    Automatic is provided under the terms of its published software license. Subject to your
                    compliance with these Terms, you are granted a limited, non-exclusive, non-transferable,
                    revocable license to use the Software for personal or commercial purposes in accordance with the
                    license terms.
                  </p>
                </div>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">2. Acceptable Use</h3>
                  <p>You agree not to:</p>
                  <ul className="list-disc list-inside mt-2 space-y-1.5 ml-2">
                    <li>Reverse engineer, decompile, or disassemble the Software except as permitted by law</li>
                    <li>Use the Software to violate any applicable law or regulation</li>
                    <li>Redistribute or sublicense the Software except as permitted by its license</li>
                    <li>Remove or alter any proprietary notices, labels, or marks on the Software</li>
                  </ul>
                </div>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">3. Your Data</h3>
                  <p>
                    Automatic stores all configuration data locally on your machine. You retain full ownership of
                    your data, including project configurations, skills, rules, and credentials. Automatic does not
                    claim any rights to your data. See our Privacy Policy for details on data handling.
                  </p>
                </div>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">4. Third-Party Services</h3>
                  <p>
                    Automatic integrates with third-party AI providers, MCP servers, and other services. Your use of
                    those services is governed by their respective terms. Automatic is not responsible for the
                    availability, accuracy, or conduct of any third-party service.
                  </p>
                </div>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">5. Discover &amp; Skills</h3>
                  <p>
                    Skills, templates, and MCP server configurations available through Automatic's Discover
                    section are provided by the community or by Velvet Tiger. Community-contributed content is
                    provided as-is and may have its own license terms. You are responsible for reviewing the terms
                    and suitability of any content you install.
                  </p>
                </div>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">6. Disclaimer of Warranties</h3>
                  <p>
                    The Software is provided &quot;as is&quot; and &quot;as available&quot; without warranties of any
                    kind, whether express or implied, including but not limited to implied warranties of
                    merchantability, fitness for a particular purpose, and non-infringement. Velvet Tiger does not
                    warrant that the Software will be uninterrupted, error-free, or free of harmful components.
                  </p>
                </div>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">7. Limitation of Liability</h3>
                  <p>
                    To the maximum extent permitted by law, Velvet Tiger shall not be liable for any indirect,
                    incidental, special, consequential, or punitive damages, or any loss of profits or revenues,
                    whether incurred directly or indirectly, or any loss of data, use, goodwill, or other intangible
                    losses resulting from your use of or inability to use the Software.
                  </p>
                </div>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">8. Changes to These Terms</h3>
                  <p>
                    We may update these Terms from time to time. Updated terms will be included in new releases of
                    the Software. Your continued use of the Software after an update constitutes acceptance of the
                    revised Terms.
                  </p>
                </div>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">9. Termination</h3>
                  <p>
                    You may stop using the Software at any time by uninstalling it. We reserve the right to suspend
                    or terminate access to Discover services or online features if you violate these Terms.
                    Termination does not affect your locally stored data.
                  </p>
                </div>

                <div>
                  <h3 className="text-sm font-medium text-text-base mb-2">10. Contact</h3>
                  <p>
                    If you have questions about these Terms, please open an issue at{" "}
                    <a
                      href="https://github.com/velvet-tiger/automatic/issues"
                      target="_blank"
                      rel="noopener noreferrer"
                      className="text-brand hover:underline"
                    >
                      github.com/velvet-tiger/automatic/issues
                    </a>{" "}
                    or reach out on{" "}
                    <a
                      href="https://discord.gg/bAhmvZTmcC"
                      target="_blank"
                      rel="noopener noreferrer"
                      className="text-brand hover:underline"
                    >
                      Discord
                    </a>.
                  </p>
                </div>

                <p className="text-[11px] text-text-muted/60 pt-4 border-t border-border-strong/20">
                  Last updated: March 2026
                </p>
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
