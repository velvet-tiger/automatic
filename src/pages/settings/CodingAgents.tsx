import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { homeDir } from "@tauri-apps/api/path";
import { listen } from "@tauri-apps/api/event";
import { ask } from "@tauri-apps/plugin-dialog";
import { Plus, RefreshCw } from "lucide-react";
import { AgentIcon } from "../../components/AgentIcon";
import { useTerminal, type TerminalTab } from "../../components/terminal/TerminalContext";
import {
  addAgentPlan,
  agentAccount,
  announceAgentClis,
  checkCliUpdates,
  CLI_UPDATES_CHANGED_EVENT,
  getCliUpdates,
  HAS_PLANS,
  listAgents,
  MAX_PLAN_LABEL,
  planChoiceLabel,
  removeAgentPlan,
  renameAgentPlan,
  setAgentCliEnabled,
  setAgentCliLocation,
  setAutoUpdateAgentClis,
  updateAgentCli,
  updateAllAgentClis,
  type AgentAccount,
  type AgentAction,
  type AgentId,
  type AgentSetup,
  type CliUpdate,
  type CliUpdates,
} from "../../lib/agentSessions";
import SessionNamingRow from "./SessionNamingRow";
import Switch from "./Switch";
import {
  UI2_BARE,
  UI2_BOX,
  UI2_BUTTON,
  UI2_HEADING,
  UI2_PAGE_INTRO,
  UI2_PAGE_TITLE,
  UI2_PRIMARY_BUTTON,
} from "../../lib/ui2Classes";

/** The key of an agent on one plan: `claude:` for the Default plan, `claude:<id>` for another. */
function entryKey(setup: { agent: AgentId; plan: string | null }): string {
  return `${setup.agent}:${setup.plan ?? ""}`;
}

/** Whether `agent`'s account is read when its page opens, rather than coming with its setup. */
function readsAccountOnRequest(agent: AgentId): boolean {
  return agent === "codex" || agent === "cursor";
}

/** A Codex or Cursor account read, by state. Claude Code's comes with its setup. */
type AccountRead =
  | { status: "loading" }
  | { status: "done"; account: AgentAccount | null }
  | { status: "failed"; error: string };

/**
 * A fix command started from the page: the tabs that already ran the same
 * command before it, and once seen, the key of the tab it runs in.
 */
interface WatchedCommand {
  before: Set<string>;
  tab: string | null;
}

/**
 * Whether the watched `command` has ended: its tab has an exit, or the tab
 * was seen and then closed. Records the tab's key the first time it shows.
 */
function commandEnded(watch: WatchedCommand, command: string, tabs: TerminalTab[]): boolean {
  if (watch.tab === null) {
    const started = tabs.find((t) => t.command === command && !watch.before.has(t.key));
    if (started === undefined) return false;
    watch.tab = started.key;
  }
  const tab = tabs.find((t) => t.key === watch.tab);
  return tab === undefined || tab.exit !== null;
}

/** `updates` with each agent in `agents` marked as updating. */
function markedUpdating(updates: CliUpdates, agents: AgentId[]): CliUpdates {
  return {
    ...updates,
    agents: updates.agents.map((a) => (agents.includes(a.agent) ? { ...a, status: { status: "updating" } } : a)),
  };
}

/** Whether an update that was running in `before` has ended in `after`. */
function anUpdateEnded(before: CliUpdates | null, after: CliUpdates): boolean {
  return after.agents.some(
    (a) => a.status.status !== "updating" && before?.agents.find((b) => b.agent === a.agent)?.status.status === "updating",
  );
}

/** The CLIs with a newer version that are not updating now. */
function pendingUpdates(updates: CliUpdates | null): CliUpdate[] {
  return (updates?.agents ?? []).filter((a) => a.updateAvailable && a.status.status !== "updating");
}

/** How often the "Checked …" text updates. */
const CHECKED_TICK_MS = 30_000;

/**
 * Settings > Coding agents: each agent CLI that sessions run, with its
 * version, the account it is signed in to, the commands that fix or change
 * it, where it is, and whether new sessions offer it. Above them, the model
 * that names new sessions.
 *
 * Fix commands run in a terminal tab, so the CLI's own sign-in and update
 * flows stay in charge. The page checks the CLIs again when such a tab's
 * command ends.
 */
