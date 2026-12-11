/**
 * Checks for the backend replies the rail reads. Each takes the parsed JSON
 * and returns the typed value, or throws with what was wrong, so a damaged
 * reply shows as a failed read rather than a broken panel.
 */
import type { DriftReport, Project, ProjectProblemsReport } from "../../../workspace/projects/types";
import type { DocsIndex } from "./useRailSources";

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isStringList(value: unknown): value is string[] {
  return Array.isArray(value) && value.every((v) => typeof v === "string");
}

/** `read_project`'s JSON as a project. Checks the fields the rail reads. */
export function parseProject(raw: string): Project {
  const value: unknown = JSON.parse(raw);
  if (!isRecord(value)) throw new Error("The project reply is not an object.");
  if (typeof value.name !== "string" || typeof value.directory !== "string") {
    throw new Error("The project reply has no name or folder.");
  }
  for (const list of ["skills", "mcp_servers", "agents"] as const) {
    if (!isStringList(value[list])) throw new Error(`The project's ${list} is not a list of names.`);
  }
  for (const list of ["contexts", "pending_contexts", "disabled_mcp_servers", "tools", "profiles", "hooks"] as const) {
    if (value[list] !== undefined && !isStringList(value[list])) {
      throw new Error(`The project's ${list} is not a list of names.`);
    }
  }
  return value as unknown as Project;
}

/** `get_project_docs`' JSON: entry name to `{ path, summary }`. */
export function parseDocsIndex(raw: string): DocsIndex {
  const value: unknown = JSON.parse(raw);
  if (!isRecord(value)) throw new Error("The docs reply is not an object.");
  const docs: DocsIndex = {};
  for (const [key, entry] of Object.entries(value)) {
    if (!isRecord(entry) || typeof entry.path !== "string") throw new Error(`The docs entry '${key}' has no path.`);
    docs[key] = { path: entry.path, summary: typeof entry.summary === "string" ? entry.summary : undefined };
  }
  return docs;
}

/** `check_project_drift`'s JSON as a drift report. */
export function parseDriftReport(raw: string): DriftReport {
  const value: unknown = JSON.parse(raw);
  if (!isRecord(value) || typeof value.drifted !== "boolean" || !Array.isArray(value.agents)) {
    throw new Error("The drift check reply is not a drift report.");
  }
  return value as unknown as DriftReport;
}

/** `check_project_problems`' JSON as a problems report. */
export function parseProblemsReport(raw: string): ProjectProblemsReport {
  const value: unknown = JSON.parse(raw);
  if (!isRecord(value) || typeof value.has_problems !== "boolean" || !Array.isArray(value.problems)) {
    throw new Error("The problems check reply is not a problems report.");
  }
  return value as unknown as ProjectProblemsReport;
}
