// Shared types for the Dev Servers plugin, mirroring the Rust types in
// src-tauri/src/plugins/dev_servers/types.rs.

/**
 * How a server is launched. Most runners start one named script, target or
 * task. `cargo`, `uv` and `poetry` take a line of arguments. `"command"` runs
 * `script` as a whole command line through the user's shell.
 */
export type PackageManager =
  | "npm"
  | "pnpm"
  | "yarn"
  | "bun"
  | "deno"
  | "make"
  | "just"
  | "task"
  | "composer"
  | "cargo"
  | "uv"
  | "poetry"
  | "command";

interface Runner {
  /** What comes before the script on the command line. Keep in step with `PackageManager::runner` in Rust. */
  prefix: string;
  /** What this runner calls the thing it starts. */
  field: "Script" | "Target" | "Recipe" | "Task" | "Arguments" | "Command";
  /** An example value for the field. */
  example: string;
  /** The file its suggestions come from. A custom command has none. */
  source: string | null;
}

const RUNNERS: Record<PackageManager, Runner> = {
  npm: { prefix: "npm run", field: "Script", example: "dev", source: "package.json" },
  pnpm: { prefix: "pnpm run", field: "Script", example: "dev", source: "package.json" },
  yarn: { prefix: "yarn run", field: "Script", example: "dev", source: "package.json" },
  bun: { prefix: "bun run", field: "Script", example: "dev", source: "package.json" },
  deno: { prefix: "deno task", field: "Script", example: "dev", source: "the Deno config" },
  make: { prefix: "make", field: "Target", example: "serve", source: "the Makefile" },
  just: { prefix: "just", field: "Recipe", example: "serve", source: "the justfile" },
  task: { prefix: "task", field: "Task", example: "dev", source: "the Taskfile" },
  composer: { prefix: "composer run", field: "Script", example: "dev", source: "composer.json" },
  cargo: { prefix: "cargo", field: "Arguments", example: "run --bin api", source: "Cargo.toml" },
  uv: { prefix: "uv run", field: "Arguments", example: "uvicorn app:app --reload", source: "pyproject.toml" },
  poetry: { prefix: "poetry run", field: "Arguments", example: "flask run", source: "pyproject.toml" },
  command: { prefix: "", field: "Command", example: "make serve", source: null },
};

/** Every launch choice in the order the form lists them. */
export const PACKAGE_MANAGERS: PackageManager[] = [
  "npm",
  "pnpm",
  "yarn",
  "bun",
  "deno",
  "make",
  "just",
  "task",
  "composer",
  "cargo",
  "uv",
  "poetry",
  "command",
];

/** The name shown for a launch choice in the form's list. */
export function packageManagerLabel(pm: PackageManager): string {
  return pm === "command" ? "Custom command" : pm;
}

/** The short tag shown on a server row. */
export function packageManagerBadge(pm: PackageManager): string {
  return pm === "command" ? "custom" : pm;
}

/** The label of the form's script field. */
export function scriptFieldLabel(pm: PackageManager): string {
  return RUNNERS[pm].field;
}

/** A short note beside the script field's label, or null when the label says enough. */
export function scriptFieldHint(pm: PackageManager): string | null {
  const { field, prefix } = RUNNERS[pm];
  if (field === "Command") return "runs in your shell from the server's folder";
  return field === "Arguments" ? `passed to ${prefix}` : null;
}

/** An example value for the form's script field. */
export function scriptFieldExample(pm: PackageManager): string {
  return RUNNERS[pm].example;
}

/** The message shown when the script field is blank. */
export function scriptRequiredMessage(pm: PackageManager): string {
  const { field } = RUNNERS[pm];
  return `${field} ${field === "Arguments" ? "are" : "is"} required.`;
}

/** The file a runner's suggestions come from, for "Detected in ...". */
export function suggestionSource(pm: PackageManager): string | null {
  return RUNNERS[pm].source;
}