export default function SettingsCodingAgents() {
  const { runCommand, tabs } = useTerminal();
  const [agents, setAgents] = useState<AgentSetup[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [checking, setChecking] = useState(false);
  const [checkedAt, setCheckedAt] = useState<number | null>(null);
  /** The agent and plan shown, by {@link entryKey}. */
  const [selected, setSelected] = useState("claude:");
  /** Codex account reads, by {@link entryKey}. Missing: not read since the last check. */
  const [codexAccounts, setCodexAccounts] = useState<Record<string, AccountRead>>({});
  /** Increases with each check, so a Codex account read for an older setup is dropped. */
  const accountRequest = useRef(0);
  const [planError, setPlanError] = useState<string | null>(null);
  const [toggleError, setToggleError] = useState<string | null>(null);
  /** Commands started from this page, by command. */
  const watched = useRef(new Map<string, WatchedCommand>());
  const [running, setRunning] = useState<Set<string>>(new Set());
  const [runError, setRunError] = useState<string | null>(null);
  /** The CLIs' versions and update state, from the backend's cache. */
  const [updates, setUpdates] = useState<CliUpdates | null>(null);
  /** The state last shown, so an update that ends can be noticed. */
  const updatesRef = useRef<CliUpdates | null>(null);
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [updatesError, setUpdatesError] = useState<string | null>(null);

  const recheck = useCallback(async () => {
    setChecking(true);
    try {
      const found = await listAgents();
      setAgents(found);
      announceAgentClis(found);
      setLoadError(null);
      setCheckedAt(Date.now());
      // The account may have changed with the setup, so it is read again when
      // shown. A read still running is for the old setup and is dropped.
      accountRequest.current += 1;
      setCodexAccounts({});
    } catch (e: unknown) {
      setLoadError(`Could not check the coding agents: ${String(e)}`);
    } finally {
      setChecking(false);
    }
  }, []);

  useEffect(() => {
    void recheck();
  }, [recheck]);

  /** Show `next`, and check the CLIs again when an update in it has ended, so the setup shows the new version. */
  const landUpdates = useCallback(
    (next: CliUpdates) => {
      const before = updatesRef.current;
      updatesRef.current = next;
      setUpdates(next);
      if (anUpdateEnded(before, next)) void recheck();
    },
    [recheck],
  );

  useEffect(() => {
    getCliUpdates()
      .then(landUpdates)
      .catch((e: unknown) => setUpdatesError(`Could not read the update state: ${String(e)}`));
    // The background loop and other windows change the state too.
    const unlisten = listen<CliUpdates>(CLI_UPDATES_CHANGED_EVENT, ({ payload }) => landUpdates(payload));
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, [landUpdates]);

  const checkForUpdates = async () => {
    setCheckingUpdates(true);
    setUpdatesError(null);
    try {
      landUpdates(await checkCliUpdates());
    } catch (e: unknown) {
      setUpdatesError(`Could not check for new versions: ${String(e)}`);
    } finally {
      setCheckingUpdates(false);
    }
  };

  /** Run `agents`' updates through `start`, showing them as updating until it answers. */
  const runUpdates = async (agents: AgentId[], start: () => Promise<CliUpdates>) => {
    setUpdatesError(null);
    if (updatesRef.current !== null) landUpdates(markedUpdating(updatesRef.current, agents));
    try {
      landUpdates(await start());
    } catch (e: unknown) {
      setUpdatesError(`Could not update: ${String(e)}`);
      // The backend did not take the update, so read what it holds.
      getCliUpdates()
        .then(landUpdates)
        .catch((read: unknown) => setUpdatesError(`Could not read the update state: ${String(read)}`));
    }
  };

  const toggleAutoUpdate = async () => {
    if (updates === null) return;
    setToggleError(null);
    const enabled = !updates.autoUpdate;
    try {
      await setAutoUpdateAgentClis(enabled);
      if (updatesRef.current !== null) landUpdates({ ...updatesRef.current, autoUpdate: enabled });
    } catch (e: unknown) {
      setToggleError(`Could not save the setting: ${String(e)}`);
    }
  };

  const updateFor = (agent: AgentId): CliUpdate | null => updates?.agents.find((a) => a.agent === agent) ?? null;
  const pending = pendingUpdates(updates);

  const shown = agents?.find((a) => entryKey(a) === selected) ?? agents?.[0] ?? null;
  const shownKey = shown ? entryKey(shown) : null;
  const codexAccount = shownKey !== null ? (codexAccounts[shownKey] ?? null) : null;

  // Codex and Cursor name their accounts only on request (Codex through its
  // app-server, Cursor through `cursor-agent about`), each taking about a
  // second, so the account is read when such an agent is open and signed in.
  const wantsCodexAccount =
    shown !== null && readsAccountOnRequest(shown.agent) && (shown.state === "ready" || shown.state === "apiKey");
  const shownAgent = shown?.agent ?? null;
  const shownPlan = shown?.plan ?? null;
  useEffect(() => {
    if (!wantsCodexAccount || shownKey === null || codexAccount !== null) return;
    const request = accountRequest.current;
    const land = (read: AccountRead) => {
      if (request === accountRequest.current) setCodexAccounts((all) => ({ ...all, [shownKey]: read }));
    };
    land({ status: "loading" });
    if (shownAgent === null) return;
    agentAccount(shownAgent, shownPlan)
      .then((account) => land({ status: "done", account }))
      .catch((e: unknown) => land({ status: "failed", error: String(e) }));
  }, [wantsCodexAccount, shownKey, shownAgent, shownPlan, codexAccount]);
  // A read still running when the page closes has nowhere to go.
  useEffect(
    () => () => {
      accountRequest.current += 1;
    },
    [],
  );

  // A watched command's tab that ended, or was closed before it ended,
  // means the CLI may have changed.
  useEffect(() => {
    let ended = false;
    for (const [command, watch] of watched.current) {
      if (commandEnded(watch, command, tabs)) {
        watched.current.delete(command);
        ended = true;
      }
    }
    if (!ended) return;
    setRunning(new Set(watched.current.keys()));
    void recheck();
  }, [tabs, recheck]);

  const run = async (action: AgentAction) => {
    setRunError(null);
    const before = new Set(tabs.filter((t) => t.command === action.command).map((t) => t.key));
    watched.current.set(action.command, { before, tab: null });
    setRunning(new Set(watched.current.keys()));
    let problem: string | null;
    try {
      problem = await runCommand({ command: action.command, folder: await homeDir() });
    } catch (e: unknown) {
      problem = String(e);
    }
    if (problem !== null) {
      watched.current.delete(action.command);
      setRunning(new Set(watched.current.keys()));
      setRunError(`Could not run "${action.label}": ${problem}`);
    }
  };

  const addPlan = async (agent: AgentId, label: string): Promise<string | null> => {
    setPlanError(null);
    try {
      const plan = await addAgentPlan(agent, label);
      setSelected(entryKey({ agent, plan: plan.id }));
      await recheck();
      return null;
    } catch (e: unknown) {
      return String(e);
    }
  };

  const removePlan = async (setup: AgentSetup) => {
    if (setup.plan === null) return;
    setPlanError(null);
    const name = planChoiceLabel(setup, agents ?? []);
    const confirmed = await ask(`Remove ${name}? New sessions can no longer use it, and its sessions cannot resume.`, {
      title: "Remove the plan?",
      kind: "warning",
      okLabel: "Remove",
      cancelLabel: "Cancel",
    });
    if (!confirmed) return;
    const deleteFolder = await ask(
      `Also delete the folder of ${name}? It holds the plan's sign-in and the conversations ${setup.label} kept for it. This cannot be undone.`,
      { title: "Delete the plan's folder?", kind: "warning", okLabel: "Delete folder", cancelLabel: "Keep folder" },
    );
    try {
      await removeAgentPlan(setup.agent, setup.plan, deleteFolder);
      setSelected(entryKey({ agent: setup.agent, plan: null }));
      await recheck();
    } catch (e: unknown) {
      setPlanError(`Could not remove the plan: ${String(e)}`);
    }
  };

  const toggle = async (setup: AgentSetup) => {
    setToggleError(null);
    try {
      await setAgentCliEnabled(setup.agent, !setup.enabled);
      // The switch is for the agent, so every plan of it follows.
      const next = (agents ?? []).map((a) => (a.agent === setup.agent ? { ...a, enabled: !setup.enabled } : a));
      setAgents(next);
      announceAgentClis(next);
    } catch (e: unknown) {
      setToggleError(`Could not save the setting: ${String(e)}`);
    }
  };

  return (
    <div>
      <div className="flex items-start justify-between gap-4 mb-5">
        <div>
          <h2 className={`text-lg font-medium mb-1 text-text-base ${UI2_PAGE_TITLE}`}>Coding agents</h2>
          <p className={`text-[13px] text-text-muted max-w-xl leading-relaxed ${UI2_PAGE_INTRO}`}>
            The CLIs that agent sessions run. Sessions use the account each CLI is signed in to, so they bill your Claude or
            ChatGPT plan.
          </p>
        </div>
        <div className="flex shrink-0 flex-col items-end gap-2">
          <button
            type="button"
            onClick={() => {
              void recheck();
              void checkForUpdates();
            }}
            disabled={checking || checkingUpdates}
            className="flex items-center gap-1.5 text-[12px] text-text-muted hover:text-text-base disabled:cursor-default"
          >
            <RefreshCw size={12} className={checking || checkingUpdates ? "animate-spin" : ""} />
            {checking || checkingUpdates ? "Checking…" : <CheckedText at={updates?.checkedAt ?? checkedAt} />}
          </button>
          {updates !== null && (
            <div className="flex items-center gap-2 text-[12px] text-text-base">
              <span aria-hidden="true">Keep agent CLIs up to date</span>
              <Switch on={updates.autoUpdate} label="Keep agent CLIs up to date" labelShown onToggle={() => void toggleAutoUpdate()} />
            </div>
          )}
          {updates !== null && !updates.autoUpdate && pending.length >= 2 && (
            <button
              type="button"
              onClick={() => void runUpdates(pending.map((a) => a.agent), updateAllAgentClis)}
              className={`px-3 py-1.5 rounded-md text-[12px] border bg-brand border-brand text-white hover:bg-brand-hover ${UI2_PRIMARY_BUTTON}`}
            >
              Update all
            </button>
          )}
        </div>
      </div>

      {loadError && <p className="mb-3 text-[13px] text-danger ui2:text-danger-text">{loadError}</p>}
      {updatesError && <p className="mb-3 text-[13px] text-danger ui2:text-danger-text">{updatesError}</p>}
      {toggleError && <p className="mb-3 text-[13px] text-danger ui2:text-danger-text">{toggleError}</p>}
      {planError && <p className="mb-3 text-[13px] text-danger ui2:text-danger-text">{planError}</p>}

      {agents !== null && <SessionNamingRow agents={agents} />}

      {agents === null ? (
        !loadError && <p className="text-[13px] text-text-muted">Checking the coding agents…</p>
      ) : (
        <div className={`grid grid-cols-[260px_1fr] rounded-lg border border-border-strong/40 bg-bg-input overflow-hidden min-h-[440px] ${UI2_BOX}`}>
          <ul aria-label="Coding agents" className="border-r border-border-strong/40 ui2:border-line">
            {agents.map((setup, index) => {
              const read = codexAccounts[entryKey(setup)];
              const account = readsAccountOnRequest(setup.agent) ? (read?.status === "done" ? read.account : null) : setup.account;
              const row =
                setup.plan === null ? (
                  <AgentRow
                    key={entryKey(setup)}
                    setup={setup}
                    label={planChoiceLabel(setup, agents)}
                    account={account}
                    update={updateFor(setup.agent)}
                    selected={shownKey === entryKey(setup)}
                    onSelect={() => setSelected(entryKey(setup))}
                    onToggle={() => void toggle(setup)}
                  />
                ) : (
                  <PlanRow
                    key={entryKey(setup)}
                    setup={setup}
                    account={account}
                    selected={shownKey === entryKey(setup)}
                    onSelect={() => setSelected(entryKey(setup))}
                  />
                );
              // Each agent's rows end with its Add plan row, unless it can
              // be signed in to one account only (Cursor).
              const last = agents[index + 1]?.agent !== setup.agent && HAS_PLANS[setup.agent];
              return last ? [row, <AddPlanRow key={`${setup.agent}:add`} setup={setup} onAdd={addPlan} />] : [row];
            })}
          </ul>
          {shown && (
            <AgentDetail
              key={entryKey(shown)}
              setup={shown}
              title={planChoiceLabel(shown, agents)}
              account={readsAccountOnRequest(shown.agent) ? codexAccount : { status: "done", account: shown.account }}
              running={running}
              runError={runError}
              checking={checking}
              update={updateFor(shown.agent)}
              onUpdate={() => void runUpdates([shown.agent], () => updateAgentCli(shown.agent))}
              onRun={(action) => void run(action)}
              onRecheck={() => void recheck()}
              onSaved={() => void recheck()}
              onRemove={() => void removePlan(shown)}
            />
          )}
        </div>
      )}
    </div>
  );
}

/** "Checked just now", "Checked 5 min ago" or "Checked at 14:05", kept up to date. */
function CheckedText({ at }: { at: number | null }) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), CHECKED_TICK_MS);
    return () => window.clearInterval(timer);
  }, []);
  if (at === null) return <>Check</>;
  const minutes = Math.floor((Math.max(now, at) - at) / 60_000);
  if (minutes < 1) return <>Checked just now</>;
  if (minutes < 60) return <>Checked {minutes} min ago</>;
  return <>Checked at {new Date(at).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" })}</>;
}

