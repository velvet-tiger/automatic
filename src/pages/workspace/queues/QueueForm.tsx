import { useEffect, useId, useState, type ReactNode } from "react";
import { FooterSelect } from "../../../components/FooterSelect";
import { listGroupNames } from "../../../lib/orchestrators";
import {
  NEW_QUEUE,
  QUEUE_NAME_MAX,
  QUEUE_USE_MAX,
  cleanSettings,
  createQueue,
  settingsProblem,
  updateQueue,
  withAlone,
  withHeavy,
  type QueueSettings,
  type QueueView,
} from "../../../lib/queues";
import { UI2_FIELD, UI2_HEADING, UI2_PAGE_TITLE, UI2_QUIET } from "../../../lib/ui2Classes";
import { useAgentSessions } from "../../utilities/agent-sessions/AgentSessionsProvider";
import ScopePicker from "../../utilities/agent-sessions/ScopePicker";
import { COUNT_OPTIONS } from "./countOptions";
import { QUEUE_BUTTON, QUEUE_PRIMARY_BUTTON } from "./queueClasses";

type ScopeChoice = "all" | "chosen";

const SCOPE_OPTIONS: { value: ScopeChoice; label: string }[] = [
  { value: "all", label: "All projects" },
  { value: "chosen", label: "Chosen projects and groups" },
];

/** What the picker shows for a chosen project that Automatic no longer lists, in place of its key. */
const UNKNOWN_PROJECT = "Unknown project";

const FIELD_CLASS = `w-full rounded-md border border-border-strong/40 bg-bg-input px-3 py-1.5 text-[13px] text-text-base focus:border-brand focus:outline-none ${UI2_FIELD}`;

/**
 * The form for a new queue, or for editing `initial`. `otherNames` are the
 * names of the other queues, which a name may not repeat. `onSaved` runs
 * once the queue is saved. A failed save shows here and keeps what was typed.
 */
