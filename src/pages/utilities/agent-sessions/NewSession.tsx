import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { AlertCircle, Briefcase, Copy, Folder, FolderGit2, GitBranch, RefreshCw } from "lucide-react";
import {
  effortLabel,
  effortsFor,
  canStartWith,
  checkAttachments,
  checkOutWorktree,
  createSessionSet,
  cliDefaultChoice,
  enabledAgentFor,
  finishWorktree,
  defaultWorktreeBranch,
  EMPTY_DRAFT,
  fitChoice,
  folderTrust,
  lastDefaultModel,
  listModels,
  agentChoices,
  knownPlan,
  setupFor,
  choiceForModel,
  saveEffort,
  saveDraft,
  saveMode,
  modeFor,
  modeNoteFor,
  saveModel,
  savedDraft,
  savedMode,
  startingChoice,
  sendPrompt,
  PROMPT_PENDING_NOTICE,
  resolveStart,
  reviewFingerprint,
  settingsDefaultChoice,
  sessionSetTrust,
  startSession,
  trustFolder,
  trustSessionSet,
  trustWorktree,
  untrustedFolders,
  worktreeRepositories,
  worktreeTrust,
  type AgentId,
  type AgentSetup,
  type CheckedOutWorktree,
  type Draft,
  type FolderTrust,
  type ModelChoice,
  type ModelOption,
  type PermissionMode,
  type SessionRepositories,
  type SessionSet,
  type SessionWorktree,
  type SetFolderTrust,
  type SessionSummary,
  type TaskLink,
} from "../../../lib/agentSessions";
import { appendToMessage } from "../../../lib/contextRail";
import { DraftTask } from "../../../plugins/tasks/DraftTask";
import { useMoveOffer } from "../../../plugins/tasks/useMoveOffer";
import { firstMessage } from "../../../plugins/tasks/sessionLogic";
import { usePlugin } from "../../../plugins/usePlugin";
import { useSessionDefaultsSettled, useSessionStartLayers } from "../../../lib/sessionDefaultsSetting";
import { saveFavourites, useFavouriteProjects, withFavourite } from "../../../lib/favouriteProjects";
import type { SidebarGroup } from "../../../lib/useProjectGroups";
import { groupNamesByProject, projectActivity, startingProject } from "./projectPickerOptions";
import { ProjectSelect } from "./ProjectSelect";
import { ProjectPickerModal } from "./ProjectPickerModal";
import { openSettingsPage } from "../../../lib/settingsNavigation";
import ModelPicker from "./ModelPicker";
import { addAttachments, fileName, type ComposerAttachment } from "./attachments";
import Composer, { DropOverlay } from "./Composer";
import { FooterSelect } from "../../../components/FooterSelect";
import { startingWorkType, useWorkTypes } from "../../../lib/workTypes";
import ModeSelect from "./ModeSelect";
import SkillsModal from "./SkillsModal";
import { SetTrustReview, TrustReview } from "./TrustReview";
import { RepositoryPicker } from "../../workspace/projects/git/RepositoryPicker";
import { useFileDrop } from "./useFileDrop";
import { useDictation } from "../../../lib/dictation";
import type { SessionDraft } from "./AgentSessionsProvider";
import StartSteps from "./StartSteps";
import {
  beginStep,
  cancelRemaining,
  countOf,
  failStep,
  finishStep,
  newStartProgress,
  requestCancel,
  resumeStart,
  skipStep,
  waitOnStep,
  type StartProgress,
  type StartStepId,
} from "./startProgress";

/** Where a new session runs: the project folder, or a new git worktree of it. */
type Where = "project" | "worktree";

const WHERE_OPTIONS: { value: Where; label: string }[] = [
  { value: "project", label: "Project folder" },
  { value: "worktree", label: "New worktree" },
];

/** The row of the work type list that opens the editor. No work type has this id. */
const EDIT_WORK_TYPES = "edit";

const NO_CHOICE: ModelChoice = { model: null, effort: null };

export interface ProjectOption {
  /** local_key, or the name before a key exists. */
  key: string;
  name: string;
  /** The project's folder. Only projects with a folder are listed. */
  directory: string;
  /** This machine treats the project as read-only, so it cannot take a new session. */
  readOnly: boolean;
  /** Archived on this machine. The picker leaves it out unless it is the chosen project. */
  archived?: boolean;
}

/** The task a new session starts from. */
interface StartingTask {
  project: string;
  link: TaskLink;
  /** The project's unsent text before the first message was added to it. */
  before: string;
  /** That text with the first message. While the message box still holds it, the user changed nothing. */
  text: string;
}

/** `draft` without the first message that `task` added. Text the user edited stays whole. */
function withoutTaskMessage(draft: Draft, task: StartingTask): Draft {
  return draft.text === task.text ? { ...draft, text: task.before } : draft;
}

/** The default for `sessions`, kept stable so the picker's activity is not recomputed each render. */
const NO_SESSIONS: readonly SessionSummary[] = [];