/** The dot colour and one-line summary of a setup. */
function summary(setup: AgentSetup, account: AgentAccount | null): { tone: "ready" | "warn" | "bad" | "idle"; text: string } {
  if (!setup.enabled) return { tone: "idle", text: "Off. Hidden from new sessions." };
  switch (setup.state) {
    case "ready":
      return { tone: "ready", text: account ? [account.email, account.plan].filter(Boolean).join(" · ") : "Ready" };
    case "apiKey":
      return { tone: "warn", text: "API key. Bills your API account." };
    case "signedOut":
      return { tone: "bad", text: "Not signed in" };
    case "tooOld":
      return { tone: "warn", text: "Too old for sessions" };
    case "notInstalled":
      return { tone: "bad", text: "Not installed" };
    case "locationInvalid":
      return { tone: "bad", text: "Location cannot be used" };
    case "unknown":
      return { tone: "warn", text: "Did not answer" };
  }
}

const DOT_CLASS = {
  ready: "bg-success",
  warn: "bg-warning",
  bad: "bg-danger",
  idle: "bg-text-muted/50",
} as const;

/** The list row's line about an update, or null when there is nothing to say. */
function updateLine(update: CliUpdate | null): { text: string; className: string } | null {
  if (update === null) return null;
  switch (update.status.status) {
    case "updating":
      return { text: "Updating…", className: "text-text-muted" };
    case "failed":
      return { text: "Update failed", className: "text-danger ui2:text-danger-text" };
    case "updated":
      if (update.updateAvailable) break;
      return { text: `Updated to ${update.status.version}`, className: "text-text-muted" };
    case "idle":
      break;
  }
  return update.updateAvailable ? { text: "Update available", className: "text-brand ui2:font-medium ui2:text-text-base" } : null;
}

