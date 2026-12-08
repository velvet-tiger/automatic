import { useEffect, useRef, useState } from "react";
import { AlertCircle, Copy, Folder, Loader2, RefreshCw, ShieldAlert } from "lucide-react";
import {
  canStartWith,
  checkAttachments,
  fitChoice,
  folderTrust,
  listModels,
  saveChoice,
  savedChoice,
  sendPrompt,
  PROMPT_PENDING_NOTICE,
  settingFiles,
  settingLabel,
  sortTrustSettings,
  startSession,
  trustFolder,
  type AgentId,
  type AgentSetup,
  type FolderTrust,
  type ModelChoice,
  type ModelOption,
  type PermissionMode,
  type RepoSetting,
  type SettingTone,
} from "../../../lib/agentSessions";
import ChoiceSelect from "./ChoiceSelect";
import { addAttachments, type ComposerAttachment } from "./attachments";
import Composer, { DropOverlay, FooterSelect } from "./Composer";
import ModeSelect from "./ModeSelect";
import { useFileDrop } from "./useFileDrop";

export interface ProjectOption {
  /** local_key, or the name before a key exists. */
  key: string;
  name: string;
}

/**
 * A new chat: an empty pane with the message box at the bottom. The first
 * message starts a session in the chosen project with the chosen agent,
 * then sends the message. The first session in a folder asks the user to
 * trust it first, and keeps the message until they do. Files dropped here
 * or picked with Attach go with the first message.
 *
 * The project follows the project the session list is filtered to, each
 * time that filter changes. The user can still pick another one here.
 *
 * The model and effort start as the last ones chosen for the agent. Until
 * the agent's model list arrives, and if it cannot be read, both stay on
 * the CLI's default. The permission mode starts as Ask every time.
 */