/**
 * A new chat: a heading that names the project, with the message box below
 * it in the middle of the pane. The project name in the heading picks the
 * project. Its list shows the favourites, then projects with open
 * sessions, and searches every project; a button opens the full picker,
 * which browses every project by list and group. Below the box, one row
 * holds where the session runs (and the worktree's branch) and the
 * permission mode. The first
 * message starts a session in the chosen project with the chosen agent,
 * then sends the message. The first session in a folder asks the user to
 * trust it first, and keeps the message until they do. Files dropped here
 * or picked with Attach go with the first message.
 *
 * The project follows the project the session list is filtered to, each
 * time that filter changes. With no filter, it starts as the project of the
 * session last viewed, else the first favourite, else the first project.
 * The user can still pick another one here.
 *
 * The model starts as the last one chosen for the agent in the project, and
 * each model keeps its own effort there. Until the agent's model list
 * arrives, and if it cannot be read, both stay on the CLI's default. The
 * permission mode starts as the last one picked in the project, or Ask.
 * Allow all is never carried over. Where the project has no last pick, the
 * agent, model, effort, mode and Where start from the new session defaults
 * in Settings > Workspace. Those load after the screen opens, so a value the
 * user already changed here is kept. With no model or effort chosen, the
 * footer names the ones the CLI will use, where its settings, its model list
 * or the last session in the project tell.
 *
 * "Where" can run the session in a new git worktree instead of the project
 * folder. The worktree is made on the first message, on the branch named
 * here. It is kept if the start fails, so sending again reuses it rather
 * than making another. A worktree whose agent settings differ from the
 * trusted project folder asks for trust like a new folder. When the project
 * folder is not a git repository but holds some, the user picks one or
 * more of them. The session then runs in a folder of its own, with a
 * worktree of each, and one trust review covers them all.
 *
 * Each project keeps its own unsent message, so leaving this screen or
 * switching project does not lose it. Picking a project with no unsent
 * message takes the current one along. Attached files are kept until the
 * app quits, and a kept file that can no longer be attached is dropped
 * when the project is shown again.
 *
 * Skills lists the project's skills. Running one starts the session the
 * same way Send does, with the skill as the first message and the text
 * typed so far as its input. The list has the same work type picker as
 * this screen, so the type can be set before the skill runs.
 *
 * A `draft` made elsewhere in the app, such as the Memory tab's tidy-up,
 * picks its project and replaces the message box text. Nothing is sent
 * until the user presses Send. `onDraftUsed` is called once it is applied.
 *
 * A draft with a task shows it above the message box and links the session
 * to it. The first message names the task's key alone. The link lasts only
 * while this form shows that project and that draft, so no later session
 * gets it. When it goes, so does its first message, unless the user edited
 * that.
 */