/**
 * The launch choice after detection. Detection only fills in a choice the
 * user has not made: a saved server or a picked runner stays as it is.
 */
export function applyDetectedPackageManager(
  current: PackageManager,
  detected: PackageManager | null,
  userChose: boolean
): PackageManager {
  return userChose || !detected ? current : detected;
}

/** The command line a server runs, as the user would type it. */
export function describeServerCommand(server: { package_manager: PackageManager; script: string }): string {
  const { prefix } = RUNNERS[server.package_manager];
  return prefix ? `${prefix} ${server.script}` : server.script;
}

/** The name a suggestion's server is saved with. Blank shows the command line, which reads better than bare arguments. */
export function suggestedServerName(pm: PackageManager, script: string): string {
  return RUNNERS[pm].field === "Arguments" ? "" : script;
}

/**
 * The name shown for a server: its own name, or its command line when the
 * name is blank (VEL-508). Mirrors `ServerConfig::display_name` in Rust.
 */
export function serverDisplayName(server: { name: string; package_manager: PackageManager; script: string }): string {
  const name = server.name.trim();
  return name || describeServerCommand({ package_manager: server.package_manager, script: server.script.trim() });
}

/**
 * The muted detail line under a server's name: command line, subdirectory,
 * worktree and pid, joined by " — ". The command is left out when the shown name
 * already is the command (a nameless server), so it does not show twice.
 * `name` is the name as shown, i.e. after `serverDisplayName`.
 */
export function describeServerDetails(
  server: { name: string; package_manager: PackageManager; script: string; subdirectory: string; checkout?: string | null },
  pid?: number | null
): string {
  const command = describeServerCommand(server);
  const parts: string[] = [];
  if (server.name.trim() !== command.trim()) parts.push(command);
  if (server.subdirectory) parts.push(server.subdirectory);
  const worktree = serverWorktree(server.checkout);
  if (pid && worktree) parts.push(`worktree ${worktree}`);
  if (pid) parts.push(`pid ${pid}`);
  return parts.join(" — ");
}

/** The name of the session worktree in a server's `checkout`, or null for the project folder. */
export function serverWorktree(checkout: string | null | undefined): string | null {
  return checkout?.match(/[\\/]\.automatic[\\/]worktrees[\\/](.+)$/)?.[1] ?? null;
}

export interface ServerConfig {
  id: string;
  name: string;
  package_manager: PackageManager;
  script: string;
  subdirectory: string;
  port?: number | null;
  created_at: string;
}

export interface DevServerStatus {
  id: string;
  project: string;
  /** The project's `local_key`, when it is registered and has one. */
  local_key?: string;
  name: string;
  package_manager: PackageManager;
  script: string;
  subdirectory: string;
  port?: number | null;
  running: boolean;
  pid?: number | null;
  started_at?: string | null;
  /** The checkout it was last started in: the project folder or a session's worktree. */
  checkout?: string | null;
  /** When the server was configured (RFC 3339). Absent for old configs. */
  created_at?: string | null;
  exit_code?: number | null;
  /** URLs detected in the server's own output, in first-seen order. */
  urls?: string[];
  /**
   * Most recent output line that looks like a crash. Present while a
   * watch-mode supervisor keeps the tree alive after the real server died,
   * so `running` alone would misreport it. Cleared when a URL is printed.
   */
  last_error?: string | null;
}

/** Strips the protocol and any trailing slash for compact display. */
export function formatServerUrlLabel(url: string): string {
  return url.replace(/^https?:\/\//, "").replace(/\/$/, "");
}

/** Something a runner can start, found in the project's own files. */
export interface ScriptSuggestion {
  /** The value for the server's `script`. */
  name: string;
  /** What it runs, for display only. */
  command: string;
}

export type LogStream = "stdout" | "stderr";

export interface LogLine {
  stream: LogStream;
  text: string;
}