/** One agent in the list, on its Default plan: its name, version, summary, update line and on/off switch. */
function AgentRow({
  setup,
  label,
  account,
  update,
  selected,
  onSelect,
  onToggle,
}: {
  setup: AgentSetup;
  /** The agent's name, with " · Default" when it has other plans. */
  label: string;
  account: AgentAccount | null;
  update: CliUpdate | null;
  selected: boolean;
  onSelect: () => void;
  onToggle: () => void;
}) {
  const { tone, text } = summary(setup, account);
  const line = updateLine(update);
  return (
    <li
      className={`flex items-start gap-2.5 px-3.5 py-3 border-b border-border-strong/30 ui2:border-line ${
        selected ? "bg-surface-active ui2:bg-selected" : "hover:bg-surface-hover ui2:hover:bg-hovered"
      } ${setup.enabled ? "" : "opacity-60"}`}
    >
      <button
        type="button"
        onClick={onSelect}
        aria-current={selected ? "true" : undefined}
        className="flex flex-1 min-w-0 items-start gap-2.5 text-left"
      >
        <AgentIcon agentId={setup.agent} size={20} />
        <span className="flex-1 min-w-0">
          <span className="flex items-baseline gap-1.5 text-[13px] font-medium text-text-base">
            {label}
            {setup.version && <span className="font-mono text-[11px] font-normal text-text-muted">v{setup.version}</span>}
          </span>
          <span className="mt-0.5 flex items-center gap-1.5 text-[12px] text-text-muted">
            <span className={`h-[7px] w-[7px] shrink-0 rounded-full ${DOT_CLASS[tone]}`} />
            <span className="truncate">{text}</span>
          </span>
          {line && <span className={`mt-0.5 block truncate text-[12px] ${line.className}`}>{line.text}</span>}
        </span>
      </button>
      <Switch on={setup.enabled} label={`Offer ${setup.label} for new sessions`} onToggle={onToggle} />
    </li>
  );
}

