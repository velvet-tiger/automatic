import { uiText } from "../lib/i18n";
import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { identifyOnboarding } from "../lib/analytics";
import { setStoredTheme, type Theme } from "../lib/theme";
import { ChevronRight, Check } from "lucide-react";
import {
  ProjectDiscoveryPanel,
  announceAddedProjects,
  useProjectDiscovery,
  type ProjectDiscoveryState,
} from "../components/ProjectDiscovery";

import graphLogo from "../../logos/graph_5.svg";

// ── Types ─────────────────────────────────────────────────────────────────────

interface WizardAnswers {
  role: string;
  aiUsage: string;
  agents: string[];
  email: string;
  anthropicApiKey: string;
  analyticsEnabled: boolean;
  theme: Theme;
}

interface FirstRunWizardProps {
  /** Called when the user completes (or skips) the wizard. */
  onComplete: (answers: WizardAnswers) => void;
  /** Called when the user cancels out of a re-opened wizard (not shown on first run). */
  onCancel?: () => void;
}

// ── Option data ───────────────────────────────────────────────────────────────

const ROLES = [
  {
    id: "fullstack",
    get label() { return uiText("Full-stack developer"); },
    get description() { return uiText("Frontend and backend across the whole product"); },
  },
  {
    id: "frontend",
    get label() { return uiText("Frontend developer"); },
    get description() { return uiText("UI, design systems, and browser-side code"); },
  },
  {
    id: "backend",
    get label() { return uiText("Backend developer"); },
    get description() { return uiText("APIs, services, databases, and infrastructure"); },
  },
  {
    id: "mobile",
    get label() { return uiText("Mobile developer"); },
    get description() { return uiText("iOS, Android, or cross-platform apps"); },
  },
  {
    id: "devops",
    get label() { return uiText("DevOps / Platform engineer"); },
    get description() { return uiText("CI/CD, infrastructure, and developer tooling"); },
  },
  {
    id: "ml",
    get label() { return uiText("ML / AI engineer"); },
    get description() { return uiText("Models, pipelines, and data systems"); },
  },
  {
    id: "other",
    get label() { return uiText("Something else"); },
    get description() { return uiText("A role not listed above"); },
  },
];

const AI_USAGE_OPTIONS = [
  {
    id: "full_agentic",
    get label() { return uiText("Fully agentic"); },
    get description() { return uiText("Agents plan, write, and iterate on code with minimal hand-holding"); },
  },
  {
    id: "assisted",
    get label() { return uiText("AI-assisted"); },
    get description() { return uiText("I use AI for suggestions, completions, and code review"); },
  },
  {
    id: "occasional",
    get label() { return uiText("Occasional use"); },
    get description() { return uiText("I reach for AI when stuck or for one-off tasks"); },
  },
  {
    id: "experimenting",
    get label() { return uiText("Still experimenting"); },
    get description() { return uiText("I'm working out where AI fits in my workflow"); },
  },
  {
    id: "none",
    get label() { return uiText("Not yet"); },
    get description() { return uiText("I'm evaluating AI tooling but haven't adopted it"); },
  },
];

const AGENT_OPTIONS = [
  { id: "antigravity", label: "Antigravity" },
  { id: "claude", label: "Claude Code" },
  { id: "cline", label: "Cline" },
  { id: "codex", label: "Codex CLI" },
  { id: "cursor", label: "Cursor" },
  { id: "droid", label: "Droid" },
  { id: "gemini", label: "Gemini CLI" },
  { id: "copilot", label: "GitHub Copilot" },
  { id: "goose", label: "Goose" },
  { id: "junie", label: "Junie" },
  { id: "kilo", label: "Kilo" },
  { id: "kimi", label: "Kimi Code" },
  { id: "kiro", label: "Kiro" },
  { id: "opencode", label: "OpenCode" },
  { id: "pi", label: "Pi" },
  { id: "thinkrail", label: "ThinkRail" },
  { id: "warp", label: "Warp" },
  { id: "zcode", label: "Z Code" },
  { id: "zed", label: "Zed" },
  { id: "other", get label() { return uiText("Other"); } },
];

// ── Step indicator ────────────────────────────────────────────────────────────

const STEPS = ["Your role", "AI workflow", "Your agents", "Your projects", "Stay in touch", "AI features", "Preferences"];

// Step positions used by the shell. Keep in step with STEPS.
const AGENTS_STEP = 2;
const PROJECTS_STEP = 3;
const EMAIL_STEP = 4;
const API_KEY_STEP = 5;
const PREFERENCES_STEP = 6;

