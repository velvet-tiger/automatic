import { invoke } from "@tauri-apps/api/core";
import { parseFrontmatter } from "../../../lib/frontmatter";
import type { AgentId } from "../../../lib/agentSessions";

/** A skill the session's project has, as the Skills list shows it. */
export interface SessionSkill {
  /** Machine name. The agent runs the skill by this name. */
  name: string;
  /** One-line summary from the skill's frontmatter, when it has one. */
  description: string | null;
  /**
   * The project names it, but no skill folder has it. Sync skips it, so the
   * agent may not have it and it must not be run by name.
   */
  missing: boolean;
}

/** The parts of `read_project` the Skills list reads. */
interface ProjectSkillFields {
  skills: string[];
  customSkills: { name: string; content: string }[];
}

/** The parts of a `get_skills` entry the Skills list reads. */
interface LibrarySkill {
  name: string;
  description: string | null;
}

/**
 * Whether `name` can be sent as a skill name. Whitespace or a control
 * character would split the message, so part of the name would reach the
 * agent as input.
 */
export function isRunnableSkillName(name: string): boolean {
  // eslint-disable-next-line no-control-regex
  return name !== "" && !/[\s\u0000-\u001f\u007f]/.test(name);
}

/**
 * The message that runs `skill` in a session. Claude Code runs a skill
 * from `/name`, and Codex from a `$name` mention. `args` is the text the
 * user typed, sent after the name as the skill's input. Throws on a name
 * `isRunnableSkillName` refuses.
 */
export function skillInvocation(agent: AgentId, skill: string, args: string): string {
  if (!isRunnableSkillName(skill)) throw new Error(`"${skill}" is not a skill name that can be run.`);
  const prefix = agent === "codex" ? "$" : "/";
  const input = args.trim();
  return input === "" ? `${prefix}${skill}` : `${prefix}${skill} ${input}`;
}

/**
 * Read the skill fields of `read_project`'s JSON. Throws on JSON that is
 * not a project, so the list shows an error rather than no skills.
 */
export function parseProjectSkillFields(raw: string): ProjectSkillFields {
  const value: unknown = JSON.parse(raw);
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error("The project file is not a JSON object.");
  }
  const record = value as Record<string, unknown>;
  const skills = record.skills ?? [];
  if (!Array.isArray(skills) || !skills.every((s): s is string => typeof s === "string")) {
    throw new Error("The project's skills are not a list of names.");
  }
  const custom = record.custom_skills ?? [];
  if (!Array.isArray(custom)) throw new Error("The project's custom skills are not a list.");
  const customSkills = custom.map((entry: unknown) => {
    if (typeof entry !== "object" || entry === null) throw new Error("A custom skill is not an object.");
    const { name, content } = entry as Record<string, unknown>;
    if (typeof name !== "string" || typeof content !== "string") {
      throw new Error("A custom skill has no name or content.");
    }
    return { name, content };
  });
  return { skills, customSkills };
}

/** The project's skills that are neither custom nor in the `get_skills` list. */
export function unlistedSkills(project: ProjectSkillFields, library: LibrarySkill[]): string[] {
  const known = new Set([...library.map((s) => s.name), ...project.customSkills.map((s) => s.name)]);
  return project.skills.filter((name) => !known.has(name));
}

/**
 * Which of `names` Automatic cannot read. `get_skills` leaves out some skills
 * sync can still read: one beside a `skill.json` that does not list it, or
 * one whose name differs only in letter case on macOS. So each name is read,
 * by the rule the project's problems check uses: no text means no skill.
 */
async function missingSkills(names: string[]): Promise<Set<string>> {
  const texts = await Promise.all(
    names.map((name) =>
      invoke<string>("read_skill", { name }).catch((e: unknown) => {
        console.warn(`Could not read the skill '${name}':`, e);
        return "";
      }),
    ),
  );
  return new Set(names.filter((_, i) => !texts[i]));
}

/**
 * The project's skills, sorted by name, each with its description. Library
 * skills take theirs from `library`. Custom skills take theirs from their
 * own frontmatter, and win over a library skill of the same name, as sync
 * writes them last. The names in `missing` are marked as missing. Names
 * `isRunnableSkillName` refuses are left out.
 */