export default function NewSession({
  agents,
  projects,
  groups = [],
  sessions = NO_SESSIONS,
  preferredProject,
  lastViewedProject = null,
  draft = null,
  onDraftUsed,
  onRecheck,
  onStarted,
}: {
  agents: AgentSetup[];
  projects: ProjectOption[];
  /** The project groups. The full project picker lists projects under them. */
  groups?: readonly SidebarGroup[];
  /** Every session, for the project picker's open-session badges. */
  sessions?: readonly SessionSummary[];
  /** The project the session list is filtered to, or null. */
  preferredProject: string | null;
  /** The project of the session last viewed, or null when not known. */
  lastViewedProject?: string | null;
  /** A first message written for the user, or null. */
  draft?: SessionDraft | null;
  onDraftUsed?: () => void;
  onRecheck: () => Promise<void>;
  /**
   * The session started. `sendError` says why its first message failed, if
   * it did. `formShown` is false when the user left this form while the
   * session started, so the caller must not pull them back to it.
   */
  onStarted: (sessionId: string, sendError: string | null, formShown: boolean) => void;
}) {
  /** The layers after the project's last pick. */
  const fallbacks = useSessionStartLayers();
  const startDefaults = resolveStart(fallbacks);
  /** The agent and plan picked in this chat. Null: the default. */
  const [picked, setPicked] = useState<{ agent: AgentId; plan: string | null } | null>(null);
  /** The agents the user left on in Settings > Coding agents. */
  const offered = agents.filter((a) => a.enabled);
  // A default agent that is turned off gives way to the first one that is on.
  const defaultAgent = enabledAgentFor(agents, startDefaults.agent) ?? startDefaults.agent;
  // A default plan belongs to the default agent, and a removed one gives way to the Default plan.
  const defaultPlan = knownPlan(agents, defaultAgent, defaultAgent === startDefaults.agent ? (startDefaults.plan ?? null) : null);
  const agent = picked?.agent ?? defaultAgent;
  const plan = picked ? picked.plan : defaultPlan;
  /** Keeps the shown agent and plan, so a late default cannot switch them. */
  const keepPick = () => setPicked({ agent, plan });
  const allOff = agents.length > 0 && offered.length === 0;
  const [project, setProject] = useState("");
  /** Unsent messages changed in this chat, by project. Missing: the saved one. */
  const [drafts, setDrafts] = useState<Record<string, Draft>>({});
  const dropZone = useRef<HTMLDivElement>(null);
  const tasksOn = usePlugin("tasks");
  const [task, setTask] = useState<StartingTask | null>(null);
  const [review, setReview] = useState<FolderTrust | null>(null);
  const [busy, setBusy] = useState(false);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** Each agent's models by plan, keyed by {@link modelsKey}, once read. Missing: still loading, or failed. */
  const [models, setModels] = useState<Record<string, ModelOption[]>>({});
  const listKey = modelsKey(agent, plan);
  /** Models and efforts picked in this chat, by project and agent. Missing: the saved choice. */
  const [choices, setChoices] = useState<Record<string, ModelChoice>>({});
  /** Modes picked in this chat, by project. Missing: the project's saved mode. */
  const [modes, setModes] = useState<Record<string, PermissionMode>>({});
  /** Where picked in this chat. Null: the default. */
  const [pickedWhere, setWhere] = useState<Where | null>(null);
  const workTypes = useWorkTypes();
  /** The work type picked in this chat. Null: the default. */
  const [pickedWorkType, setPickedWorkType] = useState<string | null>(null);
  // A picked type that was deleted since gives way to the default.
  const workType =
    workTypes.types.find((t) => t.id === pickedWorkType) ?? startingWorkType(workTypes.types, startDefaults.work_type);
  const defaultsSettled = useSessionDefaultsSettled();
  /** False while the default type is still being read, when a start would use General instead. */
  const workTypeReady =
    pickedWorkType !== null ||
    (defaultsSettled && (startDefaults.work_type === undefined || workTypes.loaded || workTypes.problem !== null));
  /** The work type's starting choices the user has since changed here. */
  const [presetsOff, setPresetsOff] = useState({ effort: false, where: false });
  // Named up front, so a chat that starts in a worktree has a branch.
  const [branch, setBranch] = useState(() => defaultWorktreeBranch());
  /** The worktree made for this chat, once made and given the agent config. */
  const [worktree, setWorktree] = useState<SessionWorktree | null>(null);
  /** A worktree checked out for this chat whose config is not copied yet, as a cancelled start leaves it. */
  const [checkedOut, setCheckedOut] = useState<CheckedOutWorktree | null>(null);
  /** The start-up steps of the last start, shown under the message box. Null before the first. */
  const [progress, setProgress] = useState<StartProgress | null>(null);
  /** The user pressed Cancel. Read between steps, so it stops before the next one. */
  const cancelled = useRef(false);
  /** What the agent's settings name for the project, by project and agent. */
  const [settingsDefaults, setSettingsDefaults] = useState<Record<string, ModelChoice>>({});
  /** What a worktree of each project can be made from, by project key, once read. */
  const [repositories, setRepositories] = useState<Record<string, SessionRepositories>>({});
  /** Why the repositories of a project could not be read, by project key. */
  const [repositoriesError, setRepositoriesError] = useState<Record<string, string>>({});
  /** The repositories picked for a session's worktrees, when the project folder is not one. */
  const [pickedRepositories, setPickedRepositories] = useState<string[]>([]);
  /** The folder of worktrees made for this chat, once made. */
  const [workSet, setWorkSet] = useState<SessionSet | null>(null);
  /** The branch name a new choice of repositories replaced, to tell the user. */
  const [replacedBranch, setReplacedBranch] = useState<string | null>(null);
  /** The folders of `workSet` the user must trust first, or null. */
  const [setFolders, setSetFolders] = useState<SetFolderTrust[] | null>(null);
  const [skillsOpen, setSkillsOpen] = useState(false);
  /** False once the user leaves the form, which unmounts it. A start can outlive it. */
  const shown = useRef(true);
  useEffect(() => {
    shown.current = true;
    return () => {
      shown.current = false;
    };
  }, []);

  useEffect(() => {
    if (preferredProject !== null) setProject(preferredProject);
  }, [preferredProject]);

  // Keyed on the draft id: a new draft applies once, even if its text repeats.
  const draftId = draft?.id ?? null;
  useEffect(() => {
    if (draft === null) return;
    dropTask();
    setProject(draft.project);
    forgetWorktree();
    // The text goes to the draft's project, whichever project is shown now.
    // Empty text picks the project and leaves its unsent message as it is.
    if (draft.taskLink !== undefined) takeTask(draft.project, draft.taskLink, draft.text);
    else if (draft.text !== "") updateDraft(draft.project, (current) => ({ ...current, text: draft.text }));
    onDraftUsed?.();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `draft` changes only with its id
  }, [draftId]);

  useEffect(() => {
    if (models[listKey] !== undefined) return;
    let current = true;
    listModels(agent, plan)
      .then((list) => {
        if (current) setModels((m) => ({ ...m, [listKey]: list }));
      })
      .catch((e: unknown) => {
        // The session can still start on the CLI's default model.
        console.warn(`[agent-sessions] could not list the ${agent} models`, e);
      });
    return () => {
      current = false;
    };
  }, [agent, plan, listKey, models]);

  const agentModels = models[listKey] ?? [];

  const favourites = useFavouriteProjects();
  // Kept from when the form opened, so starring a project in the picker does not switch to it.
  const [openingFavourites] = useState(favourites);
  // A filtered project without a folder is not in `projects`, so it falls back too.
  const chosenProject = projects.some((p) => p.key === project)
    ? project
    : startingProject(projects, lastViewedProject, openingFavourites);
  // Archived projects are not offered, but an open archived project stays
  // chosen, so the heading still names it.
  const pickable = useMemo(
    () => projects.filter((p) => p.archived !== true || p.key === chosenProject),
    [projects, chosenProject],
  );
  const activity = useMemo(() => projectActivity(pickable, sessions), [pickable, sessions]);
  const groupNames = useMemo(() => groupNamesByProject(groups), [groups]);
  /** The full project picker's starting search, or null while it is closed. */
  const [pickerQuery, setPickerQuery] = useState<string | null>(null);
  const openPicker = useCallback((query: string) => setPickerQuery(query), []);
  const setFavourite = (key: string, on: boolean) => saveFavourites(withFavourite(favourites, key, on));

  /** The unsent message of the project shown. */
  const unsent = drafts[chosenProject] ?? savedDraft(chosenProject);
  const text = unsent.text;
  const attachments: ComposerAttachment[] = unsent.files.map((path) => ({ path, name: fileName(path) }));
  const updateDraft = (key: string, change: (current: Draft) => Draft) =>
    setDrafts((all) => ({ ...all, [key]: change(all[key] ?? savedDraft(key)) }));
  const setText = (next: string) => updateDraft(chosenProject, (d) => ({ ...d, text: next }));

  useEffect(() => {
    for (const [key, changed] of Object.entries(drafts)) {
      // The link is not saved, so a first message the user did not edit is not either.
      if (key !== "") saveDraft(key, task?.project === key ? withoutTaskMessage(changed, task) : changed);
    }
  }, [drafts, task]);

  /** Start from the task `link` names, with a first message after `given`, or after the project's unsent text when that is empty. */
  const takeTask = (key: string, link: TaskLink, given: string) => {
    const current = drafts[key] ?? savedDraft(key);
    const before = given !== "" ? given : (task?.project === key ? withoutTaskMessage(current, task) : current).text;
    const text = appendToMessage(before, firstMessage(link.key));
    setTask({ project: key, link, before, text });
    updateDraft(key, (d) => ({ ...d, text }));
  };
  /** Forget the task, and its first message unless the user edited that. */
  const dropTask = () => {
    if (task === null) return;
    updateDraft(task.project, (d) => withoutTaskMessage(d, task));
    setTask(null);
  };
  // Another project, or the Tasks plugin turned off. `project` and not the
  // project shown, which is another one while the projects load.
  const taskIsStale = task !== null && (task.project !== project || !tasksOn);
  useEffect(() => {
    if (taskIsStale) dropTask();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- runs when the task goes stale, with the task of that render
  }, [taskIsStale]);
  const startingTask = task !== null && !taskIsStale && task.project === chosenProject ? task : null;

  // While the session starts, the box stays as the user left it.
  const moveBox = useMoveOffer({
    project: startingTask?.project ?? "",
    sessionId: null,
    link: startingTask?.link ?? null,
    trigger: "start",
    enabled: startingTask !== null,
    paused: busy || review !== null || setFolders !== null,
  });
  const startMove = useRef(moveBox.moveTask);

  /** Projects whose kept files were checked since this screen opened. */
  const checkedFiles = useRef(new Set<string>());
  useEffect(() => {
    if (chosenProject === "" || checkedFiles.current.has(chosenProject)) return;
    checkedFiles.current.add(chosenProject);
    const kept = savedDraft(chosenProject).files;
    if (kept.length === 0) return;
    void Promise.all(
      kept.map((path) =>
        checkAttachments([path]).then(
          () => null,
          (e: unknown) => {
            // Moved, deleted or no longer offered. Sending would refuse it.
            console.warn(`[agent-sessions] dropped a kept file that can no longer be attached: ${path}`, e);
            return path;
          },
        ),
      ),
    ).then((results) => {
      const gone = new Set(results.filter((p): p is string => p !== null));
      if (gone.size === 0) return;
      updateDraft(chosenProject, (d) => ({ ...d, files: d.files.filter((f) => !gone.has(f)) }));
    });
    // Runs once per project; updateDraft only reads state through its updater.
  }, [chosenProject]);
  // A default of New worktree cannot work in a folder with no git
  // repository, so such a project starts in its folder. A worktree the
  // user picked here stays, with the warning that says why it cannot start.
  const known = repositories[chosenProject];
  const hasNoRepository = known !== undefined && !known.projectIsRepository && known.repositories.length === 0;
  const presetWorktree = presetsOff.where ? null : workType.worktree;
  const presetWhere: Where | null =
    presetWorktree === null || (presetWorktree && hasNoRepository) ? null : presetWorktree ? "worktree" : "project";
  const where: Where = presetWhere ?? pickedWhere ?? (startDefaults.worktree && !hasNoRepository ? "worktree" : "project");
  // Each project keeps its own model and per-model efforts for each agent.
  const choiceKey = JSON.stringify([chosenProject, agent]);
  // Each plan reads its own user settings, so its defaults are kept apart.
  const defaultsKey = JSON.stringify([chosenProject, agent, plan]);
  // The model a session with no model chosen runs, so its efforts can be offered then.
  const cliDefaultModel = cliDefaultChoice(
    agentModels,
    settingsDefaults[defaultsKey] ?? NO_CHOICE,
    lastDefaultModel(chosenProject, agent),
    null,
  ).model;
  const ownChoice = fitChoice(
    choices[choiceKey] ?? startingChoice(chosenProject, agent, agentModels, fallbacks, cliDefaultModel),
    agentModels,
    cliDefaultModel,
  );
  // The work type's effort shows over the user's own without being saved as
  // their last pick, so a type that sets none brings theirs back.
  const presetEffort =
    !presetsOff.effort &&
    workType.effort !== null &&
    effortsFor(agentModels, ownChoice.model, cliDefaultModel).includes(workType.effort)
      ? workType.effort
      : null;
  const choice = presetEffort === null ? ownChoice : { ...ownChoice, effort: presetEffort };
  const pickWorkType = (next: string) => {
    if (next === EDIT_WORK_TYPES) {
      openSettingsPage("work-types");
      return;
    }
    setPickedWorkType(next);
    setPresetsOff({ effort: false, where: false });
    if (branch === "") setBranch(defaultWorktreeBranch());
  };
  const presetNote = workTypeNote(workType.name, presetEffort, presetWhere);
  const choose = (next: ModelChoice, isDefault = false) => {
    // The user picked an effort, not only a model, so the work type's gives way.
    if (isDefault || next.model === choice.model) setPresetsOff((off) => ({ ...off, effort: true }));
    // A new model starts at the effort it last used in this project.
    const picked =
      next.model === choice.model
        ? next
        : choiceForModel(chosenProject, agent, next.model, agentModels, fallbacks, cliDefaultModel);
    const fitted = fitChoice(picked, agentModels, cliDefaultModel);
    setChoices((c) => ({ ...c, [choiceKey]: fitted }));
    // The pick belongs to this agent, so a late default must not switch it.
    keepPick();
    saveModel(chosenProject, agent, fitted.model);
    saveEffort(chosenProject, agent, fitted.model, fitted.effort);
  };

  useEffect(() => {
    if (chosenProject === "" || settingsDefaults[defaultsKey] !== undefined) return;
    let current = true;
    settingsDefaultChoice(chosenProject, agent, plan)
      .then((found) => {
        if (current) setSettingsDefaults((d) => ({ ...d, [defaultsKey]: found }));
      })
      .catch((e: unknown) => {
        // The footer then says "Default", which is still true.
        console.warn(`[agent-sessions] could not read the ${agent} settings`, e);
      });
    return () => {
      current = false;
    };
  }, [chosenProject, agent, plan, defaultsKey, settingsDefaults]);
  const cliDefault = cliDefaultChoice(
    agentModels,
    settingsDefaults[defaultsKey] ?? NO_CHOICE,
    lastDefaultModel(chosenProject, agent),
    choice.model,
  );

  // A mode the agent does not offer, such as Ask for Cursor, starts in the agent's own default.
  const mode = modeFor(agent, modes[chosenProject] ?? savedMode(chosenProject, fallbacks));
  const pickMode = (next: PermissionMode) => {
    setModes((m) => ({ ...m, [chosenProject]: next }));
    keepPick();
    saveMode(chosenProject, next);
  };
  const setup = setupFor(agents, agent, plan);
  const inWorktree = where === "worktree";

  useEffect(() => {
    if (!inWorktree || chosenProject === "" || repositories[chosenProject] !== undefined) return;
    let current = true;
    worktreeRepositories(chosenProject)
      .then((found) => {
        if (current) setRepositories((r) => ({ ...r, [chosenProject]: found }));
      })
      .catch((e: unknown) => {
        if (current) setRepositoriesError((r) => ({ ...r, [chosenProject]: String(e) }));
      });
    return () => {
      current = false;
    };
  }, [inWorktree, chosenProject, repositories]);

  const projectRepositories = repositories[chosenProject];
  /** The repositories to pick from, when the project folder is not one. Null otherwise or until read. */
  const repositoryChoices =
    projectRepositories && !projectRepositories.projectIsRepository ? projectRepositories.repositories : null;
  const stillThere = repositoryChoices?.filter((name) => pickedRepositories.includes(name)) ?? [];
  const chosenRepositories = stillThere.length > 0 ? stillThere : (repositoryChoices?.slice(0, 1) ?? []);
  const worktreeReady =
    projectRepositories !== undefined && (projectRepositories.projectIsRepository || chosenRepositories.length > 0);
  const reviewing = review !== null || setFolders !== null;
  const canSend =
    !reviewing &&
    chosenProject !== "" &&
    setup !== undefined &&
    setup.enabled &&
    canStartWith(setup) &&
    workTypeReady &&
    (!inWorktree || (branch.trim() !== "" && worktreeReady));
  /** Why the start steps' retry cannot start now, as its tooltip, or null when it can. */
  const retryBlocked = busy
    ? "The session is still starting."
    : text.trim() === "" && attachments.length === 0
      ? "Write a message to start the session."
      : canSend
        ? null
        : "Check the project, agent and branch above, then try again.";

  const chooseWhere = (next: Where) => {
    setPresetsOff((off) => ({ ...off, where: true }));
    setWhere(next);
    if (next === "worktree" && branch === "") setBranch(defaultWorktreeBranch());
  };
  const chooseProject = (next: string) => {
    setReplacedBranch(null);
    const target = drafts[next] ?? savedDraft(next);
    // A task belongs to one project, so its link and first message do not move along.
    const own = task?.project === chosenProject ? withoutTaskMessage(unsent, task) : unsent;
    if (next !== chosenProject) dropTask();
    if (next !== chosenProject && isEmpty(target) && !isEmpty(own)) {
      // The message was started in the wrong project, so it moves along.
      setDrafts((all) => ({ ...all, [next]: own, [chosenProject]: EMPTY_DRAFT }));
    }
    setProject(next);
    // A worktree belongs to one project.
    forgetWorktree();
  };
  const chooseBranch = (next: string) => {
    setReplacedBranch(null);
    setBranch(next);
    forgetWorktree();
  };
  const chooseRepositories = (next: string[]) => {
    setPickedRepositories(next);
    // The folder already made holds this branch in the earlier choice.
    if (workSet) {
      setReplacedBranch(branch);
      setBranch(defaultWorktreeBranch());
    }
    forgetWorktree();
  };
  /** Drop the kept worktree, and the steps that made it. */
  const forgetWorktree = () => {
    setWorktree(null);
    setCheckedOut(null);
    setWorkSet(null);
    setSetFolders(null);
    setProgress(null);
  };

  /** Apply `change` to the shown steps, at the current time. */
  const update = (change: (p: StartProgress, now: number) => StartProgress) =>
    setProgress((p) => (p === null ? p : change(p, Date.now())));

  const run = async (action: () => Promise<void>) => {
    setError(null);
    setBusy(true);
    try {
      await action();
    } catch (e: unknown) {
      // A stopped start already shows why, on its steps.
      if (!(e instanceof StartStopped)) setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  /** Run step `id`, timed. A failure is shown on the step and stops the start. */
  const step = async <T,>(id: StartStepId, action: () => Promise<T>): Promise<T> => {
    update((p, now) => beginStep(p, id, now));
    try {
      return await action();
    } catch (e: unknown) {
      update((p, now) => failStep(p, id, now, String(e)));
      throw new StartStopped(`${id} failed`);
    }
  };

  /** Stop here when the user pressed Cancel during the step that just ended. */
  const stopIfCancelled = () => {
    if (!cancelled.current) return;
    update(cancelRemaining);
    throw new StartStopped("cancelled");
  };

  /** Stop after the running step, keeping the worktree and the message. */
  const cancel = () => {
    cancelled.current = true;
    update(requestCancel);
  };

  /** Start the session, in `wt` or `set` when given, then send `message`. */
  const startAndSend = async (wt: SessionWorktree | null, message: string, set: SessionSet | null = null) => {
    const files = attachments.map((a) => a.path);
    const id = await step("start", () =>
      startSession(chosenProject, agent, choice, mode, wt && { folder: wt.folder, branch: wt.branch, startBranch: wt.startBranch ?? null }, plan, { taskLink: startingTask?.link, moveTask: startMove.current }, workType.id, set),
    );
    update((p, now) => finishStep(p, "start", now));
    const problems: string[] = [];
    if (wt && wt.warnings.length > 0) {
      problems.push(`The worktree was created, but: ${wt.warnings.join(" ")}`);
    }
    if (set && set.warnings.length > 0) {
      problems.push(`The session's folder was created, but: ${set.warnings.join(" ")}`);
    }
    update((p, now) => beginStep(p, "send", now));
    try {
      if ((await sendPrompt(id, message, files)) === "pending") problems.push(PROMPT_PENDING_NOTICE);
      update((p, now) => finishStep(p, "send", now));
    } catch (e: unknown) {
      // The session runs, so the chat opens and says what went wrong.
      problems.push(`The session started, but the message was not sent: ${String(e)}`);
      update((p, now) => failStep(p, "send", now, String(e)));
    }
    // Forget the stored message now. onStarted swaps this screen for the
    // chat, which can unmount it before the effect that saves drafts runs.
    saveDraft(chosenProject, EMPTY_DRAFT);
    updateDraft(chosenProject, () => EMPTY_DRAFT);
    setTask((current) => (current === startingTask ? null : current));
    forgetWorktree();
    onStarted(id, problems.length > 0 ? problems.join("\n") : null, shown.current);
  };

  /**
   * The worktree steps: check out a new worktree, or reuse the one kept
   * from an earlier try, then copy the agent config into it. `fresh` is
   * true when the config was copied now, so its trust was read after it.
   */
  const prepareWorktree = async (): Promise<{ wt: SessionWorktree; fresh: boolean }> => {
    if (worktree) {
      const reused = { folder: worktree.folder, branch: worktree.branch };
      update((p) => ({ ...skipStep(skipStep(p, "checkout", "reused"), "config", "reused"), worktree: reused }));
      return { wt: worktree, fresh: false };
    }
    let made = checkedOut;
    if (made) {
      update((p) => skipStep(p, "checkout", "reused"));
    } else {
      const out = await step("checkout", () => checkOutWorktree(chosenProject, branch, null));
      setCheckedOut(out);
      update((p, now) => finishStep(p, "checkout", now, null, out.warnings));
      made = out;
    }
    const { folder, branch: madeBranch, warnings: checkoutWarnings } = made;
    update((p) => ({ ...p, worktree: { folder, branch: madeBranch } }));
    stopIfCancelled();
    const finished = await step("config", () => finishWorktree(chosenProject, folder, agent));
    update((p, now) => ({
      ...finishStep(p, "config", now, null, finished.warnings),
      worktree: { folder: finished.folder, branch: finished.branch },
    }));
    // The chat's notice lists every warning, the checkout's included.
    const wt = { ...finished, warnings: [...checkoutWarnings, ...finished.warnings] };
    setWorktree(wt);
    setCheckedOut(null);
    return { wt, fresh: true };
  };

  /** The steps for a session over the chosen repositories: make its folder, or reuse the one kept, and read its trust. */
  const prepareSet = async (names: string[]): Promise<{ set: SessionSet; untrusted: SetFolderTrust[] }> => {
    let set = workSet;
    if (set) {
      const { folder, branch: madeBranch } = set;
      update((p) => ({ ...skipStep(skipStep(p, "checkout", "reused"), "config", "reused"), worktree: { folder, branch: madeBranch } }));
    } else {
      const made = await step("checkout", () => createSessionSet(chosenProject, branch, names, agent));
      setWorkSet(made);
      update((p, now) => ({
        ...skipStep(finishStep(p, "checkout", now, countOf(made.repositories.length, "repository", "repositories"), made.warnings), "config", "included"),
        worktree: { folder: made.folder, branch: made.branch },
      }));
      set = made;
    }
    stopIfCancelled();
    const { folder, repositories: inSet, trust } = set;
    // A folder kept from an earlier try is checked again.
    const now = await step("trust", async () =>
      workSet ? sessionSetTrust(chosenProject, folder, inSet.map((r) => r.name), agent) : trust,
    );
    return { set, untrusted: untrustedFolders(now) };
  };

  /** Send `message`, the text typed so far unless given, showing each start-up step. */
  const send = (message: string = text.trim()) => {
    cancelled.current = false;
    // The box as the user pressed Start, whatever is read while the steps run.
    startMove.current = moveBox.moveTask;
    setProgress(newStartProgress(Date.now()));
    return run(async () => {
      const files = attachments.map((a) => a.path);
      if (files.length === 0) {
        update((p) => skipStep(p, "files", "none"));
      } else {
        // A bad file must not start an empty session.
        await step("files", () => checkAttachments(files));
        update((p, now) => finishStep(p, "files", now, countOf(files.length, "file", "files")));
      }
      stopIfCancelled();
      if (inWorktree && repositoryChoices !== null) {
        const { set, untrusted } = await prepareSet(chosenRepositories);
        if (untrusted.length === 0) {
          update((p, now) => finishStep(p, "trust", now, "trusted"));
        } else if (cancelled.current) {
          update((p, now) => finishStep(p, "trust", now, "not trusted"));
        }
        stopIfCancelled();
        if (untrusted.length > 0) {
          update((p, now) => waitOnStep(p, "trust", now));
          setSetFolders(untrusted);
          return;
        }
        await startAndSend(null, message, set);
        return;
      }
      let wt: SessionWorktree | null = null;
      let trust: FolderTrust;
      if (inWorktree) {
        const { wt: prepared, fresh } = await prepareWorktree();
        stopIfCancelled();
        // A worktree kept from an earlier try is checked again: its trust
        // from when it was made may be out of date.
        trust = await step("trust", async () =>
          fresh ? prepared.trust : worktreeTrust(chosenProject, prepared.folder, agent),
        );
        wt = { ...prepared, trust };
        setWorktree(wt);
      } else {
        update((p) => skipStep(skipStep(p, "checkout", "no worktree"), "config", "no worktree"));
        trust = await step("trust", () => folderTrust(chosenProject, agent));
      }
      // The trust step finishes before a cancel takes effect, as the others do.
      if (trust.trusted) {
        update((p, now) => finishStep(p, "trust", now, "trusted"));
      } else if (cancelled.current) {
        update((p, now) => finishStep(p, "trust", now, "not trusted"));
      }
      stopIfCancelled();
      if (!trust.trusted) {
        update((p, now) => waitOnStep(p, "trust", now));
        setReview(trust);
        return;
      }
      await startAndSend(wt, message);
    });
  };

  /** The trust of the folder the session would start in, read now. */
  const currentTrust = () =>
    inWorktree && worktree ? worktreeTrust(chosenProject, worktree.folder, agent) : folderTrust(chosenProject, agent);

  /**
   * After a failed trust, show the folder as it is now when anything the
   * review showed changed since: agent settings, git, or the project folder.
   * Without this the review keeps the old fingerprints, and every later try
   * fails the same way.
   */
  const showChangedSettings = async (shown: FolderTrust) => {
    let now: FolderTrust;
    try {
      now = await currentTrust();
    } catch (e: unknown) {
      // The trust error is shown either way. The review stays as it was.
      console.warn("[agent-sessions] could not read the folder's settings again", e);
      return;
    }
    if (reviewFingerprint(now) === reviewFingerprint(shown)) return;
    setReview(now);
    if (inWorktree && worktree) setWorktree({ ...worktree, trust: now });
  };

  const trustAndStart = (trust: FolderTrust) =>
    run(async () => {
      try {
        // Read again after a refusal, it may have been trusted elsewhere since.
        if (!trust.trusted) {
          if (inWorktree && worktree) await trustWorktree(chosenProject, worktree.folder, trust);
          else await trustFolder(chosenProject, trust);
        }
      } catch (e: unknown) {
        await showChangedSettings(trust);
        throw e;
      }
      setReview(null);
      update((p, now) => finishStep(resumeStart(p), "trust", now, "trusted"));
      // The message box holds the message, a skill's included.
      await startAndSend(inWorktree ? worktree : null, text.trim());
    });

  /** Trust the folders shown, then start in `set`. After a refusal, show them as they are now. */
  const trustSetAndStart = (set: SessionSet, folders: SetFolderTrust[]) =>
    run(async () => {
      try {
        if (folders.length > 0) await trustSessionSet(chosenProject, set.folder, folders);
      } catch (e: unknown) {
        try {
          setSetFolders(untrustedFolders(await sessionSetTrust(chosenProject, set.folder, set.repositories.map((r) => r.name), agent)));
        } catch (read: unknown) {
          // The trust error is shown either way. The review stays as it was.
          console.warn("[agent-sessions] could not read the folders' settings again", read);
        }
        throw e;
      }
      setSetFolders(null);
      update((p, now) => finishStep(resumeStart(p), "trust", now, "trusted"));
      await startAndSend(null, text.trim(), set);
    });

  /** The user closed the trust review: the start stops, as if cancelled. */
  const cancelReview = () => {
    setReview(null);
    setSetFolders(null);
    update(cancelRemaining);
  };

  const recheck = async () => {
    setChecking(true);
    await onRecheck();
    setChecking(false);
  };

  const locked = reviewing || busy;
  const dictation = useDictation({ value: text, onChange: setText, enabled: !locked });
  // Files belong to a project's draft. Until the projects load there is none,
  // and files attached then would be lost once one is chosen.
  const canAttach = !locked && chosenProject !== "";
  const attach = (paths: string[]) =>
    updateDraft(chosenProject, (d) => ({
      ...d,
      files: addAttachments(
        d.files.map((path) => ({ path, name: fileName(path) })),
        paths,
      ).map((a) => a.path),
    }));
  const dragOver = useFileDrop(dropZone, attach, canAttach);

  const runSkill = (message: string) => {
    setSkillsOpen(false);
    // The message box shows what was sent, and keeps it if the folder must
    // be trusted first.
    setText(message);
    void send(message);
  };
  const projectName = projects.find((p) => p.key === chosenProject)?.name ?? chosenProject;
  /** The worktree kept for this chat, with or without its config. */
  const kept = worktree ?? checkedOut ?? workSet;

  return (
    <div ref={dropZone} className="relative flex-1 flex flex-col min-w-0 min-h-0">
      <DropOverlay active={dragOver} />
      <div className="flex-1 flex flex-col overflow-y-auto custom-scrollbar px-6 py-8">
        {/* my-auto centres the content, and lets it scroll when a trust review makes it tall. */}
        <div className="w-full max-w-[760px] mx-auto my-auto space-y-4">
          <h1 className="flex flex-wrap items-center justify-center gap-x-1.5 px-2 pb-4 text-center text-[28px] leading-tight font-semibold tracking-tight text-text-base ui2:text-[26px]">
            {projects.length === 0 ? (
              "Add a project with a folder to start a session"
            ) : (
              <>
                <span>What should we build in</span>
                <span className="flex min-w-0 items-center">
                  <ProjectSelect
                    value={chosenProject}
                    projects={pickable}
                    favourites={favourites}
                    activity={activity}
                    groupNames={groupNames}
                    onChange={chooseProject}
                    onOpenPicker={openPicker}
                    pickerOpen={pickerQuery !== null}
                    disabled={locked}
                  />
                  <span>?</span>
                </span>
              </>
            )}
          </h1>

          {allOff ? (
            <Problem tone="warning">
              Every coding agent is turned off.{" "}
              <SettingsLink />
            </Problem>
          ) : (
            setup?.message && <SetupNotice setup={setup} checking={checking} onRecheck={() => void recheck()} />
          )}

          {error && <Problem tone="danger">{error}</Problem>}

          <div>
            {startingTask && <DraftTask projectKey={startingTask.project} link={startingTask.link} disabled={locked} box={moveBox} onRemove={dropTask} />}
            <Composer
              value={text}
              onChange={setText}
              onSubmit={() => void send()}
              // Locked while the steps run or the folder is reviewed: the message sent is the one shown.
              disabled={locked}
              placeholder="Describe a task or ask a question"
              canSend={canSend && !busy}
              // The steps below show progress, so Send shows no spinner.
              busy={busy && progress === null}
              attachments={attachments}
              onAttach={canAttach ? attach : undefined}
              onRemoveAttachment={
                locked
                  ? undefined
                  : (path) => updateDraft(chosenProject, (d) => ({ ...d, files: d.files.filter((f) => f !== path) }))
              }
              onSkills={locked || chosenProject === "" ? undefined : () => setSkillsOpen(true)}
              onDictate={!locked && dictation.available ? dictation.toggle : undefined}
              dictating={dictation.listening}
              dictationNotice={dictation.notice}
              onDismissDictationNotice={dictation.dismissNotice}
              right={
                <ModelPicker
                  agents={agentChoices(agents)}
                  agent={agent}
                  plan={plan}
                  onAgentChange={(next, nextPlan) => setPicked({ agent: next, plan: nextPlan })}
                  models={agentModels}
                  value={choice}
                  onChange={choose}
                  disabled={locked}
                  reportedModel={cliDefault.model}
                  defaultEffort={cliDefault.effort}
                  defaults="resolved"
                />
              }
            />

            <div className="flex items-center gap-2 min-w-0 px-2 pt-2 text-[12px] text-text-muted ui2:text-text-subtle">
              <div className="flex items-center gap-1 min-w-0">
                <FooterSelect
                  label="Work type"
                  prefix="Work type"
                  icon={<Briefcase size={13} className="shrink-0" />}
                  value={workType.id}
                  options={[
                    ...workTypes.types.map((t) => ({ value: t.id, label: t.name, help: t.summary })),
                    { value: EDIT_WORK_TYPES, label: "Edit work types…" },
                  ]}
                  onChange={pickWorkType}
                  disabled={locked}
                  overPage
                />
                <FooterSelect
                  label="Where"
                  icon={
                    inWorktree ? (
                      <FolderGit2 size={13} className="shrink-0" />
                    ) : (
                      <Folder size={13} className="shrink-0" />
                    )
                  }
                  value={where}
                  options={WHERE_OPTIONS}
                  onChange={chooseWhere}
                  disabled={locked}
                  className="shrink-0"
                />
                {inWorktree && repositoryChoices !== null && chosenRepositories.length > 0 && (
                  <RepositoryPicker
                    available={repositoryChoices}
                    chosen={chosenRepositories}
                    onChange={chooseRepositories}
                    disabled={locked}
                    className="shrink-0"
                  />
                )}
                {inWorktree && (
                  <label
                    title={kept ? `Created at ${kept.folder}` : "The new branch the worktree is made on"}
                    className="flex items-center gap-1.5 min-w-0 px-1.5 py-1 rounded-md hover:bg-surface-hover focus-within:bg-surface-hover"
                  >
                    <GitBranch size={13} className="shrink-0" />
                    <input
                      value={branch}
                      onChange={(e) => chooseBranch(e.target.value)}
                      disabled={locked}
                      autoCapitalize="none"
                      autoCorrect="off"
                      spellCheck={false}
                      aria-label="New branch"
                      size={Math.max(branch.length, 12)}
                      className="min-w-0 bg-transparent font-mono text-[12px] text-text-base outline-none disabled:opacity-60"
                    />
                    {kept && <span className="shrink-0 text-[11px]">Created</span>}
                  </label>
                )}
              </div>
              <div className="ml-auto flex items-center min-w-0">
                <ModeSelect value={mode} onChange={pickMode} disabled={locked} agent={agent} />
              </div>
            </div>
            {presetNote && (
              <p role="status" className="mt-2 px-2 text-[12px] text-text-muted ui2:text-text-subtle">
                {presetNote}
              </p>
            )}
            {workTypes.problem && <Problem tone="warning">{workTypes.problem}</Problem>}
          </div>

          {progress && (
            <StartSteps
              progress={progress}
              folder={inWorktree ? null : (projects.find((p) => p.key === chosenProject)?.directory ?? null)}
              onRetry={() => void send()}
              retryBlocked={retryBlocked}
              onCancel={cancel}
            />
          )}

          {review && (
            <TrustReview
              trust={review}
              busy={busy}
              onTrust={() => void trustAndStart(review)}
              onCancel={cancelReview}
            />
          )}

          {inWorktree && replacedBranch !== null && (
            <p role="status" className="text-[12px] text-text-muted">
              The branch name changed. {replacedBranch} is already used by the worktrees made for your earlier choice of repositories.
            </p>
          )}
          {setFolders && workSet && (
            <SetTrustReview
              folders={setFolders}
              busy={busy}
              onTrust={() => void trustSetAndStart(workSet, setFolders)}
              onCancel={cancelReview}
            />
          )}

          {modeNoteFor(agent) && <p className="mt-2 text-[12px] text-text-muted">{modeNoteFor(agent)}</p>}

          {inWorktree && repositoriesError[chosenProject] && (
            <Problem tone="danger">
              Could not check the project folder for git repositories: {repositoriesError[chosenProject]}
            </Problem>
          )}

          {inWorktree && repositoryChoices !== null && repositoryChoices.length === 0 && (
            <Problem tone="warning">
              This project folder is not a git repository and has none inside it, so a session cannot run in a
              worktree. Choose Project folder instead.
            </Problem>
          )}
        </div>
      </div>
      {pickerQuery !== null && (
        <ProjectPickerModal
          projects={pickable}
          favourites={favourites}
          activity={activity}
          groups={groups}
          groupNames={groupNames}
          chosen={chosenProject}
          initialQuery={pickerQuery}
          onChoose={(key) => {
            if (key !== chosenProject) chooseProject(key);
          }}
          onFavourite={setFavourite}
          onClose={() => setPickerQuery(null)}
        />
      )}
      {skillsOpen && (
        <SkillsModal
          project={chosenProject}
          projectName={projectName}
          agent={agent}
          args={text}
          onArgsChange={setText}
          canRun={canSend && !busy}
          blockedReason={startBlockedReason(setup, workTypeReady, inWorktree)}
          workType={{ value: workType.id, types: workTypes.types, onChange: pickWorkType }}
          onRun={runSkill}
          onClose={() => setSkillsOpen(false)}
        />
      )}
    </div>
  );
}

/** Thrown to end a start whose steps already show why it stopped. */
class StartStopped extends Error {}

const PROBLEM_TONE_CLASS: Record<"danger" | "warning", string> = {
  danger: "border-danger/30 bg-danger/10 text-danger",
  warning: "border-warning/40 bg-warning/10 text-warning",
};

/** A boxed error or warning line for the new session screen. */
function Problem({ tone, children }: { tone: "danger" | "warning"; children: ReactNode }) {
  return (
    <div className={`flex items-start gap-2 rounded-md border px-3 py-2 text-[12px] ${PROBLEM_TONE_CLASS[tone]}`}>
      <AlertCircle size={14} className="mt-0.5 shrink-0" />
      <span className="break-words">{children}</span>
    </div>
  );
}

/** The key of `agent`'s model list on `plan`. Codex lists depend on the account. */
function modelsKey(agent: AgentId, plan: string | null): string {
  return `${agent}:${plan ?? ""}`;
}

/** True when `draft` has no text and no files. */
function isEmpty(draft: Draft): boolean {
  return draft.text === "" && draft.files.length === 0;
}

/** Why a new session cannot start now, for a Run button that is off. */
function startBlockedReason(setup: AgentSetup | undefined, workTypeReady: boolean, inWorktree: boolean): string {
  if (setup !== undefined && !setup.enabled) return "This agent is turned off in Settings > Coding agents.";
  if (setup === undefined || !canStartWith(setup)) return "The agent cannot start. Fix its setup first.";
  if (!workTypeReady) return "Your default work type is still loading.";
  if (inWorktree) return "Name the new branch and pick a repository first.";
  return "A session cannot start yet.";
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
        <SettingsLink />
      </div>
    </div>
  );
}

/** Says which starting choices the work type made, or null when it made none. */
function workTypeNote(name: string, effort: string | null, where: Where | null): string | null {
  const set = [
    ...(effort === null ? [] : [`effort to ${effortLabel(effort)}`]),
    ...(where === null ? [] : [`the folder to ${WHERE_OPTIONS.find((o) => o.value === where)!.label}`]),
  ];
  if (set.length === 0) return null;
  return `${name} set ${set.join(" and ")}. You can change ${set.length > 1 ? "either" : "it"}.`;
}

/** A link to Settings > Coding agents, where each agent's sign-in, version and location are fixed. */
function SettingsLink() {
  return (
    <button
      type="button"
      onClick={() => openSettingsPage("coding-agents")}
      className="text-brand hover:underline"
    >
      Open Coding agents settings
    </button>
  );
}