function StepIndicator({ current }: { current: number }) {
  return (
    <div className="flex items-center justify-center mb-10">
      {STEPS.map((label, i) => {
        const done = i < current;
        const active = i === current;
        return (
          <React.Fragment key={i}>
            {/* Step: circle + label */}
            <div className="flex items-center gap-1.5 shrink-0">
              <div
                className={`w-5 h-5 rounded-full flex items-center justify-center text-[10px] font-semibold transition-colors ${
                  done
                    ? "bg-brand text-white"
                    : active
                      ? "border-2 border-brand text-brand"
                      : "border border-border-strong/40 text-text-muted"
                }`}
              >
                {done ? <Check size={10} strokeWidth={3} /> : i + 1}
              </div>
              {/* Only the current step is labelled: seven labels do not fit. */}
              {active && (
                <span className="text-[12px] whitespace-nowrap hidden sm:inline text-text-base font-medium">
                  {uiText(label)}
                </span>
              )}
            </div>
            {/* Connector line between steps */}
            {i < STEPS.length - 1 && (
              <div
                className={`flex-1 h-px mx-3 ${done ? "bg-brand" : "bg-surface-active"}`}
              />
            )}
          </React.Fragment>
        );
      })}
    </div>
  );
}

// ── Single-select option card ─────────────────────────────────────────────────

function OptionCard({
  label,
  description,
  selected,
  onClick,
}: {
  label: string;
  description?: string;
  selected: boolean;
  onClick: () => void;
}) {
  return (
    <button
      onClick={onClick}
      className={`w-full flex items-start gap-3 px-4 py-3 rounded-lg border text-left transition-all ${
        selected
          ? "border-brand bg-brand/10"
          : "border-border-strong/40 bg-bg-input-dark hover:border-border-strong hover:bg-surface-hover"
      }`}
    >
      <div
        className={`mt-0.5 w-4 h-4 rounded-full border-2 flex-shrink-0 flex items-center justify-center transition-colors ${
          selected ? "border-brand bg-brand" : "border-text-muted"
        }`}
      >
        {selected && <div className="w-1.5 h-1.5 rounded-full bg-white" />}
      </div>
      <div className="min-w-0">
        <div className="text-[13px] font-medium text-text-base">{label}</div>
        {description && (
          <div className="text-[12px] text-text-muted mt-0.5 leading-relaxed">
            {description}
          </div>
        )}
      </div>
    </button>
  );
}

// ── Multi-select chip ─────────────────────────────────────────────────────────

function AgentChip({
  label,
  selected,
  onClick,
}: {
  label: string;
  selected: boolean;
  onClick: () => void;
}) {
  return (
    <button
      onClick={onClick}
      className={`flex items-center gap-2 px-3 py-2 rounded-lg border text-[13px] font-medium transition-all ${
        selected
          ? "border-brand bg-brand/15 text-brand"
          : "border-border-strong/40 bg-bg-input-dark text-text-muted hover:border-border-strong hover:text-text-base"
      }`}
    >
      {selected && <Check size={12} className="text-brand" strokeWidth={3} />}
      {label}
    </button>
  );
}

// ── Toggle ────────────────────────────────────────────────────────────────────

function Toggle({
  enabled,
  onToggle,
}: {
  enabled: boolean;
  onToggle: () => void;
}) {
  return (
    <button
      onClick={(e) => {
        e.stopPropagation();
        onToggle();
      }}
      className={`relative flex-shrink-0 w-10 h-5 rounded-full transition-colors focus:outline-none ${
        enabled ? "bg-brand" : "bg-surface-active"
      }`}
      role="switch"
      aria-checked={enabled}
    >
      <div
        className={`absolute top-0.5 w-4 h-4 rounded-full bg-white shadow transition-all ${
          enabled ? "left-5" : "left-0.5"
        }`}
      />
    </button>
  );
}

// ── Step screens ──────────────────────────────────────────────────────────────

function StepRole({
  value,
  onChange,
}: {
  value: string;
  onChange: (v: string) => void;
}) {
  return (
    <div>
      <h2 className="text-[22px] font-semibold text-text-base mb-1">
        {uiText("What's your primary role?")}
      </h2>
      <p className="text-[14px] text-text-muted mb-6 leading-relaxed">
        {uiText("This helps us surface the most relevant features and defaults for you.")}
      </p>
      <div className="space-y-2">
        {ROLES.map((r) => (
          <OptionCard
            key={r.id}
            label={r.label}
            description={r.description}
            selected={value === r.id}
            onClick={() => onChange(r.id)}
          />
        ))}
      </div>
    </div>
  );
}

