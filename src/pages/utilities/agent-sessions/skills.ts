import { invoke } from "@tauri-apps/api/core";
import { parseFrontmatter } from "../../../lib/frontmatter";
import type { AgentId } from "../../../lib/agentSessions";

/** A skill the session's project has, as the Skills list shows it. */
export interface SessionSkill {
  /** Machine name. The agent runs the skill by this name. */
  name: string;
  /** One-line summary from the skill's frontmatter, when it has one. */
  description: string | null;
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

/**
 * The project's skills, sorted by name, each with its description. Library
 * skills take theirs from `library`. Custom skills take theirs from their
 * own frontmatter, and win over a library skill of the same name, as sync
 * writes them last. Names `isRunnableSkillName` refuses are left out.
 */
export function sessionSkillList(project: ProjectSkillFields, library: LibrarySkill[]): SessionSkill[] {
  const descriptions = new Map(library.map((s) => [s.name, s.description]));
  const byName = new Map<string, SessionSkill>();
  for (const name of project.skills) {
    byName.set(name, { name, description: descriptions.get(name) ?? null });
  }
  for (const custom of project.customSkills) {
    const description = parseFrontmatter(custom.content).meta.description?.trim();
    byName.set(custom.name, { name: custom.name, description: description || null });
  }
  return [...byName.values()]
    .filter((s) => isRunnableSkillName(s.name))
    .sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: "base" }));
}

/**
 * Load the skills of `project`, a project's local key or name. Rejects
 * when the project or the skill library cannot be read.
 */
export async function loadSessionSkills(project: string): Promise<SessionSkill[]> {
  const [raw, library] = await Promise.all([
    invoke<string>("read_project", { name: project }),
    invoke<{ name: string; description?: string | null }[]>("get_skills"),
  ]);
  return sessionSkillList(
    parseProjectSkillFields(raw),
    library.map((s) => ({ name: s.name, description: s.description ?? null })),
  );
}
