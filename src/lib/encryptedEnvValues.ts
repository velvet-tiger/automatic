/**
 * Env and header values that start with Automatic's encryption prefix.
 *
 * The backend stores a value with this prefix as it is, because it takes it
 * for ciphertext. A plain value with the prefix could never be decrypted, so
 * the backend refuses it from the editor and blanks it in imported config.
 * These helpers let the UI do the same before it calls the backend. The
 * backend check stays the authority.
 */

/** Must match `SENTINEL` in src-tauri/src/core/env_crypto.rs. */
export const ENCRYPTED_VALUE_PREFIX = "enc:v1:";

/** The fields the backend encrypts, and what its messages call their values. */
const ENCRYPTED_FIELDS = [
  { field: "env", label: "Env value" },
  { field: "headers", label: "Header value" },
] as const;

/** The keys of every string value in `values` that starts with the prefix. */
function keysWithEncryptedPrefix(values: unknown): string[] {
  if (typeof values !== "object" || values === null || Array.isArray(values)) return [];
  return Object.entries(values)
    .filter(([, value]) => typeof value === "string" && value.startsWith(ENCRYPTED_VALUE_PREFIX))
    .map(([key]) => key);
}

/**
 * The message the backend gives when it refuses the first prefixed env or
 * header value of `config`, or null when there is none.
 */
export function encryptedPrefixError(config: { env?: unknown; headers?: unknown }): string | null {
  for (const { field, label } of ENCRYPTED_FIELDS) {
    const key = keysWithEncryptedPrefix(config[field])[0];
    if (key !== undefined) {
      return `${label} for '${key}' cannot start with '${ENCRYPTED_VALUE_PREFIX}'. That prefix is reserved for encrypted values.`;
    }
  }
  return null;
}

/**
 * Return a copy of `config` with every prefixed `env` and `headers` value set
 * to an empty string, and the keys that were cleared. The backend stores the
 * same for imported config. `config` itself is not changed.
 */
export function blankEncryptedPrefixValues(config: Record<string, unknown>): {
  config: Record<string, unknown>;
  clearedKeys: string[];
} {
  const cleared: Record<string, unknown> = {};
  const clearedKeys: string[] = [];
  for (const { field } of ENCRYPTED_FIELDS) {
    const keys = keysWithEncryptedPrefix(config[field]);
    if (keys.length === 0) continue;
    clearedKeys.push(...keys);
    cleared[field] = {
      ...(config[field] as Record<string, unknown>),
      ...Object.fromEntries(keys.map((key) => [key, ""])),
    };
  }
  return clearedKeys.length === 0 ? { config, clearedKeys } : { config: { ...config, ...cleared }, clearedKeys };
}