function StepAiUsage({
  value,
  onChange,
}: {
  value: string;
  onChange: (v: string) => void;
}) {
  return (
    <div>
      <h2 className="text-[22px] font-semibold text-text-base mb-1">
        {uiText("How do you use AI in your development process?")}
      </h2>
      <p className="text-[14px] text-text-muted mb-6 leading-relaxed">
        {uiText("We'll use this to tailor how Automatic presents workflows and integrations.")}
      </p>
      <div className="space-y-2">
        {AI_USAGE_OPTIONS.map((o) => (
          <OptionCard
            key={o.id}
            label={o.label}
            description={o.description}
            selected={value === o.id}
            onClick={() => onChange(o.id)}
          />
        ))}
      </div>
    </div>
  );
}

interface AgentGlobalConfig {
  agent_id: string;
  agent_label: string;
  server_count: number;
  server_names: string[];
  skill_count: number;
  skill_names: string[];
}

function StepAgents({
  value,
  onChange,
  globalConfigs,
  detectingGlobal,
  autoDetectedIds,
}: {
  value: string[];
  onChange: (v: string[]) => void;
  globalConfigs: AgentGlobalConfig[];
  detectingGlobal: boolean;
  autoDetectedIds: string[];
}) {
  const toggle = (id: string) => {
    onChange(
      value.includes(id) ? value.filter((a) => a !== id) : [...value, id]
    );
  };

  const totalServers = globalConfigs.reduce((sum, c) => sum + c.server_count, 0);
  const totalSkills  = globalConfigs.reduce((sum, c) => sum + c.skill_count,  0);
  const totalDiscovered = totalServers + totalSkills;

  // Only show results for agents the user actually selected
  const relevantConfigs = globalConfigs.filter(
    c => value.includes(c.agent_id) && (c.server_count > 0 || c.skill_count > 0)
  );

  return (
    <div>
      <h2 className="text-[22px] font-semibold text-text-base mb-1">
        {uiText("Which AI agents do you work with?")}
      </h2>
      <p className="text-[14px] text-text-muted mb-6 leading-relaxed">
        {uiText("Select all that apply. Automatic can sync skills and MCP server configs to each of these tools.")}
      </p>
      <div className="flex flex-wrap gap-2">
        {AGENT_OPTIONS.map((a) => (
          <AgentChip
            key={a.id}
            label={a.label}
            selected={value.includes(a.id)}
            onClick={() => toggle(a.id)}
          />
        ))}
      </div>

      {/* Auto-detect note — shown only when agents were pre-ticked by install detection */}
      {autoDetectedIds.length > 0 && (
        <p className="mt-3 text-[12px] text-text-muted italic">
          {uiText("These agents were detected on this machine. Select the ones you'd like to use with Automatic.")}
        </p>
      )}

      {/* Global config detection summary */}
      {value.length > 0 && !value.every(id => id === "other") && (
        <div className="mt-4">
          {detectingGlobal ? (
            <p className="text-[12px] text-text-muted italic">
              {uiText("Scanning for existing skills and MCP server configs...")}
            </p>
          ) : totalDiscovered > 0 ? (
            <div className="rounded-lg border border-border-strong/40 bg-surface-hover px-4 py-3 space-y-1.5">
              <p className="text-[12px] font-medium text-text-base">
                {uiText("Found existing configs — these will be imported into Automatic automatically.")}
              </p>
              {relevantConfigs.map(c => (
                <div key={c.agent_id} className="text-[12px] text-text-muted space-y-0.5">
                  <span className="text-text-base font-medium">{c.agent_label}</span>
                  {c.server_count > 0 && (
                    <p>
                      {uiText("MCP servers:")} {c.server_names.join(", ")}
                    </p>
                  )}
                  {c.skill_count > 0 && (
                    <p>
                      {uiText("Skills:")} {c.skill_names.join(", ")}
                    </p>
                  )}
                </div>
              ))}
            </div>
          ) : (
            <p className="text-[12px] text-text-muted italic">
              {uiText("No existing global skills or MCP server configs found for the selected agents.")}
            </p>
          )}
        </div>
      )}

      {value.length === 0 && (
        <p className="mt-4 text-[12px] text-text-muted italic">
          {uiText("Select at least one agent to continue, or skip this step.")}
        </p>
      )}
    </div>
  );
}

