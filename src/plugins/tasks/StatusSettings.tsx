import { useCallback, useEffect, useState, type ReactNode } from "react";
import { FooterSelect, type FooterSelectOption } from "../../components/FooterSelect";
import { readStatusSettings, saveStatusSettings, toTaskError } from "./api";
import { BOX, BUTTON, SECTION_LABEL } from "./parts";
import { readStatuses, refreshTasks, useProjectTasks } from "./tasksStore";
import type { EventTarget, ProjectTeam, StatusUpdateMode, StatusUpdates, TaskError } from "./types";
import { useAfterLimit, useStatuses } from "./useTasksRefresh";

const MODES: FooterSelectOption<StatusUpdateMode>[] = [
  { value: "offer", label: "Ask each time", help: "A box beside the button changes the task, or a question does after a pull request opens." },
  { value: "always", label: "Always", help: "Automatic changes the task without asking." },
  { value: "never", label: "Never", help: "Only you change a status here, by hand." },
];

type EventField = "on_start" | "on_pull_request" | "on_merge";

const EVENTS: { field: EventField; label: string; usual: "default_start" | "default_pull_request" | "default_merge" }[] = [
  { field: "on_start", label: "When a session starts", usual: "default_start" },
  { field: "on_pull_request", label: "When its pull request opens", usual: "default_pull_request" },
  { field: "on_merge", label: "When its work is merged", usual: "default_merge" },
];

/** What a project has before it chooses. Used only when the saved settings cannot be read and the user chooses again. */
const UNSET: StatusUpdates = { mode: "offer", on_start: { to: "default" }, on_pull_request: { to: "default" }, on_merge: { to: "default" }, since: null };

const DEFAULT = "default";
const NO_CHANGE = "no_change";
const BY_TEAM = "by_team";
/** A status's option. Its id comes from the tracker, so it must not meet the three above. */
const ofStatus = (id: string) => `status:${id}`;

function defaultName(team: ProjectTeam, usual: (typeof EVENTS)[number]["usual"]): string {
  return team.statuses.find((status) => status.id === team.targets[usual])?.name ?? "no change";
}

/** The statuses an event can move a task of `team` to, and `chosen` when it is none of them. */
function statusOptions(team: ProjectTeam, chosen: string | undefined): FooterSelectOption<string>[] {
  const options = team.statuses
    .filter((status) => status.selectable && status.kind !== "canceled")
    .map((status) => ({ value: ofStatus(status.id), label: status.name }));
  const known = chosen === undefined || options.some((option) => option.value === ofStatus(chosen));
  return known ? options : [...options, { value: ofStatus(chosen), label: "A status that cannot be used any more", disabled: true }];
}

/**
 * When the project's tasks change status by themselves, and to what. Each
 * pick is saved at once. Settings that cannot be read are never replaced
 * before the user chooses to.
 */