export default function NewSession({
  agents,
  projects,
  preferredProject,
  onRecheck,
  onStarted,
}: {
  agents: AgentSetup[];
  projects: ProjectOption[];
  /** The project the session list is filtered to, or null. */
  preferredProject: string | null;
  onRecheck: () => Promise<void>;
  /** The session started. `sendError` says why its first message failed, if it did. */
  onStarted: (sessionId: string, sendError: string | null) => void;
}) {
  const [agent, setAgent] = useState<AgentId>("claude");
  const [project, setProject] = useState("");
  const [text, setText] = useState("");
  const [attachments, setAttachments] = useState<ComposerAttachment[]>([]);
  const dropZone = useRef<HTMLDivElement>(null);
  const [review, setReview] = useState<FolderTrust | null>(null);
  const [busy, setBusy] = useState(false);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** Each agent's models, once read. Missing: still loading, or failed. */
  const [models, setModels] = useState<Partial<Record<AgentId, ModelOption[]>>>({});
  const [choices, setChoices] = useState<Partial<Record<AgentId, ModelChoice>>>({});
  /** Not remembered: each new chat starts in Ask. */
  const [mode, setMode] = useState<PermissionMode>("ask");

  useEffect(() => {
    if (preferredProject !== null) setProject(preferredProject);
  }, [preferredProject]);

  useEffect(() => {
    if (models[agent] !== undefined) return;
    let current = true;
    listModels(agent)
      .then((list) => {
        if (current) setModels((m) => ({ ...m, [agent]: list }));
      })
      .catch((e: unknown) => {
        // The session can still start on the CLI's default model.
        console.warn(`[agent-sessions] could not list the ${agent} models`, e);
      });
    return () => {
      current = false;
    };
  }, [agent, models]);

  const agentModels = models[agent] ?? [];
  const choice = fitChoice(choices[agent] ?? savedChoice(agent), agentModels);
  const choose = (next: ModelChoice) => {
    const fitted = fitChoice(next, agentModels);
    setChoices((c) => ({ ...c, [agent]: fitted }));
    saveChoice(agent, fitted);
  };

  // A filtered project without a folder is not in `projects`; fall back.
  const chosenProject = (projects.some((p) => p.key === project) ? project : "") || projects[0]?.key || "";
  const setup = agents.find((a) => a.agent === agent);
  const canSend = review === null && chosenProject !== "" && setup !== undefined && canStartWith(setup);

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

  /** Start the session, then send the message typed so far. */
  const startAndSend = async () => {
    const message = text.trim();
    const files = attachments.map((a) => a.path);
    const id = await startSession(chosenProject, agent, choice, mode);
    let sendError: string | null = null;
    try {
      if ((await sendPrompt(id, message, files)) === "pending") sendError = PROMPT_PENDING_NOTICE;
    } catch (e: unknown) {
      sendError = `The session started, but the message was not sent: ${String(e)}`;
    }
    setText("");
    setAttachments([]);
    onStarted(id, sendError);
  };

  const send = () =>
    run(async () => {
      // A bad file must not start an empty session.
      if (attachments.length > 0) await checkAttachments(attachments.map((a) => a.path));
      const trust = await folderTrust(chosenProject);
      if (trust.trusted) {
        await startAndSend();
      } else {
        setReview(trust);
      }
    });

  const trustAndStart = (trust: FolderTrust) =>
    run(async () => {
      await trustFolder(chosenProject, trust.fingerprint);
      setReview(null);
      await startAndSend();
    });

  const recheck = async () => {
    setChecking(true);
    await onRecheck();
    setChecking(false);
  };

  const locked = review !== null || busy;
  const attach = (paths: string[]) => setAttachments((current) => addAttachments(current, paths));
  const dragOver = useFileDrop(dropZone, attach, !locked);

  return (
    <div ref={dropZone} className="relative flex-1 flex flex-col min-w-0">
      <DropOverlay active={dragOver} />
      <div className="flex-1" />
      <div className="px-6 pb-5 shrink-0">
        <div className="max-w-[760px] mx-auto space-y-3">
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

          <Composer
            value={text}
            onChange={setText}
            onSubmit={() => void send()}
            placeholder="Describe a task or ask a question"
            canSend={canSend}
            busy={busy}
            attachments={attachments}
            onAttach={locked ? undefined : attach}
            onRemoveAttachment={
              locked ? undefined : (path) => setAttachments((current) => current.filter((a) => a.path !== path))
            }
            left={
              projects.length === 0 ? (
                <span className="px-1.5 py-1">No projects with a folder</span>
              ) : (
                <FooterSelect
                  label="Project"
                  icon={<Folder size={13} className="shrink-0" />}
                  value={chosenProject}
                  options={projects.map((p) => ({ value: p.key, label: p.name }))}
                  onChange={setProject}
                  disabled={locked}
                />
              )
            }
            right={
              <>
                <ModeSelect value={mode} onChange={setMode} disabled={locked} />
                <ChoiceSelect models={agentModels} value={choice} onChange={choose} disabled={locked} />
                <FooterSelect
                  label="Agent"
                  value={agent}
                  options={agents.map((a) => ({ value: a.agent, label: a.label }))}
                  onChange={setAgent}
                  disabled={locked}
                />
              </>
            }
          />
        </div>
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
  const settings = sortTrustSettings(trust.settings);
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

      {settings.length === 0 ? (
        <p className="text-[12px] text-text-base">This folder has no agent settings of its own.</p>
      ) : (
        <div className="rounded-md border border-border-strong/40 divide-y divide-border-strong/40 max-h-72 overflow-y-auto custom-scrollbar">
          {settings.map((setting, i) => (
            <SettingRow key={i} setting={setting} />
          ))}
        </div>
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
      <span className="font-mono text-[11px] text-text-base break-all">
        {setting.detail}
        {setting.addedByAutomatic && (
          <span className="ml-2 font-sans text-text-muted">(marked as written by Automatic)</span>
        )}
      </span>
    </div>
  );
}