function StepProjects({ discovery }: { discovery: ProjectDiscoveryState }) {
  return (
    <div>
      <h2 className="text-[22px] font-semibold text-text-base mb-1">
        {uiText("Add the projects you already have")}
      </h2>
      <p className="text-[14px] text-text-muted mb-6 leading-relaxed">
        {uiText("Automatic can search a folder for projects that already use your agents, then set them up for you. Tick the ones to add. Adding a project writes Automatic's files into its folder. You can skip this and add projects later.")}
      </p>
      <ProjectDiscoveryPanel state={discovery} scrollList />
    </div>
  );
}

function StepEmail({
  value,
  onChange,
}: {
  value: string;
  onChange: (v: string) => void;
}) {
  return (
    <div>
      <h2 className="text-[22px] font-semibold text-text-base mb-1">
        {uiText("Stay in the loop")}
      </h2>
      <p className="text-[14px] text-text-muted mb-6 leading-relaxed">
        {uiText("Get occasional updates on new features and improvements to Automatic. We won't spam you — unsubscribe any time.")}
      </p>
      <div className="space-y-2">
        <label className="block text-[12px] font-medium text-text-muted">
          {uiText("Email address")} <span className="text-text-muted">{uiText("(optional)")}</span>
        </label>
        <input
          type="email"
          value={value}
          onChange={(e) => onChange(e.target.value)}
          placeholder="you@example.com"
          className="w-full px-3 py-2.5 rounded-lg border border-border-strong/40 bg-bg-input-dark text-[13px] text-text-base placeholder-text-muted focus:outline-none focus:border-brand focus:ring-1 focus:ring-brand/40 transition-colors"
        />
      </div>
    </div>
  );
}

/** Returns a redacted display string, e.g. "sk-ant-...a1b2" */
function obfuscateKey(key: string): string {
  if (key.length <= 8) return "••••••••";
  return key.slice(0, 7) + "..." + key.slice(-4);
}