/** One extra plan of an agent, under the agent's row: its name and summary. */
function PlanRow({
  setup,
  account,
  selected,
  onSelect,
}: {
  setup: AgentSetup;
  account: AgentAccount | null;
  selected: boolean;
  onSelect: () => void;
}) {
  const { tone, text } = summary(setup, account);
  return (
    <li
      className={`border-b border-border-strong/30 ui2:border-line ${selected ? "bg-surface-active ui2:bg-selected" : "hover:bg-surface-hover ui2:hover:bg-hovered"} ${
        setup.enabled ? "" : "opacity-60"
      }`}
    >
      <button
        type="button"
        onClick={onSelect}
        aria-current={selected ? "true" : undefined}
        aria-label={`${setup.label} · ${setup.planLabel ?? ""}`}
        className="flex w-full min-w-0 flex-col py-2.5 pl-[44px] pr-3.5 text-left"
      >
        <span className="truncate text-[13px] text-text-base">{setup.planLabel}</span>
        <span className="mt-0.5 flex items-center gap-1.5 text-[12px] text-text-muted">
          <span className={`h-[7px] w-[7px] shrink-0 rounded-full ${DOT_CLASS[tone]}`} />
          <span className="truncate">{text}</span>
        </span>
      </button>
    </li>
  );
}

/**
 * The "Add plan" row at the end of an agent's rows. It opens a name field
 * that saves on Enter or when it loses focus. Escape, or an empty name,
 * closes it without saving.
 */
function AddPlanRow({
  setup,
  onAdd,
}: {
  setup: AgentSetup;
  /** Adds the plan and returns why it could not, or null. */
  onAdd: (agent: AgentId, label: string) => Promise<string | null>;
}) {
  const [editing, setEditing] = useState(false);
  const [value, setValue] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  /** True while a save runs, so Enter and the blur that follows save once. */
  const inFlight = useRef(false);

  const close = () => {
    setEditing(false);
    setValue("");
    setError(null);
  };

  const save = async () => {
    const label = value.trim();
    if (label === "") {
      close();
      return;
    }
    if (inFlight.current) return;
    inFlight.current = true;
    setSaving(true);
    const problem = await onAdd(setup.agent, label);
    inFlight.current = false;
    setSaving(false);
    if (problem === null) close();
    else setError(problem);
  };

  const id = `agent-add-plan-${setup.agent}`;
  return (
    <li className="border-b border-border-strong/30 px-3.5 py-2 ui2:border-line">
      {editing ? (
        <div className="pl-[30px]">
          <input
            id={id}
            type="text"
            autoFocus
            maxLength={MAX_PLAN_LABEL}
            value={value}
            placeholder="Plan name, such as Work"
            aria-label={`Name of the new ${setup.label} plan`}
            aria-invalid={error !== null}
            aria-describedby={error ? `${id}-error` : undefined}
            disabled={saving}
            onChange={(e) => setValue(e.target.value)}
            onBlur={() => void save()}
            onKeyDown={(e) => {
              if (e.key === "Enter") void save();
              if (e.key === "Escape") close();
            }}
            className={`w-full px-2 py-1 rounded-md border border-border-strong/40 bg-bg-base text-[12px] text-text-base placeholder:text-text-muted/70 ${UI2_BOX}`}
          />
          {error && (
            <p id={`${id}-error`} className="mt-1 text-[12px] text-danger ui2:text-danger-text">
              {error}
            </p>
          )}
        </div>
      ) : (
        <button
          type="button"
          onClick={() => setEditing(true)}
          className="flex items-center gap-1.5 pl-[30px] text-[12px] text-text-muted hover:text-text-base"
        >
          <Plus size={12} />
          Add {setup.label} plan
        </button>
      )}
    </li>
  );
}