export function StatusSettings({ projectKey }: { projectKey: string }) {
  const { list, statuses, loading: listLoading, error: listError, hold } = useProjectTasks(projectKey);
  useStatuses(projectKey, list?.fetched_at ?? null);
  // The statuses wait for a first read of the tasks, and nothing else here reads those.
  const readTasks = useCallback(() => void refreshTasks(projectKey, { asked: false }), [projectKey]);
  useAfterLimit(list === null && hold?.kind === "rate" ? hold.until : null, readTasks);
  const [settings, setSettings] = useState<StatusUpdates | null>(null);
  const [readError, setReadError] = useState<TaskError | null>(null);
  const [saveError, setSaveError] = useState<TaskError | null>(null);
  const [saving, setSaving] = useState(false);
  /** The user chooses again over settings that cannot be read. Nothing of it is saved yet. */
  const [replacing, setReplacing] = useState(false);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let current = true;
    setReadError(null);
    setReplacing(false);
    readStatusSettings(projectKey).then(
      (found) => {
        if (!current) return;
        if (found === null || found === undefined) setReadError({ kind: "bad_reply", message: "Automatic could not read these settings.", retry_at: null });
        else setSettings(found);
      },
      (raised: unknown) => current && setReadError(toTaskError(raised)),
    );
    return () => {
      current = false;
    };
  }, [projectKey, attempt]);

  const save = async (patch: Partial<StatusUpdates>) => {
    if (settings === null || saving) return;
    setSaving(true);
    setSaveError(null);
    try {
      setSettings(await saveStatusSettings(projectKey, { ...settings, ...patch }));
      setReplacing(false);
      // Where a merged task goes depends on these.
      void readStatuses(projectKey, { settingsChanged: true });
    } catch (raised: unknown) {
      setSaveError(toTaskError(raised));
    }
    setSaving(false);
  };

  // While nothing is saved, the values on screen are only a proposal, so picking one saves it too.
  const keep = replacing ? () => void save({}) : undefined;
  const teams = statuses.result?.teams ?? [];
  const unread = statuses.error ?? (list === null && !listLoading ? (listError ?? hold?.error ?? null) : null);
  const readAgain = () => void (list === null ? refreshTasks(projectKey, { asked: true }) : readStatuses(projectKey, { asked: true }));
  return (
    <section aria-label="Status updates" className="space-y-2">
      <h3 className={SECTION_LABEL}>Status updates</h3>
      <p className="text-[12px] text-text-muted">
        Automatic can move a task in Linear when its session starts, opens a pull request or is merged. It only moves a task forward. Your whole team sees the change.
      </p>
      {readError !== null && (
        <div role="alert" className="flex items-center gap-3 rounded-lg border border-warning/40 bg-warning/10 px-4 py-2.5 text-[12px] text-text-base">
          <span className="min-w-0 flex-1 break-words">
            {readError.kind === "unreadable_settings"
              ? "This version of Automatic cannot read the saved status settings, so no task changes by itself. Update Automatic, or choose again. What you then pick replaces the saved settings."
              : readError.message}
          </span>
          {readError.kind === "unreadable_settings" ? (
            <button type="button" className={BUTTON} onClick={() => { setSettings(UNSET); setReadError(null); setReplacing(true); }}>
              Choose again
            </button>
          ) : (
            <button type="button" className={BUTTON} onClick={() => setAttempt((count) => count + 1)}>
              Try again
            </button>
          )}
        </div>
      )}
      {replacing && (
        <p role="status" className="rounded-lg border border-warning/40 bg-warning/10 px-4 py-2.5 text-[12px] text-text-base">
          Nothing is saved yet, so no task changes by itself. Your first pick replaces the saved settings with what is shown here.
        </p>
      )}
      {settings !== null && (
        <div className={`${BOX} space-y-3 px-4 py-3`}>
          <Setting label="Change a task's status">
            <FooterSelect size="field" label="Change a task's status" value={settings.mode} options={MODES} disabled={saving} onRepick={keep} onChange={(mode) => void save({ mode })} />
          </Setting>
          {(teams.length === 0 ? settings.mode !== "never" : unread !== null) && (
            <div className="flex items-center gap-3 text-[12px] text-text-muted">
              <p role="status" className="min-w-0 flex-1 break-words">
                {unread !== null
                  ? teams.length > 0
                    ? `The team's statuses could not be read again, so these can be old. Merged tasks may show no status to move to until they are. ${unread.message}`
                    : `The team's statuses could not be read, so no status can be chosen now. ${unread.message}`
                  : statuses.loading || listLoading || list === null
                    ? "Reading the team's statuses…"
                    : "This Linear project has no team with statuses."}
              </p>
              {unread !== null && unread.kind !== "rate_limited" && (
                <button type="button" className={BUTTON} disabled={statuses.loading || listLoading} onClick={readAgain}>
                  Try again
                </button>
              )}
            </div>
          )}
          {settings.mode !== "never" &&
            teams.length > 0 &&
            EVENTS.map(({ field, label, usual }) => (
              <EventSetting key={field} label={label} usual={usual} teams={teams} target={settings[field]} disabled={saving} onRepick={keep} onChange={(target) => void save({ [field]: target })} />
            ))}
          {settings.mode !== "never" && statuses.result?.more === true && (
            <p className="text-[11px] text-text-muted">This Linear project has more teams than Automatic reads. Only the first ones are here. Once you choose a status for a team, the others change only if they have their own.</p>
          )}
        </div>
      )}
      {saveError !== null && (
        <p role="alert" className="break-words text-[12px] text-danger ui2:text-danger-text">
          These settings were not saved. {saveError.message}
        </p>
      )}
    </section>
  );
}