function StepApiKey({
  value,
  onChange,
  existingKeyHint,
  keyReadError,
}: {
  value: string;
  onChange: (v: string) => void;
  /** Last-4 hint of a key already stored in the keychain, if any. */
  existingKeyHint: string | null;
  /** Why the keychain could not say whether a key is stored, when it could not. */
  keyReadError: string | null;
}) {
  const [visible, setVisible] = useState(false);

  // Whether the user is editing (has typed something) vs. showing the stored key hint.
  const showingHint = existingKeyHint !== null && value === "";

  return (
    <div>
      <h2 className="text-[22px] font-semibold text-text-base mb-1">
        {uiText("Unlock AI-powered features")}
      </h2>
      <p className="text-[14px] text-text-muted mb-6 leading-relaxed">
        {uiText("Add your Anthropic API key to enable AI recommendations and automatic project file generation. Your key is stored securely in your system keychain and never leaves your machine.")}
      </p>

      <div className="mb-5 space-y-3">
        <div className="flex items-start gap-3 px-4 py-3 rounded-lg border border-border-strong/40 bg-bg-input-dark">
          <div className="mt-0.5 w-4 h-4 rounded-full bg-brand/20 flex items-center justify-center flex-shrink-0">
            <div className="w-1.5 h-1.5 rounded-full bg-brand" />
          </div>
          <div>
            <div className="text-[13px] font-medium text-text-base">{uiText("AI recommendations")}</div>
            <div className="text-[12px] text-text-muted mt-0.5 leading-relaxed">
              {uiText("Get intelligent skill and MCP server suggestions tailored to your project.")}
            </div>
          </div>
        </div>
        <div className="flex items-start gap-3 px-4 py-3 rounded-lg border border-border-strong/40 bg-bg-input-dark">
          <div className="mt-0.5 w-4 h-4 rounded-full bg-brand/20 flex items-center justify-center flex-shrink-0">
            <div className="w-1.5 h-1.5 rounded-full bg-brand" />
          </div>
          <div>
            <div className="text-[13px] font-medium text-text-base">{uiText("Project file generation")}</div>
            <div className="text-[12px] text-text-muted mt-0.5 leading-relaxed">
              {uiText("Automatically generate agent instruction files, rules, and context for your projects.")}
            </div>
          </div>
        </div>
      </div>

      <div className="space-y-2">
        <label className="block text-[12px] font-medium text-text-muted">
          {uiText("Anthropic API key")}{" "}
          <span className="text-text-muted font-normal">{uiText("(optional — skip to add later in Settings)")}</span>
        </label>

        {showingHint ? (
          /* Stored key display — read-only until user clicks Replace */
          <div className="flex items-center gap-2">
            <div className="flex-1 flex items-center px-3 py-2.5 rounded-lg border border-success/50 bg-success/5 text-[13px] font-mono text-text-muted gap-2">
              <Check size={13} className="text-success flex-shrink-0" />
              <span>{obfuscateKey(existingKeyHint)}</span>
            </div>
            <button
              type="button"
              onClick={() => onChange(" ")}  /* triggers edit mode; user clears/types */
              className="px-3 py-2.5 rounded-lg border border-border-strong/40 bg-bg-input-dark text-[12px] text-text-muted hover:border-border-strong hover:text-text-base transition-colors flex-shrink-0"
            >
              {uiText("Replace")}
            </button>
          </div>
        ) : (
          <div className="relative">
            <input
              type={visible ? "text" : "password"}
              value={value.trim() === "" ? "" : value}
              onChange={(e) => onChange(e.target.value)}
              placeholder={existingKeyHint ? obfuscateKey(existingKeyHint) : "sk-ant-..."}
              spellCheck={false}
              autoComplete="off"
              autoFocus={existingKeyHint !== null}
              className="w-full pr-20 px-3 py-2.5 rounded-lg border border-border-strong/40 bg-bg-input-dark text-[13px] text-text-base placeholder-text-muted font-mono focus:outline-none focus:border-brand focus:ring-1 focus:ring-brand/40 transition-colors"
            />
            <div className="absolute right-3 top-1/2 -translate-y-1/2 flex items-center gap-2">
              {existingKeyHint && (
                <button
                  type="button"
                  onClick={() => onChange("")}
                  className="text-[11px] text-text-muted hover:text-text-base transition-colors select-none"
                >
                  {uiText("Cancel")}
                </button>
              )}
              <button
                type="button"
                onClick={() => setVisible((v) => !v)}
                className="text-[11px] text-text-muted hover:text-text-base transition-colors select-none"
              >
                {visible ? uiText("Hide") : uiText("Show")}
              </button>
            </div>
          </div>
        )}

        {keyReadError && (
          <p className="text-[12px] text-danger">
            {uiText("Could not check the keychain for a stored key. A key you enter here may replace one that is already stored.")} {keyReadError}
          </p>
        )}
        {value.trim() && !value.trim().startsWith("sk-ant-") && (
          <p className="text-[12px] text-warning">
            {uiText("Anthropic API keys typically start with")} <span className="font-mono">sk-ant-</span>
          </p>
        )}
      </div>
    </div>
  );
}

function StepPreferences({
  analyticsEnabled,
  onToggleAnalytics,
  theme,
  onToggleTheme,
}: {
  analyticsEnabled: boolean;
  onToggleAnalytics: () => void;
  theme: Theme;
  onToggleTheme: () => void;
}) {
  const followSystem = theme === "system";

  return (
    <div>
      <h2 className="text-[22px] font-semibold text-text-base mb-1">
        {uiText("A couple of quick preferences")}
      </h2>
      <p className="text-[14px] text-text-muted mb-6 leading-relaxed">
        {uiText("You can change these at any time in Settings.")}
      </p>

      <div className="space-y-3">
        {/* Theme */}
        <button
          onClick={onToggleTheme}
          className={`flex items-center justify-between w-full p-4 rounded-lg border text-left transition-all ${
            followSystem
              ? "border-brand bg-brand/10"
              : "border-border-strong/40 bg-bg-input-dark hover:border-border-strong hover:bg-surface-hover"
          }`}
        >
          <div>
            <div className="text-[13px] font-medium text-text-base">
              {uiText("Follow system appearance")}
            </div>
            <div className="text-[12px] text-text-muted mt-0.5 leading-relaxed">
              {followSystem
                ? uiText("Automatically switches between Dark and Light based on your OS setting")
                : uiText("Using the Dark theme by default — change it any time in Settings")}
            </div>
          </div>
          <div className="ml-4">
            <Toggle enabled={followSystem} onToggle={onToggleTheme} />
          </div>
        </button>

        {/* Analytics */}
        <button
          onClick={onToggleAnalytics}
          className={`flex items-center justify-between w-full p-4 rounded-lg border text-left transition-all ${
            analyticsEnabled
              ? "border-brand bg-brand/10"
              : "border-border-strong/40 bg-bg-input-dark hover:border-border-strong hover:bg-surface-hover"
          }`}
        >
          <div>
            <div className="text-[13px] font-medium text-text-base">
              {uiText("Share anonymous usage data")}
            </div>
            <div className="text-[12px] text-text-muted mt-0.5 leading-relaxed">
              {uiText("Helps us understand which features matter most. No personal data, file contents, or project names are ever collected.")}
            </div>
          </div>
          <div className="ml-4">
            <Toggle enabled={analyticsEnabled} onToggle={onToggleAnalytics} />
          </div>
        </button>
      </div>
    </div>
  );
}