/**
 * The selected agent on one plan: its status, account and fix commands,
 * then the plan's name and Remove for an extra plan, or the location for
 * the Default plan.
 */
function AgentDetail({
  setup,
  title,
  account,
  running,
  runError,
  checking,
  update,
  onUpdate,
  onRun,
  onRecheck,
  onSaved,
  onRemove,
}: {
  setup: AgentSetup;
  /** The agent's name, with the plan's when it has more than one. */
  title: string;
  account: AccountRead | null;
  running: Set<string>;
  runError: string | null;
  checking: boolean;
  update: CliUpdate | null;
  onUpdate: () => void;
  onRun: (action: AgentAction) => void;
  onRecheck: () => void;
  onSaved: () => void;
  onRemove: () => void;
}) {
  const showsVersion = setup.plan === null && setup.state !== "notInstalled" && setup.state !== "locationInvalid";
  // The Version panel has its own Update button when a newer version is out,
  // so the terminal one is left out rather than shown twice.
  const actions =
    showsVersion && update?.updateAvailable === true && setup.state === "ready"
      ? setup.actions.filter((a) => a.id !== "update")
      : setup.actions;
  return (
    <section aria-label={title} className="min-w-0 px-5 py-4">
      <div className="flex items-center gap-2.5 mb-3">
        <AgentIcon agentId={setup.agent} size={22} />
        <h3 className="text-[16px] font-medium text-text-base">{title}</h3>
        {setup.version && <span className="ml-auto font-mono text-[12px] text-text-muted">v{setup.version}</span>}
      </div>

      {showsVersion && (
        <>
          <SectionLabel>Version</SectionLabel>
          <VersionPanel setup={setup} update={update} onUpdate={onUpdate} />
        </>
      )}

      <SectionLabel>Status</SectionLabel>
      <div className={`rounded-lg border border-border-strong/40 bg-bg-base p-3.5 flex flex-col gap-2.5 ${UI2_BARE}`}>
        <StatusLine setup={setup} />
        {(setup.state === "ready" || setup.state === "apiKey") && <AccountDetails read={account} />}
        <div className="flex flex-wrap items-center gap-2">
          {actions.map((action, index) => (
            <button
              key={action.id}
              type="button"
              onClick={() => onRun(action)}
              disabled={running.has(action.command)}
              title={action.command}
              className={`px-3 py-1.5 rounded-md text-[12px] border disabled:opacity-50 disabled:cursor-default ${
                index === 0 && setup.state !== "ready"
                  ? `bg-brand border-brand text-white hover:bg-brand-hover ${UI2_PRIMARY_BUTTON}`
                  : `bg-bg-input border-border-strong/40 text-text-base hover:bg-surface-hover ${UI2_BUTTON}`
              }`}
            >
              {action.label}
            </button>
          ))}
          <button
            type="button"
            onClick={onRecheck}
            disabled={checking}
            className="flex items-center gap-1 px-2 py-1.5 text-[12px] text-text-muted hover:text-text-base disabled:cursor-default"
          >
            <RefreshCw size={11} className={checking ? "animate-spin" : ""} />
            Recheck
          </button>
        </div>
        {setup.actionsProblem && <p className="text-[12px] text-warning ui2:text-warning-text">{setup.actionsProblem}</p>}
        {runError && <p className="text-[12px] text-danger ui2:text-danger-text">{runError}</p>}
        {actions.length > 0 && (
          <p className="text-[12px] text-text-muted leading-relaxed">
            Each button runs its command in a terminal tab. Finish any sign-in in the browser window the CLI opens.
            Automatic checks again when the command ends.
          </p>
        )}
      </div>

      {setup.plan === null ? (
        <>
          <SectionLabel>Runtime</SectionLabel>
          <LocationField setup={setup} onSaved={onSaved} />
          <p className="mt-2 text-[12px] text-text-muted leading-relaxed">
            Sessions remove API keys and base URLs from the CLI's environment, so they bill your plan.
          </p>
        </>
      ) : (
        <>
          <SectionLabel>Plan</SectionLabel>
          <PlanField setup={setup} onSaved={onSaved} onRemove={onRemove} />
          <p className="mt-2 text-[12px] text-text-muted leading-relaxed">
            This plan has its own sign-in and its own saved conversations. It runs the same {setup.label} as the Default
            plan.
          </p>
          <p className="mt-1 text-[12px] text-text-muted leading-relaxed">
            The Default plan's rules and hooks also apply to this plan.
          </p>
        </>
      )}
    </section>
  );
}

/**
 * The installed version, the newer one when there is one with its Update
 * button, how the last update went, and the command that updates the CLI
 * by hand.
 */
