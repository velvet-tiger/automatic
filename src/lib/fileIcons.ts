// File-type icons from material-icon-theme (MIT), the icon set VS Code users
// know. Only the package's data is used: dist/material-icons.json and its
// icons/*.svg. Its JS module is not imported, because it pulls in chroma-js.
//
// The package has no "exports" field, so the JSON and SVG subpaths resolve
// like any other file in the package.
//
// The named imports let the bundler drop the folder tables, which make up
// most of the file and which file references never use.
import {
  file as rawDefaultIcon,
  fileExtensions as rawFileExtensions,
  fileNames as rawFileNames,
  iconDefinitions as rawIconDefinitions,
  languageIds as rawLanguageIds,
  light as rawLight,
} from "material-icon-theme/dist/material-icons.json";

/** Which icon variants to prefer. Light themes use the `light` overrides where the manifest has them. */
export type IconVariant = "dark" | "light";

/** Name-to-icon lookups for one variant section of the manifest. */
interface IconLookups {
  fileNames: ReadonlyMap<string, string>;
  fileExtensions: ReadonlyMap<string, string>;
  languageIds: ReadonlyMap<string, string>;
}

/** The parts of material-icons.json that file references use, checked and typed. */
export interface IconManifest extends IconLookups {
  light: IconLookups;
  /** Icon name to its SVG file name in the package's `icons` folder, such as `typescript.svg`. */
  iconFiles: ReadonlyMap<string, string>;
  /** The icon for a file nothing else matches. */
  defaultIcon: string;
}

/** The raw sections of material-icons.json, before they are checked. */
export interface RawIconManifest {
  file: unknown;
  fileExtensions: unknown;
  fileNames: unknown;
  iconDefinitions: unknown;
  languageIds: unknown;
  light: unknown;
}

const ICON_PATH = /^\.\/\.\.\/icons\/([\w.-]+\.svg)$/;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** A JSON object of strings as a Map. Throws when the object holds anything else. */
function stringMap(value: unknown, section: string): Map<string, string> {
  if (!isRecord(value)) throw new Error(`material-icons.json: "${section}" is not an object`);
  const map = new Map<string, string>();
  for (const [key, entry] of Object.entries(value)) {
    if (typeof entry !== "string") throw new Error(`material-icons.json: "${section}.${key}" is not a string`);
    map.set(key, entry);
  }
  return map;
}

/** The SVG file name of each icon, read from `iconDefinitions`. Throws on an unexpected path. */
function iconFileMap(value: unknown): Map<string, string> {
  if (!isRecord(value)) throw new Error('material-icons.json: "iconDefinitions" is not an object');
  const map = new Map<string, string>();
  for (const [name, definition] of Object.entries(value)) {
    const iconPath = isRecord(definition) ? definition.iconPath : undefined;
    const match = typeof iconPath === "string" ? ICON_PATH.exec(iconPath) : null;
    if (!match) throw new Error(`material-icons.json: icon "${name}" has an unexpected iconPath`);
    map.set(name, match[1]);
  }
  return map;
}

/**
 * Check the raw manifest sections and return them as typed lookups.
 *
 * Throws when a section has a shape this code does not expect, so a package
 * upgrade that changes the format fails loudly instead of showing no icons.
 */
export function parseIconManifest(raw: RawIconManifest): IconManifest {
  if (!isRecord(raw.light)) throw new Error('material-icons.json: "light" is not an object');
  if (typeof raw.file !== "string") throw new Error('material-icons.json: "file" is not a string');
  const iconFiles = iconFileMap(raw.iconDefinitions);
  if (!iconFiles.has(raw.file)) throw new Error(`material-icons.json: default icon "${raw.file}" has no definition`);
  return {
    fileNames: stringMap(raw.fileNames, "fileNames"),
    fileExtensions: stringMap(raw.fileExtensions, "fileExtensions"),
    languageIds: stringMap(raw.languageIds, "languageIds"),
    light: {
      fileNames: stringMap(raw.light.fileNames, "light.fileNames"),
      fileExtensions: stringMap(raw.light.fileExtensions, "light.fileExtensions"),
      languageIds: stringMap(raw.light.languageIds, "light.languageIds"),
    },
    iconFiles,
    defaultIcon: raw.file,
  };
}

/** The manifest bundled with the app. */
export const BUNDLED_ICON_MANIFEST: IconManifest = parseIconManifest({
  file: rawDefaultIcon,
  fileExtensions: rawFileExtensions,
  fileNames: rawFileNames,
  iconDefinitions: rawIconDefinitions,
  languageIds: rawLanguageIds,
  light: rawLight,
});

/**
 * Extensions that VS Code maps to a language id rather than by extension.
 * The icon theme keys some icons by language id only, so these are looked up
 * in `languageIds` when `fileExtensions` has no entry. Each id here has an
 * entry in material-icon-theme 5.41.0 (kotlin, for one, does not, so `kt`
 * resolves through `fileExtensions` instead).
 */