// ── Wizard shell ──────────────────────────────────────────────────────────────

export default function FirstRunWizard({ onComplete, onCancel }: FirstRunWizardProps) {
  const [step, setStep] = useState(0);
  const [answers, setAnswers] = useState<WizardAnswers>({
    role: "",
    aiUsage: "",
    agents: [],
    email: "",
    anthropicApiKey: "",
    analyticsEnabled: true,
    theme: "system",
  });
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [subscribeError, setSubscribeError] = useState<string | null>(null);
  const [globalConfigs, setGlobalConfigs] = useState<AgentGlobalConfig[]>([]);
  const [detectingGlobal, setDetectingGlobal] = useState(false);
  // IDs pre-ticked via install detection (used to show the "auto-detected" note).
  const [autoDetectedIds, setAutoDetectedIds] = useState<string[]>([]);
  // The full key stored in the keychain (for hint display only — never re-saved unless changed).
  const [existingApiKey, setExistingApiKey] = useState<string | null>(null);
  const [apiKeyReadError, setApiKeyReadError] = useState<string | null>(null);
  // Lives in the shell, not the step, so results survive Back and Continue.
  const discovery = useProjectDiscovery(true);

  // Pre-populate answers from any previously saved onboarding data.
  // On a fresh first run (no saved agents) also auto-detect installed agents.
  useEffect(() => {
    async function loadSaved() {
      try {
        const settings: any = await invoke("read_settings");
        const savedAgents: string[] = settings?.onboarding?.agents ?? [];

        let initialAgents = savedAgents;
        if (savedAgents.length === 0) {
          // Fresh run — detect installed agents for display hints but don't pre-select.
          try {
            const raw: string = await invoke("detect_installed_agents");
            const detected: string[] = JSON.parse(raw);
            if (detected.length > 0) {
              setAutoDetectedIds(detected);
            }
          } catch (e) {
            console.error("[wizard] Agent install detection failed:", e);
          }
        }

        setAnswers({
          role: settings?.onboarding?.role ?? "",
          aiUsage: settings?.onboarding?.ai_usage ?? "",
          agents: initialAgents,
          email: settings?.onboarding?.email ?? "",
          anthropicApiKey: "",
          analyticsEnabled: settings?.analytics_enabled ?? true,
          theme: (localStorage.getItem("automatic.theme") as Theme | null) ?? "system",
        });

        // Load existing Anthropic key for hint display. No key is fine. A
        // keychain that could not be read is not "no key": one may be
        // stored, and the key step says so before the user types over it.
        try {
          const stored = await invoke<boolean>("has_api_key", { provider: "anthropic" });
          if (stored) {
            const key: string = await invoke("get_api_key", { provider: "anthropic" });
            if (key) setExistingApiKey(key);
          }
        } catch (e) {
          setApiKeyReadError(String(e));
        }
      } catch (e) {
        console.error("[wizard] Failed to load saved settings:", e);
      } finally {
        setLoading(false);
      }
    }
    loadSaved();
  }, []);

  // Detect existing global MCP server configs whenever the selected agents
  // change and we're on (or have passed) the agents step.
  useEffect(() => {
    const realAgents = answers.agents.filter((id) => id !== "other");
    if (realAgents.length === 0) {
      setGlobalConfigs([]);
      return;
    }
    let cancelled = false;
    setDetectingGlobal(true);
    invoke<string>("detect_agent_global_configs", { agentIds: realAgents })
      .then((raw) => {
        if (!cancelled) setGlobalConfigs(JSON.parse(raw));
      })
      .catch((e) => {
        console.error("[wizard] Global config detection failed:", e);
      })
      .finally(() => {
        if (!cancelled) setDetectingGlobal(false);
      });
    return () => { cancelled = true; };
  }, [answers.agents]);

  const totalSteps = STEPS.length;
  const isLast = step === totalSteps - 1;

  const canAdvance = () => {
    if (step === 0) return answers.role !== "";
    if (step === 1) return answers.aiUsage !== "";
    // agents step: allow skipping (zero selection)
    if (step === PROJECTS_STEP) return !discovery.busy;
    return true;
  };

  const handleNext = async () => {
    if (isLast) {
      await finish();
      return;
    }
    if (step === PROJECTS_STEP && discovery.selectedAddable.length > 0) {
      // No analytics here: the user has not yet chosen whether to share
      // usage data (Preferences is the last step).
      const result = await discovery.addSelected(announceAddedProjects);
      // Stay so the user can see what failed, then retry or untick it.
      if (!result || result.failedCount > 0) return;
    }
    setStep((s) => s + 1);
  };

  const finish = async () => {
    setSaving(true);
    try {
      // Read current settings, patch wizard fields, write back.
      const current: any = await invoke("read_settings");
      // Promote wizard selections (excluding the catch-all "other") to the
      // global default_agents list so new projects are pre-populated.
      const realAgents = answers.agents.filter((id) => id !== "other");
      const updated = {
        ...current,
        wizard_completed: true,
        analytics_enabled: answers.analyticsEnabled,
        default_agents: realAgents,
        onboarding: {
          role: answers.role,
          ai_usage: answers.aiUsage,
          agents: answers.agents,
          email: answers.email,
        },
      };
      await invoke("write_settings", { settings: updated });

      // Save the Anthropic API key to the system keychain only if the user
      // typed a new value (non-empty, not merely the hint-trigger placeholder).
      const newKey = answers.anthropicApiKey.trim();
      if (newKey && newKey !== existingApiKey) {
        try {
          await invoke("save_api_key", { provider: "anthropic", key: newKey });
        } catch (e) {
          console.error("[wizard] Failed to save Anthropic API key:", e);
          // Non-fatal — key can be entered later in Settings.
        }
      }

      // Import MCP server configs and skills discovered in the agents' global
      // config files into Automatic's registry.
      if (realAgents.length > 0) {
        try {
          await invoke("import_agent_global_configs", { agentIds: realAgents });
        } catch (e) {
          console.error("[wizard] Failed to import global agent MCP configs:", e);
        }
        try {
          await invoke("import_agent_global_skills", { agentIds: realAgents });
        } catch (e) {
          console.error("[wizard] Failed to import global agent skills:", e);
        }
      }

      identifyOnboarding({
        role: answers.role,
        aiUsage: answers.aiUsage,
        agents: answers.agents,
      });

      // Subscribe to newsletter if an email was provided.
      if (answers.email.trim()) {
        try {
          await invoke("subscribe_newsletter", { email: answers.email.trim() });
        } catch (e) {
          // Non-fatal — surface the error in the UI but don't block completion.
          console.error("[wizard] Newsletter subscription failed:", e);
          setSubscribeError(String(e));
          setSaving(false);
          return; // Stay on last step so the user sees the error.
        }
      }
    } catch (e) {
      console.error("[wizard] Failed to save wizard results:", e);
    } finally {
      setSaving(false);
      onComplete(answers);
    }
  };

  if (loading) {
    return (
      <div className="fixed inset-0 z-50 flex items-center justify-center bg-bg-base">
        <div data-tauri-drag-region className="absolute top-0 inset-x-0 h-11 select-none" />
      </div>
    );
  }

  return (
    <div className="fixed inset-0 z-50 overflow-y-auto bg-bg-base">
      {/* Drag region — pinned to the top of the window so it stays put while the overlay scrolls */}
      <div data-tauri-drag-region className="fixed top-0 inset-x-0 h-11 select-none z-10" />
      {/* Centred while it fits; scrolls when a long step outgrows a short window. */}
      <div className="min-h-full flex items-center justify-center">
      <div className="w-full max-w-xl px-6 py-10">
        {/* Logo */}
        <div className="flex items-center gap-2 mb-8">
          <img src={graphLogo} width={28} height={28} alt="Automatic" />
          <span className="text-[15px] font-semibold text-text-base">
            Automatic
          </span>
        </div>

        {/* Step indicator */}
        <StepIndicator current={step} />

        {/* Step content */}
        <div className="min-h-[360px]">
          {step === 0 && (
            <StepRole
              value={answers.role}
              onChange={(v) => setAnswers((a) => ({ ...a, role: v }))}
            />
          )}
          {step === 1 && (
            <StepAiUsage
              value={answers.aiUsage}
              onChange={(v) => setAnswers((a) => ({ ...a, aiUsage: v }))}
            />
          )}
          {step === AGENTS_STEP && (
            <StepAgents
              value={answers.agents}
              onChange={(v) => setAnswers((a) => ({ ...a, agents: v }))}
              globalConfigs={globalConfigs}
              detectingGlobal={detectingGlobal}
              autoDetectedIds={autoDetectedIds}
            />
          )}
          {step === PROJECTS_STEP && <StepProjects discovery={discovery} />}
          {step === EMAIL_STEP && (
            <StepEmail
              value={answers.email}
              onChange={(v) => setAnswers((a) => ({ ...a, email: v }))}
            />
          )}
          {step === API_KEY_STEP && (
            <StepApiKey
              value={answers.anthropicApiKey}
              onChange={(v) => setAnswers((a) => ({ ...a, anthropicApiKey: v }))}
              existingKeyHint={existingApiKey}
              keyReadError={apiKeyReadError}
            />
          )}
          {step === PREFERENCES_STEP && (
            <StepPreferences
              analyticsEnabled={answers.analyticsEnabled}
              onToggleAnalytics={() =>
                setAnswers((a) => ({
                  ...a,
                  analyticsEnabled: !a.analyticsEnabled,
                }))
              }
              theme={answers.theme}
              onToggleTheme={() => {
                // Toggle off -> always fall back to dark (default manual theme)
                const next: Theme = answers.theme === "system" ? "dark" : "system";
                setStoredTheme(next);
                setAnswers((a) => ({ ...a, theme: next }));
              }}
            />
          )}
        </div>

        {/* Subscription error */}
        {subscribeError && (
          <div className="mt-4 px-4 py-3 rounded-lg border border-danger/40 bg-danger/10 text-[12px] text-danger leading-relaxed">
            <span className="font-medium">{uiText("Subscription failed:")}</span> {subscribeError}
            <button
              onClick={() => { setSubscribeError(null); onComplete(answers); }}
              className="ml-2 underline hover:no-underline"
            >
              {uiText("Dismiss and continue")}
            </button>
          </div>
        )}

        {/* Navigation */}
        <div className="flex items-center justify-between mt-8 pt-6 border-t border-border-strong/40">
          {/* Back / skip / cancel */}
          <div className="flex items-center gap-4">
            {step > 0 ? (
              <button
                onClick={() => setStep((s) => s - 1)}
                disabled={discovery.adding}
                className="text-[13px] text-text-muted hover:text-text-base transition-colors disabled:opacity-40 disabled:cursor-not-allowed"
              >
                {uiText("Back")}
              </button>
            ) : onCancel ? (
              <button
                onClick={onCancel}
                className="text-[13px] text-text-muted hover:text-text-base transition-colors"
              >
                {uiText("Cancel")}
              </button>
            ) : (
              <div />
            )}
            {/* Allow skipping agent selection */}
            {step === AGENTS_STEP && answers.agents.length === 0 && (
              <button
                onClick={() => setStep((s) => s + 1)}
                className="text-[13px] text-text-muted hover:text-text-muted transition-colors"
              >
                {uiText("Skip for now")}
              </button>
            )}
            {step === PROJECTS_STEP && (
              <button
                onClick={() => {
                  discovery.cancelScan();
                  setStep((s) => s + 1);
                }}
                disabled={discovery.adding}
                className="text-[13px] text-text-muted hover:text-text-base transition-colors disabled:opacity-40"
              >
                {uiText("Skip for now")}
              </button>
            )}
          </div>

          {/* Next / finish */}
          <button
            onClick={handleNext}
            disabled={!canAdvance() || saving}
            className="flex items-center gap-2 px-5 py-2.5 rounded-lg text-[13px] font-medium bg-brand hover:bg-brand-hover text-white shadow-sm transition-all disabled:opacity-40 disabled:cursor-not-allowed"
          >
            {saving ? (
              uiText("Saving...")
            ) : discovery.adding ? (
              uiText("Adding projects…")
            ) : step === PROJECTS_STEP && discovery.selectedAddable.length > 0 ? (
              <>
                {uiText("Add")} {discovery.selectedAddable.length} {uiText("project")}{discovery.selectedAddable.length === 1 ? "" : uiText("s")} {uiText("and continue")}
                <ChevronRight size={14} />
              </>
            ) : isLast ? (
              uiText("Get started")
            ) : (
              <>
                {uiText("Continue")}
                <ChevronRight size={14} />
              </>
            )}
          </button>
        </div>
      </div>
      </div>
    </div>
  );
}