function VersionPanel({ setup, update, onUpdate }: { setup: AgentSetup; update: CliUpdate | null; onUpdate: () => void }) {
  const manual = setup.actions.find((a) => a.id === "update")?.command ?? null;
  const updating = update?.status.status === "updating";
  const installed = setup.version ?? update?.installed ?? null;
  return (
    <div className={`rounded-lg border border-border-strong/40 bg-bg-base p-3.5 flex flex-col gap-2 ${UI2_BARE}`}>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2 text-[13px]">
        <span className="text-text-muted">Installed</span>
        <span className="font-mono text-text-base">{installed ? `v${installed}` : "Unknown"}</span>
        {update !== null && update.updateAvailable && update.latest && (
          <>
            <span className="text-brand ui2:font-medium ui2:text-text-base">{update.latest} available</span>
            <button
              type="button"
              onClick={onUpdate}
              disabled={updating}
              className={`ml-auto px-3 py-1.5 rounded-md text-[12px] border bg-brand border-brand text-white hover:bg-brand-hover disabled:opacity-50 disabled:cursor-default ${UI2_PRIMARY_BUTTON}`}
            >
              {updating ? "Updating…" : "Update"}
            </button>
          </>
        )}
        {update !== null && updating && !update.updateAvailable && <span className="text-text-muted">Updating…</span>}
      </div>
      {update?.status.status === "updated" && !update.updateAvailable && (
        <p className="text-[12px] text-text-muted">Updated to {update.status.version}.</p>
      )}
      {update?.status.status === "failed" && <p className="text-[12px] text-danger ui2:text-danger-text">Update failed: {update.status.message}</p>}
      {update?.checkError && (
        <p className="text-[12px] text-warning ui2:text-warning-text">Could not check for a newer version: {update.checkError}</p>
      )}
      {manual && (
        <div className="text-[12px] text-text-muted">
          <p>To update by hand, run this in a terminal:</p>
          <code className="mt-1 block select-text break-all font-mono text-[11px] text-text-base">{manual}</code>
        </div>
      )}
    </div>
  );
}

/**
 * An extra plan's name, saved on Enter or when the field loses focus, and
 * its Remove button. Shows why a name cannot be used.
 */
function PlanField({ setup, onSaved, onRemove }: { setup: AgentSetup; onSaved: () => void; onRemove: () => void }) {
  const savedLabel = setup.planLabel ?? "";
  const [value, setValue] = useState(savedLabel);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  /** True while a save runs, so Enter and the blur that follows save once. */
  const inFlight = useRef(false);

  useEffect(() => {
    setValue(setup.planLabel ?? "");
  }, [setup.planLabel]);

  const save = async () => {
    const next = value.trim();
    if (next === savedLabel || setup.plan === null) {
      setValue(savedLabel);
      setError(null);
      return;
    }
    if (inFlight.current) return;
    inFlight.current = true;
    setSaving(true);
    try {
      await renameAgentPlan(setup.agent, setup.plan, next);
      setError(null);
      onSaved();
    } catch (e: unknown) {
      setError(String(e));
    } finally {
      inFlight.current = false;
      setSaving(false);
    }
  };

  const id = `agent-plan-name-${setup.agent}-${setup.plan ?? ""}`;
  return (
    <div className={`rounded-lg border border-border-strong/40 bg-bg-base px-3.5 py-3 ${UI2_BARE} grid grid-cols-[1fr_260px] gap-4 items-center ui2:max-[1300px]:grid-cols-1 ui2:max-[1300px]:gap-2`}>
      <div>
        <label htmlFor={id} className="text-[13px] text-text-base">
          Name
        </label>
        <p className="mt-0.5 text-[12px] text-text-muted leading-relaxed">Shown when you pick an agent for a session.</p>
      </div>
      <div>
        <div className="flex items-center gap-2">
          <input
            id={id}
            type="text"
            spellCheck={false}
            maxLength={MAX_PLAN_LABEL}
            value={value}
            disabled={saving}
            aria-invalid={error !== null}
            aria-describedby={error ? `${id}-error` : undefined}
            onChange={(e) => setValue(e.target.value)}
            onBlur={() => void save()}
            onKeyDown={(e) => {
              if (e.key === "Enter") void save();
            }}
            className={`min-w-0 flex-1 px-2.5 py-1.5 rounded-md border border-border-strong/40 bg-bg-input text-[12px] text-text-base ${UI2_BOX}`}
          />
          <button
            type="button"
            onClick={onRemove}
            className="shrink-0 px-3 py-1.5 rounded-md text-[12px] border border-danger/40 text-danger hover:bg-danger/10 ui2:h-[30px] ui2:rounded-lg ui2:text-danger-text"
          >
            Remove
          </button>
        </div>
        {error && (
          <p id={`${id}-error`} className="mt-1 text-[12px] text-danger ui2:text-danger-text">
            {error}
          </p>
        )}
      </div>
    </div>
  );
}

function SectionLabel({ children }: { children: ReactNode }) {
  return <div className={`mt-4 mb-2 text-[10px] uppercase tracking-wider text-text-muted ${UI2_HEADING} ui2:mt-5 ui2:mb-1.5`}>{children}</div>;
}