export function sessionSkillList(
  project: ProjectSkillFields,
  library: LibrarySkill[],
  missing: ReadonlySet<string>,
): SessionSkill[] {
  const descriptions = new Map(library.map((s) => [s.name, s.description]));
  const byName = new Map<string, SessionSkill>();
  for (const name of project.skills) {
    byName.set(name, { name, description: descriptions.get(name) ?? null, missing: missing.has(name) });
  }
  for (const custom of project.customSkills) {
    const description = parseFrontmatter(custom.content).meta.description?.trim();
    byName.set(custom.name, { name: custom.name, description: description || null, missing: false });
  }
  return [...byName.values()]
    .filter((s) => isRunnableSkillName(s.name))
    .sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: "base" }));
}

/** Which tab of the Skills list a skill is in. */
export type SkillScope = "project" | "library";

/** The two lists the Skills list shows. */
export interface SessionSkillLists {
  /** Skills synced into the project. The agent runs these by name. */
  project: SessionSkill[];
  /** Skills Automatic knows that the project does not have. */
  library: SessionSkill[];
}

/**
 * The library skills `project` does not have, sorted by name. Names
 * `isRunnableSkillName` refuses are left out, as on the project tab.
 */
export function librarySkillList(project: SessionSkill[], library: LibrarySkill[]): SessionSkill[] {
  const inProject = new Set(project.map((s) => s.name));
  return library
    .filter((s) => !inProject.has(s.name) && isRunnableSkillName(s.name))
    .map((s) => ({ name: s.name, description: s.description, missing: false }))
    .sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: "base" }));
}

/**
 * Load the skills of `project`, a project's local key or name, and the
 * library skills it lacks. A null `project` has no skills of its own, so the
 * whole library is listed. Rejects when the project or the skill library
 * cannot be read.
 */
export async function loadSessionSkills(project: string | null): Promise<SessionSkillLists> {
  const [raw, entries] = await Promise.all([
    project === null ? null : invoke<string>("read_project", { name: project }),
    invoke<{ name: string; description?: string | null }[]>("get_skills"),
  ]);
  const library = entries.map((s) => ({ name: s.name, description: s.description ?? null }));
  const fields = raw === null ? { skills: [], customSkills: [] } : parseProjectSkillFields(raw);
  const missing = await missingSkills(unlistedSkills(fields, library));
  const projectList = sessionSkillList(fields, library, missing);
  return { project: projectList, library: librarySkillList(projectList, library) };
}

/** A library skill's text and folder, from `get_skill_run_brief`. */
export interface SkillRunBrief {
  name: string;
  content: string;
  /** Absolute path of the skill's folder. */
  dir: string;
  /** Set when the security scan blocks the skill. */
  blockedReason: string | null;
}

/** Read `get_skill_run_brief`'s reply. Throws on a reply of another shape. */
export function parseSkillRunBrief(value: unknown): SkillRunBrief {
  if (typeof value !== "object" || value === null) throw new Error("The skill reply is not an object.");
  const { name, content, dir, blocked_reason } = value as Record<string, unknown>;
  if (typeof name !== "string" || typeof content !== "string" || typeof dir !== "string") {
    throw new Error("The skill reply has no name, text or folder.");
  }
  if (blocked_reason !== null && blocked_reason !== undefined && typeof blocked_reason !== "string") {
    throw new Error("The skill reply has a scan result that is not text.");
  }
  return { name, content, dir, blockedReason: blocked_reason ?? null };
}

/**
 * The message that runs a library skill the project does not have. The
 * skill's text goes in the message, without its frontmatter. The folder
 * path lets the agent reach files the skill names by relative path.
 * `args` is the text the user typed, sent as the skill's input.
 */
export function librarySkillMessage(brief: SkillRunBrief, args: string): string {
  const body = parseFrontmatter(brief.content).body.trim();
  const input = args.trim();
  return [
    `Run the "${brief.name}" skill from the Automatic library. It is not installed in this project, so its instructions are below.`,
    `The skill's folder is ${brief.dir}. Files the skill names by a relative path are in that folder.`,
    input === "" ? "No input was given." : `Input: ${input}`,
    `<skill name="${brief.name}">\n${body}\n</skill>`,
  ].join("\n\n");
}

/**
 * The message that runs `skill` from the Skills list. A project skill
 * runs by name. A library skill is read from disk and sent as text.
 * Rejects when the skill cannot be read, or the security scan blocks it.
 */
export async function skillMessage(
  agent: AgentId,
  skill: { name: string; scope: SkillScope },
  args: string,
): Promise<string> {
  if (skill.scope === "project") return skillInvocation(agent, skill.name, args);
  const brief = parseSkillRunBrief(await invoke<unknown>("get_skill_run_brief", { name: skill.name }));
  if (brief.blockedReason !== null) throw new Error(brief.blockedReason);
  return librarySkillMessage(brief, args);
}
