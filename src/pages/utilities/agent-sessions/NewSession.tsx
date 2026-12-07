import { useState } from "react";
import { AlertCircle, Copy, Loader2, Play, RefreshCw, ShieldAlert } from "lucide-react";
import {
  canStartWith,
  folderTrust,
  settingFiles,
  settingLabel,
  splitTrustSettings,
  startSession,
  trustFolder,
  type AgentId,
  type AgentSetup,
  type FolderTrust,
  type RepoSetting,
  type SettingTone,
} from "../../../lib/agentSessions";

export interface ProjectOption {
  /** local_key, or the name before a key exists. */
  key: string;
  name: string;
}

const SELECT_CLASS =
  "px-2.5 py-1.5 rounded-md text-[12px] text-text-base bg-bg-input border border-border-strong/40 hover:border-border-strong/70 focus:outline-none focus:ring-1 focus:ring-brand";

/**
 * Pick an agent and a project and start a session. The first session in a
 * folder asks the user to trust it, showing what its own settings do.
 */
export default function NewSession({
  agents,
  projects,
  onRecheck,
  onStarted,
}: {
  agents: AgentSetup[];
  projects: ProjectOption[];
  onRecheck: () => Promise<void>;
  onStarted: (sessionId: string) => void;
}) {
  const [agent, setAgent] = useState<AgentId>("claude");
  const [project, setProject] = useState("");
  const [review, setReview] = useState<FolderTrust | null>(null);
  const [busy, setBusy] = useState(false);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const chosenProject = project || projects[0]?.key || "";
  const setup = agents.find((a) => a.agent === agent);
  const canStart = !busy && chosenProject !== "" && setup !== undefined && canStartWith(setup);

  const run = async (action: () => Promise<void>) => {
    setError(null);
    setBusy(true);
    try {
      await action();
    } catch (e: unknown) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const begin = () =>
    run(async () => {
      const trust = await folderTrust(chosenProject);
      if (trust.trusted) {
        onStarted(await startSession(chosenProject, agent));
      } else {
        setReview(trust);
      }
    });

  const trustAndStart = (trust: FolderTrust) =>
    run(async () => {
      await trustFolder(chosenProject, trust.fingerprint);
      setReview(null);
      onStarted(await startSession(chosenProject, agent));
    });

  const recheck = async () => {
    setChecking(true);
    await onRecheck();
    setChecking(false);
  };

  return (
    <div className="flex-1 overflow-y-auto px-6 py-5 custom-scrollbar">
      <div className="max-w-[560px] space-y-4">
        <h2 className="text-[15px] font-medium text-text-base">Start a session</h2>

        <div className="flex flex-wrap items-center gap-2">
          <select
            aria-label="Agent"
            value={agent}
            disabled={review !== null}
            onChange={(e) => {
              const picked = agents.find((a) => a.agent === e.target.value);
              if (picked) setAgent(picked.agent);
            }}
            className={SELECT_CLASS}
          >
            {agents.map((a) => (
              <option key={a.agent} value={a.agent}>
                {a.label}
                {a.version ? ` ${a.version}` : ""}
              </option>
            ))}
          </select>
          <select
            aria-label="Project"
            value={chosenProject}
            disabled={review !== null}
            onChange={(e) => setProject(e.target.value)}
            className={`${SELECT_CLASS} max-w-[240px]`}
          >
            {projects.length === 0 && <option value="">No projects with a folder</option>}
            {projects.map((p) => (
              <option key={p.key} value={p.key}>
                {p.name}
              </option>
            ))}
          </select>
          {review === null && (
            <button
              onClick={() => void begin()}
              disabled={!canStart}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-40 disabled:cursor-not-allowed"
            >
              {busy ? <Loader2 size={12} className="animate-spin" /> : <Play size={12} />}
              Start session
            </button>
          )}
        </div>

        {setup?.message && (
          <SetupNotice setup={setup} checking={checking} onRecheck={() => void recheck()} />
        )}

        {review && (
          <TrustReview
            trust={review}
            busy={busy}
            onTrust={() => void trustAndStart(review)}
            onCancel={() => setReview(null)}
          />
        )}

        {error && (
          <div className="flex items-start gap-2 rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-[12px] text-danger">
            <AlertCircle size={14} className="mt-0.5 shrink-0" />
            <span className="break-words">{error}</span>
          </div>
        )}

        <p className="text-[12px] text-text-muted">
          Sessions use your own Claude or ChatGPT plan, through the CLI you installed and signed in to. They keep
          running if you leave this page.
        </p>
      </div>
    </div>
  );
}

/** What is wrong with the agent's CLI, and the command that fixes it. */
function SetupNotice({
  setup,
  checking,
  onRecheck,
}: {
  setup: AgentSetup;
  checking: boolean;
  onRecheck: () => void;
}) {
  const blocking = !canStartWith(setup);
  return (
    <div
      className={`rounded-md border px-3 py-2.5 text-[12px] space-y-2 ${
        blocking ? "border-warning/40 bg-warning/10" : "border-border-strong/40 bg-bg-input"
      }`}
    >
      <p className={blocking ? "text-warning" : "text-text-base"}>{setup.message}</p>
      <div className="flex flex-wrap items-center gap-2">
        {setup.fix && (
          <>
            <span className="text-text-muted">Run in a terminal:</span>
            <code className="font-mono text-[11px] text-text-base bg-bg-base rounded px-1.5 py-0.5">{setup.fix}</code>
            <button
              onClick={() => void navigator.clipboard.writeText(setup.fix ?? "")}
              className="flex items-center gap-1 px-2 py-0.5 rounded-md border border-border-strong/40 text-text-base hover:bg-surface-hover"
            >
              <Copy size={11} />
              Copy
            </button>
          </>
        )}
        <button
          onClick={onRecheck}
          className="flex items-center gap-1 px-2 py-0.5 rounded-md border border-border-strong/40 text-text-base hover:bg-surface-hover"
        >
          <RefreshCw size={11} className={checking ? "animate-spin" : ""} />
          Check again
        </button>
      </div>
    </div>
  );
}

const TONE_CLASS: Record<SettingTone, string> = {
  danger: "text-danger",
  warning: "text-warning",
  neutral: "text-text-muted",
};

/** Ask the user to trust a folder, listing what its own settings do. */
function TrustReview({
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
  const { own, automatic } = splitTrustSettings(trust.settings);
  return (
    <div className="rounded-lg border border-border-strong/40 bg-bg-input p-4 space-y-3">
      <div className="flex items-center gap-2 text-[13px] font-medium text-text-base">
        <ShieldAlert size={15} className="text-warning" />
        Trust this folder?
      </div>
      <p className="text-[12px] text-text-muted">
        The agent applies this folder's own settings as soon as it starts. Trust it only if you trust everyone who
        can change it.
      </p>
      <p className="font-mono text-[11px] text-text-muted break-all">{trust.folder}</p>

      {own.length === 0 ? (
        <p className="text-[12px] text-text-base">This folder has no agent settings of its own.</p>
      ) : (
        <div className="rounded-md border border-border-strong/40 divide-y divide-border-strong/40 max-h-72 overflow-y-auto custom-scrollbar">
          {own.map((setting, i) => (
            <SettingRow key={i} setting={setting} />
          ))}
        </div>
      )}

      {automatic.length > 0 && (
        <details className="text-[12px] text-text-muted">
          <summary className="cursor-pointer select-none">
            Added by Automatic: {automatic.length} {automatic.length === 1 ? "hook" : "hooks"}
          </summary>
          <div className="mt-2 rounded-md border border-border-strong/40 divide-y divide-border-strong/40">
            {automatic.map((setting, i) => (
              <SettingRow key={i} setting={setting} />
            ))}
          </div>
        </details>
      )}

      {trust.settings.length > 0 && (
        <p className="text-[11px] text-text-muted">From {settingFiles(trust.settings).join(", ")}.</p>
      )}
      <p className="text-[11px] text-text-muted">You are asked once per folder on this computer.</p>

      <div className="flex justify-end gap-2">
        <button
          onClick={onCancel}
          disabled={busy}
          className="px-3 py-1.5 rounded-md text-[12px] border border-border-strong/40 text-text-base hover:bg-surface-hover"
        >
          Cancel
        </button>
        <button
          onClick={onTrust}
          disabled={busy}
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] bg-brand hover:bg-brand-hover text-white disabled:opacity-40"
        >
          {busy && <Loader2 size={12} className="animate-spin" />}
          Trust and start
        </button>
      </div>
    </div>
  );
}

function SettingRow({ setting }: { setting: RepoSetting }) {
  const { label, tone } = settingLabel(setting.kind);
  return (
    <div className="flex gap-3 px-3 py-1.5 text-[12px]">
      <span className={`shrink-0 w-[120px] ${TONE_CLASS[tone]}`}>{label}</span>
      <span className="font-mono text-[11px] text-text-base break-all">{setting.detail}</span>
    </div>
  );
}