/** What the state means for sessions, as a line or a notice. */
function StatusLine({ setup }: { setup: AgentSetup }) {
  const notice = (tone: "warn" | "bad", text: string) => (
    <p
      className={`rounded-md border px-3 py-2 text-[12px] leading-relaxed ${
        tone === "warn" ? "border-warning/30 bg-warning/10 text-warning ui2:text-warning-text" : "border-danger/30 bg-danger/10 text-danger ui2:text-danger-text"
      }`}
    >
      {text}
    </p>
  );
  switch (setup.state) {
    case "ready":
      return (
        <p className="flex items-center gap-2 text-[13px] text-text-base">
          <span className="h-[7px] w-[7px] rounded-full bg-success" />
          Signed in with your plan. Sessions can start.
        </p>
      );
    case "apiKey":
      return notice(
        "warn",
        `${setup.label} is signed in with an API key. Sessions still start, but they bill your API account, not your plan.`,
      );
    case "signedOut":
      return notice("bad", `${setup.label} is not signed in. Sessions cannot start.`);
    case "tooOld":
      return notice("warn", `${setup.message ?? `${setup.label} is too old.`} Sessions cannot start.`);
    case "notInstalled":
      return notice("bad", `${setup.label} was not found on your PATH. Install it, or set its location under Runtime.`);
    case "locationInvalid":
      return notice("bad", setup.message ?? `The ${setup.label} location cannot be used.`);
    case "unknown":
      return notice("warn", setup.message ?? `${setup.label} did not answer as expected.`);
  }
}

/** The account the CLI is signed in to, or why it is not shown. */
function AccountDetails({ read }: { read: AccountRead | null }) {
  if (read === null || read.status === "loading") {
    return <p className="text-[12px] text-text-muted">Reading the account…</p>;
  }
  if (read.status === "failed") {
    return <p className="text-[12px] text-danger ui2:text-danger-text">Could not read the account: {read.error}</p>;
  }
  const account = read.account;
  if (account === null) return null;
  return (
    <dl className="grid grid-cols-[110px_1fr] gap-x-3 gap-y-1 text-[12px]">
      <dt className="text-text-muted">Account</dt>
      <dd className="text-text-base break-all">{account.email}</dd>
      {account.organisation && (
        <>
          <dt className="text-text-muted">Organisation</dt>
          <dd className="text-text-base">{account.organisation}</dd>
        </>
      )}
      {account.plan && (
        <>
          <dt className="text-text-muted">Plan</dt>
          <dd className="text-text-base">{account.plan}</dd>
        </>
      )}
      {account.expires && (
        <>
          <dt className="text-text-muted">Sign-in expires</dt>
          <dd className="text-text-base">{formatDate(account.expires)}</dd>
        </>
      )}
    </dl>
  );
}

/** An ISO date as "5 Jan 2027", or as given when it does not parse. */
function formatDate(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return date.toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
}

/**
 * Where the CLI is. Empty finds it on the login shell's PATH. Saves on
 * Enter or when the field loses focus, and shows why a location cannot be
 * used.
 */
function LocationField({ setup, onSaved }: { setup: AgentSetup; onSaved: () => void }) {
  const [value, setValue] = useState(setup.location ?? "");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  /** True while a save runs, so Enter and the blur that follows save once. */
  const inFlight = useRef(false);
  const saved = setup.location ?? "";

  // A recheck can bring a new saved value, such as after a save elsewhere.
  useEffect(() => {
    setValue(setup.location ?? "");
  }, [setup.location]);

  const save = async () => {
    const next = value.trim();
    if (next === saved) {
      setError(null);
      return;
    }
    if (inFlight.current) return;
    inFlight.current = true;
    setSaving(true);
    try {
      await setAgentCliLocation(setup.agent, next === "" ? null : next);
      setError(null);
      onSaved();
    } catch (e: unknown) {
      setError(String(e));
    } finally {
      inFlight.current = false;
      setSaving(false);
    }
  };

  const id = `agent-location-${setup.agent}`;
  const found = !setup.fromOverride ? setup.program : null;
  return (
    <div className={`rounded-lg border border-border-strong/40 bg-bg-base px-3.5 py-3 ${UI2_BARE} grid grid-cols-[1fr_260px] gap-4 items-center ui2:max-[1300px]:grid-cols-1 ui2:max-[1300px]:gap-2`}>
      <div>
        <label htmlFor={id} className="text-[13px] text-text-base">
          Location
        </label>
        <p className="mt-0.5 text-[12px] text-text-muted leading-relaxed">
          Leave empty to find <code className="font-mono text-[11px]">{setup.agent}</code> on your login shell's PATH.
          {found && (
            <>
              {" "}
              Found at <code className="font-mono text-[11px] break-all">{found}</code>.
            </>
          )}
        </p>
      </div>
      <div>
        <input
          id={id}
          type="text"
          spellCheck={false}
          value={value}
          placeholder={found ?? "Not found"}
          disabled={saving}
          aria-invalid={error !== null}
          aria-describedby={error ? `${id}-error` : undefined}
          onChange={(e) => setValue(e.target.value)}
          onBlur={() => void save()}
          onKeyDown={(e) => {
            if (e.key === "Enter") void save();
          }}
          className={`w-full px-2.5 py-1.5 rounded-md border border-border-strong/40 bg-bg-input text-[12px] font-mono text-text-base placeholder:text-text-muted/70 ${UI2_BOX}`}
        />
        {error && (
          <p id={`${id}-error`} className="mt-1 text-[12px] text-danger ui2:text-danger-text">
            {error}
          </p>
        )}
      </div>
    </div>
  );
}