function Setting({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-center gap-3 text-[12px] text-text-base">
      <span className="w-52 shrink-0 break-words">{label}</span>
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}

/** One event's target. A project with one team chooses a status at once. With several, each team has its own. */
function EventSetting({ label, usual, teams, target, disabled, onRepick, onChange }: {
  label: string;
  usual: (typeof EVENTS)[number]["usual"];
  teams: readonly ProjectTeam[];
  target: EventTarget;
  disabled: boolean;
  /** Called when the user picks the value already shown. */
  onRepick?: () => void;
  onChange: (target: EventTarget) => void;
}) {
  const only = teams.length === 1 ? teams[0]! : null;
  // Teams that are not read here keep their choice.
  const byTeam = target.to === "statuses" ? target.by_team : {};
  const hidden = Object.keys(byTeam).filter((id) => !teams.some((team) => team.id === id));
  const noChange = { value: NO_CHANGE, label: "No change" };
  const names = [...new Set(teams.map((team) => defaultName(team, usual)))];
  const usually = { value: DEFAULT, label: names.length === 1 ? `Default: ${names[0]}` : "Default for each team" };
  const choose = (team: ProjectTeam, value: string) => {
    const next = { ...byTeam };
    if (value === NO_CHANGE) delete next[team.id];
    else next[team.id] = value.slice(ofStatus("").length);
    onChange({ to: "statuses", by_team: next });
  };
  // The ids come from the tracker, so one such as "constructor" must not find what every object has.
  const savedFor = (team: ProjectTeam) => (Object.prototype.hasOwnProperty.call(byTeam, team.id) ? byTeam[team.id] : undefined);
  const chosenIn = (team: ProjectTeam) => {
    const saved = savedFor(team);
    return saved === undefined ? NO_CHANGE : ofStatus(saved);
  };
  const others = hidden.length > 0 && (
    <p className="pl-[220px] text-[11px] text-text-muted">
      A team that is not shown here has its own choice. Default replaces it{only === null && ", and so does No change for all teams"}.
    </p>
  );

  if (only !== null) {
    return (
      <div className="space-y-1.5">
        <Setting label={label}>
          <FooterSelect
            size="field"
            label={label}
            value={target.to === "statuses" ? chosenIn(only) : target.to}
            options={[usually, noChange, ...statusOptions(only, savedFor(only))]}
            disabled={disabled}
            onRepick={onRepick}
            // No change for this team alone, when another one has its own choice.
            onChange={(value) => (value === DEFAULT || (value === NO_CHANGE && hidden.length === 0) ? onChange({ to: value }) : choose(only, value))}
          />
        </Setting>
        {others}
      </div>
    );
  }
  const defaults = Object.fromEntries(teams.flatMap((team) => (team.targets[usual] === null ? [] : [[team.id, team.targets[usual]]])));
  return (
    <div className="space-y-1.5">
      <Setting label={label}>
        <FooterSelect
          size="field"
          label={label}
          value={target.to === "statuses" ? BY_TEAM : target.to}
          options={[usually, noChange, { value: BY_TEAM, label: "Choose for each team" }]}
          disabled={disabled}
          onRepick={onRepick}
          onChange={(value) => onChange(value === BY_TEAM ? { to: "statuses", by_team: defaults } : { to: value as "default" | "no_change" })}
        />
      </Setting>
      {others}
      {target.to === "default" && names.length > 1 && (
        <p className="pl-[220px] text-[11px] text-text-muted">{teams.map((team) => `${team.name}: ${defaultName(team, usual)}`).join(" · ")}</p>
      )}
      {target.to === "statuses" &&
        teams.map((team) => (
          <div key={team.id} className="pl-4">
            <Setting label={team.name}>
              <FooterSelect
                size="field"
                label={`${label}, ${team.name}`}
                value={chosenIn(team)}
                options={[noChange, ...statusOptions(team, savedFor(team))]}
                disabled={disabled}
                onRepick={onRepick}
                onChange={(value) => choose(team, value)}
              />
            </Setting>
          </div>
        ))}
    </div>
  );
}