const EXTENSION_LANGUAGE_IDS: ReadonlyMap<string, string> = new Map([
  ["ts", "typescript"],
  ["mts", "typescript"],
  ["cts", "typescript"],
  ["tsx", "typescriptreact"],
  ["js", "javascript"],
  ["mjs", "javascript"],
  ["cjs", "javascript"],
  ["jsx", "javascriptreact"],
  ["json", "json"],
  ["jsonc", "jsonc"],
  ["md", "markdown"],
  ["markdown", "markdown"],
  ["py", "python"],
  ["rs", "rust"],
  ["go", "go"],
  ["java", "java"],
  ["c", "c"],
  ["h", "c"],
  ["cpp", "cpp"],
  ["cc", "cpp"],
  ["hpp", "cpp"],
  ["cs", "csharp"],
  ["css", "css"],
  ["scss", "scss"],
  ["sass", "sass"],
  ["less", "less"],
  ["html", "html"],
  ["htm", "html"],
  ["yaml", "yaml"],
  ["yml", "yaml"],
  ["xml", "xml"],
  ["sh", "shellscript"],
  ["bash", "shellscript"],
  ["zsh", "shellscript"],
  ["sql", "sql"],
  ["php", "php"],
  ["rb", "ruby"],
  ["swift", "swift"],
  ["lua", "lua"],
  ["vue", "vue"],
  ["svelte", "svelte"],
  ["toml", "toml"],
  ["dockerfile", "dockerfile"],
  ["txt", "plaintext"],
  ["log", "log"],
  ["ini", "ini"],
  ["ps1", "powershell"],
  ["dart", "dart"],
  ["scala", "scala"],
  ["graphql", "graphql"],
  ["diff", "diff"],
  ["tex", "latex"],
]);

// Real file names are at most 255 characters. A longer name is not looked up,
// because the extension list costs time quadratic in its length.
const MAX_NAME_LENGTH = 255;

/** The lowercased last path segment of `fileName`, or "" when it is longer than a file name can be. */
function baseName(fileName: string): string {
  const parts = fileName.split(/[\\/]/);
  const base = parts[parts.length - 1] ?? "";
  return base.length > MAX_NAME_LENGTH ? "" : base.toLowerCase();
}

/** Every extension of `base`, longest first: `foo.test.ts` gives `test.ts`, then `ts`. */
function extensionsOf(base: string): string[] {
  const parts = base.split(".");
  const extensions: string[] = [];
  for (let i = 1; i < parts.length; i++) {
    const extension = parts.slice(i).join(".");
    if (extension !== "") extensions.push(extension);
  }
  return extensions;
}

/** Look `key` up in the light section first, when `variant` is light, then in the main one. */
function lookup(
  manifest: IconManifest,
  variant: IconVariant,
  section: keyof IconLookups,
  key: string,
): string | undefined {
  return (variant === "light" ? manifest.light[section].get(key) : undefined) ?? manifest[section].get(key);
}

/**
 * The icon name the manifest gives `fileName`, or null when nothing matches.
 *
 * `fileName` may be a bare name or a path; only its last segment is used,
 * lowercased. The order is: exact file names, then extensions longest first,
 * then the language id of the last extension. Pure, so tests can pass any
 * manifest.
 */
export function matchFileIcon(fileName: string, variant: IconVariant, manifest: IconManifest): string | null {
  const base = baseName(fileName);
  if (base === "") return null;
  const byName = lookup(manifest, variant, "fileNames", base);
  if (byName !== undefined) return byName;
  const extensions = extensionsOf(base);
  for (const extension of extensions) {
    const byExtension = lookup(manifest, variant, "fileExtensions", extension);
    if (byExtension !== undefined) return byExtension;
  }
  const last = extensions[extensions.length - 1];
  const languageId = last === undefined ? undefined : EXTENSION_LANGUAGE_IDS.get(last);
  return languageId === undefined ? null : (lookup(manifest, variant, "languageIds", languageId) ?? null);
}

/** The icon name for `fileName`: its match from `matchFileIcon`, or the manifest's default file icon. */
export function resolveFileIcon(fileName: string, variant: IconVariant, manifest: IconManifest): string {
  return matchFileIcon(fileName, variant, manifest) ?? manifest.defaultIcon;
}

/** True when the bundled manifest has an icon for `fileName` other than the default. */
export function isKnownFileName(fileName: string): boolean {
  return matchFileIcon(fileName, "dark", BUNDLED_ICON_MANIFEST) !== null;
}

/** True when the bundled manifest lists `fileName`'s last segment as an exact file name, such as `package.json`. */
export function isExactFileName(fileName: string): boolean {
  const base = baseName(fileName);
  if (base === "") return false;
  return BUNDLED_ICON_MANIFEST.fileNames.has(base) || BUNDLED_ICON_MANIFEST.light.fileNames.has(base);
}