export default function QueueForm({ initial, otherNames, onSaved, onCancel }: {
  initial: QueueView | null;
  otherNames: readonly string[];
  onSaved: () => void;
  onCancel: () => void;
}) {
  const { projects } = useAgentSessions();
  const [settings, setSettings] = useState<QueueSettings>(() => initial?.settings ?? NEW_QUEUE);
  // Kept apart from the settings, so a switch to All projects and back keeps the choice.
  const [chosen, setChosen] = useState({ projects: initial?.settings.scope?.projects ?? [], groups: initial?.settings.scope?.groups ?? [] });
  const [groups, setGroups] = useState<string[]>([]);
  const [groupsError, setGroupsError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const nameId = useId();
  const useForId = useId();
  const useForHelpId = useId();

  useEffect(() => {
    let current = true;
    listGroupNames()
      .then((names) => {
        if (current) setGroups(names);
      })
      .catch((e: unknown) => {
        if (current) setGroupsError(`Could not list the groups: ${String(e)}`);
      });
    return () => {
      current = false;
    };
  }, []);

  const pickScope = (choice: ScopeChoice) =>
    setSettings((s) => ({ ...s, scope: choice === "all" ? null : { kind: "many", ...chosen } }));

  const known = new Set(projects.map((p) => p.key));
  const projectOptions = [
    // An archived project can start no session, so it shows only while it is chosen.
    ...projects.filter((p) => p.archived !== true || chosen.projects.includes(p.key)).map((p) => ({ value: p.key, label: p.name })),
    ...chosen.projects.filter((key) => !known.has(key)).map((key) => ({ value: key, label: UNKNOWN_PROJECT })),
  ];

  const save = async () => {
    if (saving) return;
    const problem = settingsProblem(settings, otherNames);
    setError(problem);
    if (problem !== null) return;
    setSaving(true);
    try {
      const clean = cleanSettings(settings);
      if (initial === null) await createQueue(clean);
      else await updateQueue(initial.id, clean);
    } catch (e: unknown) {
      setError(`Could not save the queue: ${String(e)}`);
      setSaving(false);
      return;
    }
    onSaved();
  };

  const title = initial === null ? "New queue" : `Edit ${initial.settings.name}`;
  return (
    <form
      aria-label={title}
      className="max-w-2xl space-y-5"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <h1 className={`break-words text-[15px] font-semibold text-text-base ${UI2_PAGE_TITLE}`}>{title}</h1>

      <div>
        <FieldLabel htmlFor={nameId}>Name</FieldLabel>
        <input
          id={nameId}
          value={settings.name}
          maxLength={QUEUE_NAME_MAX}
          placeholder="Tests and builds"
          onChange={(e) => setSettings((s) => ({ ...s, name: e.target.value }))}
          className={FIELD_CLASS}
        />
      </div>

      <div>
        <FieldLabel htmlFor={useForId}>When should agents use it?</FieldLabel>
        <textarea
          id={useForId}
          aria-describedby={useForHelpId}
          value={settings.useFor}
          maxLength={QUEUE_USE_MAX}
          rows={3}
          placeholder="Full test suites and builds"
          onChange={(e) => setSettings((s) => ({ ...s, useFor: e.target.value }))}
          className={FIELD_CLASS}
        />
        <Help id={useForHelpId}>Agents read this to choose the queue.</Help>
      </div>

      <div>
        <FieldLabel>Projects</FieldLabel>
        <FooterSelect<ScopeChoice>
          size="field"
          label="Projects"
          value={settings.scope === null ? "all" : "chosen"}
          options={SCOPE_OPTIONS}
          onChange={pickScope}
          className="w-64"
        />
        <Help>Sessions in these projects can use it.</Help>
        {settings.scope !== null && (
          <div className="mt-2">
            <ScopePicker
              projects={projectOptions}
              groups={groups}
              selectedProjects={chosen.projects}
              selectedGroups={chosen.groups}
              onChange={(nextProjects, nextGroups) => {
                const next = { projects: nextProjects, groups: nextGroups };
                setChosen(next);
                setSettings((s) => ({ ...s, scope: { kind: "many", ...next } }));
              }}
            />
          </div>
        )}
        {groupsError !== null && (
          <p role="alert" className="mt-1 break-words text-[12px] text-danger ui2:text-danger-text">
            {groupsError}
          </p>
        )}
      </div>

      <div>
        <FieldLabel>How many at once?</FieldLabel>
        <FooterSelect
          size="field"
          label="How many at once?"
          value={String(settings.maxRunning)}
          options={COUNT_OPTIONS}
          disabled={settings.alone}
          onChange={(count) => setSettings((s) => ({ ...s, maxRunning: Number(count) }))}
          className="w-20"
        />
        {settings.alone && <Help>A queue that runs alone has one run at a time.</Help>}
      </div>

      <CheckField
        label="Heavy work"
        help="Tests, builds and other work that slows this computer. All heavy queues share one limit."
        checked={settings.heavy}
        onChange={(heavy) => setSettings((s) => withHeavy(s, heavy))}
      />
      <CheckField
        label="Runs alone"
        help={
          settings.heavy
            ? "No other heavy run starts until it ends. Use it for measurements."
            : "Needs Heavy work. No other heavy run starts until it ends."
        }
        checked={settings.alone}
        disabled={!settings.heavy}
        onChange={(alone) => setSettings((s) => withAlone(s, alone))}
      />

      {error !== null && (
        <p role="alert" className="break-words text-[12px] text-danger ui2:text-danger-text">
          {error}
        </p>
      )}

      <div className="flex items-center gap-2">
        <button type="submit" disabled={saving} className={QUEUE_PRIMARY_BUTTON}>
          {initial === null ? "Create queue" : "Save"}
        </button>
        <button type="button" disabled={saving} onClick={onCancel} className={QUEUE_BUTTON}>
          Cancel
        </button>
      </div>
    </form>
  );
}

/** The name above a field. Without `htmlFor`, the control names itself. */
function FieldLabel({ htmlFor, children }: { htmlFor?: string; children: ReactNode }) {
  const className = `mb-1.5 block text-[12px] font-medium text-text-base ${UI2_HEADING}`;
  return htmlFor === undefined ? (
    <span aria-hidden="true" className={className}>
      {children}
    </span>
  ) : (
    <label htmlFor={htmlFor} className={className}>
      {children}
    </label>
  );
}

/** One line under a field that says what it does. */
function Help({ id, children }: { id?: string; children: ReactNode }) {
  return (
    <p id={id} className={`mt-1 text-[12px] text-text-muted ${UI2_QUIET}`}>
      {children}
    </p>
  );
}

/** A checkbox with its name and one line of help. */
function CheckField({ label, help, checked, disabled = false, onChange }: {
  label: string;
  help: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
}) {
  const id = useId();
  const helpId = useId();
  return (
    <div className={`flex items-start gap-2.5 ${disabled ? "opacity-60" : ""}`}>
      <input
        id={id}
        type="checkbox"
        checked={checked}
        disabled={disabled}
        aria-describedby={helpId}
        onChange={(e) => onChange(e.target.checked)}
        className="mt-0.5 accent-brand"
      />
      <div className="min-w-0">
        <label htmlFor={id} className="text-[13px] text-text-base">
          {label}
        </label>
        <p id={helpId} className={`text-[12px] text-text-muted ${UI2_QUIET}`}>
          {help}
        </p>
      </div>
    </div>
  );
}
