import { useState, useEffect, useRef, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { useRecentlyAdded } from "../../lib/useRecentlyAdded";
import { ask } from "@tauri-apps/plugin-dialog";
import { trackMcpServerCreated, trackMcpServerUpdated, trackMcpServerDeleted } from "../../lib/analytics";
import { AuthorSection, type AuthorDescriptor } from "../../components/AuthorPanel";
import { KvEditor, inputClass, smallInputClass, addBtnClass } from "../../components/KvField";
import McpServerImportDialog from "../../components/McpServerImportDialog";
import { handleExternalLinkClick } from "../../lib/externalLinks";
import featuredMcpServers from "../../../src-tauri/assets/discover/featured-mcp-servers.json";
import { AssetTable } from "../../components/AssetTable";
import { AssetDrawer } from "../../components/AssetDrawer";
import { BuiltInBadge, LockCell } from "../../components/ProtectionBadge";
import { useBulkSelection } from "../../lib/useBulkSelection";
import { nextAvailableName } from "../../lib/uniqueName";
import { encryptedPrefixError } from "../../lib/encryptedEnvValues";
import { McpConfigFindings } from "../../components/McpConfigFindings";
import { UrlTemplateFields } from "../../components/UrlTemplateFields";
import { McpServerIcon } from "../../components/McpServerIcon";
import {
  McpConnectionBadge,
  MCP_CONNECTION_STATUS_DONE_EVENT,
  mergeLiveStatus,
  MCP_CONNECTION_STATUS_EVENT,
  type McpConnectionStatus,
  type McpConnectionStatusEvent,
  type McpConnectionStatusDoneEvent,
} from "../../components/McpConnectionBadge";
import { matchDiscoverEntry, tokenLinksFor, type SavedMcpConnection } from "../../lib/discoverMcpMatch";
import { McpServerProjectsTab, type McpCheckout } from "./mcp/McpServerProjectsTab";
import { McpCatalogueCard } from "./mcp/McpCatalogueCard";
import {
  fillUrlTemplate,
  knownUrlTemplates,
  readUrlTemplateValues,
  savedUrlTemplate,
  urlTemplateTokens,
} from "../../lib/urlTemplate";
import {
  fixMcpDockerArgs,
  hasMcpConfigErrors,
  validateMcpConfig,
  validateStoredMcpConfigs,
  type McpConfigValidation,
} from "../../lib/mcpConfigValidation";
import {
  Plus,
  Copy,
  ClipboardPaste,
  X,
  Server,
  Check,
  Trash2,
  Terminal,
  Variable,
  Globe,
  AlertTriangle,
  Shield,
  ShieldCheck,
  Loader2,
  Info,
  ExternalLink,
  Search,
  Compass,
  RefreshCw,
} from "lucide-react";
import { ICONS } from "../../lib/icons";
import {
  UI2_BOX,
  UI2_BUTTON,
  UI2_DRAWER_HEADER,
  UI2_DRAWER_TITLE,
  UI2_EMPTY_ICON,
  UI2_FIELD,
  UI2_HEADING,
  UI2_LINK,
  UI2_NEW_MARK,
  UI2_PAGE_TITLE,
  UI2_PLAIN_PILL,
  UI2_PRIMARY_BUTTON,
  UI2_QUIET_BUTTON,
  UI2_ROW,
  UI2_ROW_BUTTON,
  UI2_ROW_ICON,
  UI2_ROW_OFF,
  UI2_ROW_ON,
  UI2_SEARCH,
  UI2_TABS,
  UI2_TAB_OFF,
  UI2_TAB_ON,
  UI2_TOOLBAR,
  UI2_TOOLBAR_ROW,
} from "../../lib/ui2Classes";

/** The bundled catalogue's templated URLs. The editor honours a server's
 *  `_url_template` only when it is one of these. */
const KNOWN_URL_TEMPLATES = knownUrlTemplates(
  (featuredMcpServers as Array<{ remote?: { url?: string } | null }>).map((e) => e.remote?.url),
);

/** Environment variables a server's headers reference as `${NAME}`, in first-use
 *  order. Mirrors `parse_header_value` in `src-tauri/src/agent/mod.rs`, which
 *  rewrites the same references into each agent's own syntax at sync time. */
function headerEnvReferences(headers: Record<string, string>): string[] {
  const names = new Set<string>();
  for (const value of Object.values(headers)) {
    // A stored config is not validated on read, so a value may not be a string.
    if (typeof value !== "string") continue;
    for (const match of value.matchAll(/\$\{([A-Za-z_][A-Za-z0-9_]*)\}/g)) {
      const name = match[1];
      if (name !== undefined && name !== "workspaceFolder" && name !== "userHome") names.add(name);
    }
  }
  return [...names];
}

/** A server that sends its own `Authorization` header does not use OAuth. */
function hasAuthorizationHeader(headers: Record<string, string>): boolean {
  return Object.keys(headers).some((name) => name.toLowerCase() === "authorization");
}

type TransportType = "stdio" | "http" | "sse";

/** What `check_mcp_server_connections` returns at once: every cached live
 *  result, the servers a background check is now probing, and the id of the
 *  run that probes them (null when none is). */
interface McpConnectionCheck {
  statuses: Record<string, McpConnectionStatus>;
  checking: string[];
  run_id: number | null;
}

/** Metadata stored alongside config in Automatic's own JSON. Not written to agent files. */
interface McpAuthorMeta {
  /** Display name of the provider / author, e.g. "Anthropic", "Microsoft" */
  name: string;
  /** Optional homepage URL for the provider */
  url?: string;
  /** Optional GitHub repository URL */
  repository_url?: string;
}

interface McpServerConfig {
  type: TransportType;
  // stdio fields
  command?: string;
  args?: string[];
  env?: Record<string, string>;
  cwd?: string;
  // http/sse fields
  url?: string;
  headers?: Record<string, string>;
  oauth?: {
    clientId?: string;
    clientSecret?: string;
    scope?: string;
    callbackPort?: number;
  };
  // common
  enabled?: boolean;
  timeout?: number;
  /** Automatic-internal: author/provider metadata. Stripped before writing to agent configs. */
  _author?: McpAuthorMeta;
  /** Automatic-internal: true for built-in servers that cannot be deleted or reconfigured. */
  _builtin?: boolean;
  /** Automatic-internal: id of the only project that can see this server.
   *  The backend keeps it on every save; change it with `set_mcp_server_scope`. */
  _project?: string;
  /** Automatic-internal: the catalogue URL with `<token>` placeholders, such as
   *  Spacelift's `https://<account-name>.app.spacelift.io/mcp`. The editor
   *  asks for the token values and builds `url` from it. Stripped on sync. */
  _url_template?: string;
}

function parseGitHubRepo(url?: string): string | null {
  if (!url) return null;
  const match = url.match(/^https?:\/\/github\.com\/([^/]+\/[^/]+?)(?:\.git|\/)?$/i);
  return match ? match[1] : null;
}

interface McpOAuthTokenStatus {
  has_token: boolean;
  valid: boolean;
  revoked: boolean;
  message: string | null;
}

function emptyConfig(): McpServerConfig {
  return {
    type: "stdio",
    command: "",
    args: [],
    env: {},
    enabled: true,
  };
}

/** Normalize a loaded config so all optional fields have sensible defaults for the UI. */
function normalizeConfig(data: Partial<McpServerConfig> & { oauth?: any }): McpServerConfig {
  let type: TransportType = data.type || "stdio";
  if (!data.type && data.url && !data.command) {
    type = "http";
  }

  let oauth;
  if (data.oauth && typeof data.oauth === 'object') {
    oauth = {
      clientId: data.oauth.clientId || "",
      clientSecret: data.oauth.clientSecret || "",
      scope: data.oauth.scope || "",
      callbackPort: data.oauth.callbackPort || undefined,
    };
  }

  return {
    type,
    command: data.command || "",
    args: data.args || [],
    env: data.env || {},
    cwd: data.cwd || "",
    url: data.url || "",
    headers: data.headers || {},
    oauth,
    enabled: data.enabled !== false,
    timeout: data.timeout,
    // Preserve author metadata if present (Automatic-internal field)
    _author: data._author,
    _builtin: data._builtin,
    _url_template: typeof data._url_template === "string" ? data._url_template : undefined,
  };
}

/** Strip empty optional fields before saving. Keeps _author metadata for Automatic's own store. */
function cleanConfig(config: McpServerConfig): Record<string, unknown> {
  const out: Record<string, unknown> = { type: config.type };

  if (config.type === "stdio") {
    if (config.command) out.command = config.command;
    if (config.args && config.args.length > 0) out.args = config.args;
    if (config.env && Object.keys(config.env).length > 0) out.env = config.env;
    if (config.cwd) out.cwd = config.cwd;
  } else {
    if (config.url) out.url = config.url;
    if (config.headers && Object.keys(config.headers).length > 0) out.headers = config.headers;
    // Kept so the editor can ask for the account name again after a save.
    if (config._url_template) out._url_template = config._url_template;

    if (config.oauth) {
      const cleanOauth: Record<string, unknown> = {};
      if (config.oauth.clientId) cleanOauth.clientId = config.oauth.clientId;
      if (config.oauth.clientSecret) cleanOauth.clientSecret = config.oauth.clientSecret;
      if (config.oauth.scope) cleanOauth.scope = config.oauth.scope;
      if (config.oauth.callbackPort) cleanOauth.callbackPort = config.oauth.callbackPort;

      if (Object.keys(cleanOauth).length > 0) {
        out.oauth = cleanOauth;
      }
    }
  }

  if (config.enabled === false) out.enabled = false;
  if (config.timeout && config.timeout > 0) out.timeout = config.timeout;

  // Preserve author metadata in the Automatic store. The sync layer is responsible
  // for stripping _author before writing to agent config files.
  if (config._author) out._author = config._author;

  return out;
}

// ── Reusable field components ──────────────────────────────────────────────
// KvList, inputClass, smallInputClass, addBtnClass are imported from KvField.tsx

// Only the hardcoded "automatic" server is protected against deletion in the
// list view — the richer _builtin/_author checks below require reading each
// server's config, which the bare name list here does not carry.
const isDeletable = (name: string) => name !== "automatic";

// The OpenCode restart banner is standing advice, so one dismissal hides it
// for good.
const OPENCODE_WARNING_DISMISSED_KEY = "automatic.mcpServers.opencodeWarningDismissed";

// ── Command dependency warning ──────────────────────────────────────────────

interface McpServerAvailability {
  available: boolean;
  message: string | null;
}

/**
 * Warn when a configured stdio command (e.g. `npx`, `uvx`, `python`) can't be
 * resolved on PATH.  The check is debounced against the user's typing so we
 * don't hit the backend on every keystroke, and skipped entirely for empty
 * input (the required-field feedback belongs to save-time validation, not
 * this dependency warning).
 */
function CommandDependencyWarning({ command }: { command: string }) {
  const [status, setStatus] = useState<McpServerAvailability | null>(null);
  const trimmed = command.trim();

  useEffect(() => {
    if (!trimmed) {
      setStatus(null);
      return;
    }
    setStatus(null);
    let cancelled = false;
    const handle = window.setTimeout(() => {
      invoke<McpServerAvailability>("check_mcp_command_available", { command: trimmed })
        .then((result) => {
          if (!cancelled) setStatus(result);
        })
        .catch(() => {
          if (!cancelled) setStatus(null);
        });
    }, 300);
    return () => {
      cancelled = true;
      window.clearTimeout(handle);
    };
  }, [trimmed]);

  if (!trimmed || !status || status.available) return null;

  return (
    <p className="mt-2 flex items-start gap-1.5 text-[11px] text-warning leading-relaxed ui2:text-warning-text">
      <AlertTriangle size={12} className="mt-0.5 flex-shrink-0" />
      <span>
        <code className="font-mono">{trimmed}</code>{" "}
        was not found on your PATH. Install it before agents try to launch this server, or the
        MCP client will fail to connect.
      </span>
    </p>
  );
}

// ── OAuth Authentication Section ────────────────────────────────────────────

/**
 * `offerSignIn` is false for a server that sends its own `Authorization`
 * header: it does not use OAuth, so the sign-in prompt is left out. A token
 * already stored for the name still shows, because sync keeps routing the
 * server through the OAuth proxy until that token is revoked.
 *
 * `url` is the value in the editor, which may not be saved yet. A token is
 * issued for one URL and the proxy sends it to the saved one. So this section
 * does not sign in while `dirty` is true, and it only ever sends the stored
 * token to the URL as last saved. `savedRevision` changes after each save.
 * Saving a new URL deletes the stored token, so the section asks again
 * whether one is stored.
 */
function OAuthSection({
  serverName,
  url,
  offerSignIn,
  dirty,
  savedRevision,
  onCredentialsChanged,
}: {
  serverName: string;
  url: string;
  offerSignIn: boolean;
  dirty: boolean;
  savedRevision: number;
  /** Called after a sign-in or a revoke, so the list can show the new status. */
  onCredentialsChanged: () => void;
}) {
  const [hasToken, setHasToken] = useState(false);
  const [tokenStatus, setTokenStatus] = useState<McpOAuthTokenStatus | null>(null);
  const [action, setAction] = useState<"authorize" | "revoke" | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Set when the keychain could not say whether a token is stored. That is
  // neither "signed in" nor "signed out", so neither action is offered.
  const [presenceError, setPresenceError] = useState<string | null>(null);
  // Set when the check of the stored token could not run: the keychain could
  // not be read, or the server could not be reached. The token is then not
  // known to be bad, so the section does not call it expired.
  const [statusCheckError, setStatusCheckError] = useState<string | null>(null);
  const [checking, setChecking] = useState(true);
  const [checkingStatus, setCheckingStatus] = useState(false);
  const loading = action !== null;
  // Track whether the user cancelled so we can ignore the late-arriving invoke result.
  const cancelledRef = useRef(false);

  const showPresence = (present: boolean) => {
    setHasToken(present);
    setPresenceError(null);
  };
  const showPresenceError = (e: unknown) => {
    setHasToken(false);
    setPresenceError(String(e));
  };

  // Check for existing token on mount and when serverName changes.
  useEffect(() => {
    if (!serverName) return;
    setChecking(true);
    setTokenStatus(null);
    invoke<boolean>("has_mcp_oauth_token", { serverName })
      .then(showPresence)
      .catch(showPresenceError)
      .finally(() => setChecking(false));
  }, [serverName]);

  // The mount effect above has already asked for the revision this section
  // started with.
  const checkedRevision = useRef(savedRevision);
  useEffect(() => {
    if (!serverName || savedRevision === checkedRevision.current) return;
    checkedRevision.current = savedRevision;
    invoke<boolean>("has_mcp_oauth_token", { serverName })
      .then(showPresence)
      .catch(showPresenceError);
  }, [savedRevision]);

  // The URL as last saved. `url` follows the editor, so it is copied only
  // while the editor has no unsaved changes. The section can mount while the
  // editor is dirty, and then no saved URL is known until the next save.
  const [savedUrl, setSavedUrl] = useState(dirty ? "" : url);
  useEffect(() => {
    if (!dirty) setSavedUrl(url);
  }, [dirty, url]);

  // The check sends the stored token to the URL, so it uses the saved one.
  // Typing in the URL field does not run it, and neither does a save that
  // leaves the URL as it was.
  useEffect(() => {
    if (!serverName || !savedUrl || !hasToken) {
      setCheckingStatus(false);
      setTokenStatus(null);
      setStatusCheckError(null);
      return;
    }

    let active = true;
    setCheckingStatus(true);
    setStatusCheckError(null);
    invoke<McpOAuthTokenStatus>("get_mcp_oauth_token_status", { serverName, mcpUrl: savedUrl })
      .then((status) => {
        if (!active) return;
        // The token can be deleted between the presence check and this one.
        if (!status.has_token) {
          setHasToken(false);
          return;
        }
        setTokenStatus(status);
      })
      .catch((statusError) => {
        if (!active) return;
        setTokenStatus(null);
        setStatusCheckError(String(statusError));
      })
      .finally(() => {
        if (active) setCheckingStatus(false);
      });

    return () => {
      active = false;
    };
  }, [serverName, savedUrl, hasToken]);

  const handleAuthorize = async () => {
    if (!serverName || !url || dirty) return;
    cancelledRef.current = false;
    setAction("authorize");
    setError(null);
    try {
      await invoke("authorize_mcp_server", { serverName, mcpUrl: url });
      onCredentialsChanged();
      if (!cancelledRef.current) setHasToken(true);
      if (!cancelledRef.current) setPresenceError(null);
      if (!cancelledRef.current) setTokenStatus(null);
    } catch (e) {
      if (!cancelledRef.current) setError(String(e));
    } finally {
      if (!cancelledRef.current) setAction(null);
    }
  };

  const handleCancel = () => {
    cancelledRef.current = true;
    setAction(null);
    setError(null);
  };

  const handleRevoke = async () => {
    if (!serverName) return;
    setAction("revoke");
    setError(null);
    try {
      await invoke("revoke_mcp_oauth_token", { serverName });
      onCredentialsChanged();
      setHasToken(false);
      setTokenStatus(null);
    } catch (e) {
      setError(String(e));
    } finally {
      setAction(null);
    }
  };

  if (checking) return null;
  if (presenceError) {
    return (
      <section>
        <label className={`block text-[11px] font-semibold text-text-muted tracking-wider uppercase mb-2 ${UI2_HEADING}`}>
          OAuth Authentication
        </label>
        <div className="flex items-start gap-2 rounded-lg border border-danger/25 bg-danger/8 px-4 py-3">
          <AlertTriangle size={12} className="text-danger mt-0.5 shrink-0 ui2:text-danger-text" />
          <div className="flex-1 min-w-0 space-y-2">
            <p className="text-[11px] text-danger ui2:text-danger-text">
              Could not check whether this server is signed in. {presenceError}
            </p>
            {/* Signing in again files a new token under this server and URL,
                which is found before anything else is read. It is the way
                out when an old entry in the keychain cannot be used. */}
            {offerSignIn && (
              <div className="flex items-center gap-2">
                <button
                  onClick={handleAuthorize}
                  disabled={!url || loading || dirty}
                  className={`px-3 py-1.5 text-[11px] font-medium text-text-base border border-border-strong/40 hover:border-brand/50 rounded transition-colors disabled:opacity-50 whitespace-nowrap ${UI2_BUTTON}`}
                >
                  {action === "authorize" ? "Waiting..." : "Sign in again"}
                </button>
                {action === "authorize" && (
                  <button
                    onClick={handleCancel}
                    className={`px-3 py-1.5 text-[11px] font-medium text-text-muted hover:text-danger border border-border-strong/40 hover:border-danger/30 rounded transition-colors whitespace-nowrap ${UI2_BUTTON}`}
                  >
                    Cancel
                  </button>
                )}
                {dirty && <span className="text-[11px] text-text-muted">Save your changes first.</span>}
              </div>
            )}
            {error && <p className="text-[11px] text-danger ui2:text-danger-text">{error}</p>}
          </div>
        </div>
      </section>
    );
  }
  // No URL and no stored token → nothing actionable. Wait for the user to
  // enter a URL before claiming auth is required.
  if (!hasToken && !url) return null;
  if (!hasToken && !offerSignIn) return null;

  return (
    <section>
      <label className={`block text-[11px] font-semibold text-text-muted tracking-wider uppercase mb-2 ${UI2_HEADING}`}>
        OAuth Authentication
      </label>

      {hasToken ? (
        (() => {
          const tokenInvalid = !checkingStatus && !!tokenStatus && !tokenStatus.valid;
          const invalidMessage = tokenStatus?.message ?? "Stored token is no longer accepted by the MCP server. Re-authenticate to restore access.";
          const authorizing = action === "authorize";
          return (
            <div className="space-y-3">
              <div
                className={`flex items-start gap-3 rounded-lg border px-4 py-3 ${
                  tokenInvalid
                    ? "border-warning/25 bg-warning/8"
                    : "border-green-500/25 bg-green-500/8"
                }`}
              >
                {tokenInvalid ? (
                  <AlertTriangle size={14} className="text-warning shrink-0 mt-0.5 ui2:text-warning-text" />
                ) : (
                  <ShieldCheck size={14} className="text-green-500 shrink-0 mt-0.5 ui2:text-success-text" />
                )}
                <div className="flex-1 min-w-0">
                  <p className="text-[12px] font-medium text-text-base">
                    {tokenInvalid ? "Authentication expired" : "Authenticated"}
                  </p>
                  <p className="text-[11px] text-text-muted">
                    {tokenInvalid
                      ? invalidMessage
                      : "OAuth token stored in system keychain. Agents will connect through the Automatic proxy."}
                  </p>
                </div>
                <div className="flex items-center gap-2 shrink-0">
                  {authorizing ? (
                    <>
                      <span className="flex items-center gap-1.5 px-3 py-1.5 text-[11px] font-medium text-text-muted whitespace-nowrap">
                        <Loader2 size={12} className="animate-spin" /> Waiting...
                      </span>
                      <button
                        onClick={handleCancel}
                        className={`px-3 py-1.5 text-[11px] font-medium text-text-muted hover:text-danger border border-border-strong/40 hover:border-danger/30 rounded transition-colors whitespace-nowrap ${UI2_BUTTON}`}
                      >
                        Cancel
                      </button>
                    </>
                  ) : (
                    <>
                      {tokenInvalid && (
                        <button
                          onClick={handleAuthorize}
                          disabled={!url || loading || dirty}
                          className={`px-3 py-1.5 text-[11px] font-medium bg-brand hover:bg-brand-hover text-white rounded transition-colors disabled:opacity-50 whitespace-nowrap ${UI2_PRIMARY_BUTTON}`}
                        >
                          Re-authenticate
                        </button>
                      )}
                      <button
                        onClick={handleRevoke}
                        disabled={loading}
                        className={`px-3 py-1.5 text-[11px] font-medium text-text-muted hover:text-danger border border-border-strong/40 hover:border-danger/30 rounded transition-colors disabled:opacity-50 ${UI2_BUTTON}`}
                      >
                        {action === "revoke" ? <Loader2 size={12} className="animate-spin" /> : "Revoke"}
                      </button>
                    </>
                  )}
                </div>
              </div>

              {dirty && tokenInvalid && (
                <p className="text-[11px] text-text-muted">Save your changes before you sign in again.</p>
              )}

              {statusCheckError && !checkingStatus && (
                <div className="flex items-start gap-2 rounded-lg border border-warning/25 bg-warning/8 px-4 py-3">
                  <AlertTriangle size={12} className="text-warning mt-0.5 shrink-0 ui2:text-warning-text" />
                  <p className="text-[11px] text-text-muted">
                    Could not check whether the stored token is still accepted. {statusCheckError}
                  </p>
                </div>
              )}

              {checkingStatus && (
                <div className="flex items-center gap-2 rounded-lg border border-border-strong/30 bg-bg-tertiary/60 px-4 py-3 text-[11px] text-text-muted ui2:border-line">
                  <Loader2 size={12} className="animate-spin shrink-0" />
                  Checking whether the stored token is still accepted by the MCP server...
                </div>
              )}

              {error && (
                <div className="flex items-start gap-2 rounded-lg border border-danger/25 bg-danger/8 px-4 py-3">
                  <AlertTriangle size={12} className="text-danger mt-0.5 shrink-0 ui2:text-danger-text" />
                  <p className="text-[11px] text-danger ui2:text-danger-text">{error}</p>
                </div>
              )}
            </div>
          );
        })()
      ) : (
        <div className="space-y-3">
          <div className="flex items-center gap-3 rounded-lg border border-brand/25 bg-brand/8 px-4 py-3">
            <Shield size={14} className="text-brand shrink-0 ui2:text-text-subtle" />
            <div className="flex-1">
              <p className="text-[12px] font-medium text-text-base">OAuth authentication</p>
              <p className="text-[11px] text-text-muted">
                This server may support OAuth. If it does, authenticate to store the token securely in your system keychain.
                Agents will connect through a local proxy — no secrets are written to project files.
              </p>
            </div>
            {loading ? (
              <div className="flex items-center gap-2">
                <span className="flex items-center gap-1.5 px-4 py-1.5 text-[12px] font-medium text-text-muted whitespace-nowrap">
                  <Loader2 size={12} className="animate-spin" /> Waiting...
                </span>
                <button
                  onClick={handleCancel}
                  className={`px-3 py-1.5 text-[11px] font-medium text-text-muted hover:text-danger border border-border-strong/40 hover:border-danger/30 rounded transition-colors whitespace-nowrap ${UI2_BUTTON}`}
                >
                  Cancel
                </button>
              </div>
            ) : (
              <button
                onClick={handleAuthorize}
                disabled={!url || dirty}
                className={`px-4 py-1.5 text-[12px] font-medium bg-brand hover:bg-brand-hover text-white rounded shadow-sm transition-colors disabled:opacity-50 whitespace-nowrap ${UI2_PRIMARY_BUTTON}`}
              >
                Authenticate
              </button>
            )}
          </div>

          {dirty && !loading && (
            <p className="text-[11px] text-text-muted">Save your changes before you sign in.</p>
          )}

          {error && (
            <div className="flex items-start gap-2 rounded-lg border border-danger/25 bg-danger/8 px-4 py-3">
              <AlertTriangle size={12} className="text-danger mt-0.5 shrink-0 ui2:text-danger-text" />
              <p className="text-[11px] text-danger ui2:text-danger-text">{error}</p>
            </div>
          )}
        </div>
      )}

    </section>
  );
}

// ── Main component ─────────────────────────────────────────────────────────

interface Project {
  name: string;
  agents: string[];
  mcp_servers: string[];
}

interface McpServersProps {
  /** When set, auto-selects this server on mount (used when navigating from Projects). */
  initialServer?: string | null;
  /** Called after the initialServer has been consumed so the parent can clear it. */
  onInitialServerConsumed?: () => void;
  /** Opens Discover MCP Servers. Shown in the empty state so new users find ready-made servers. */
  onBrowseDiscover?: () => void;
  /** Opens one Discover catalogue entry, for a server installed from it. */
  onNavigateToDiscoverMcp?: (slug: string) => void;
}

type DrawerTab = "projects" | "connection";

export default function McpServers({
  initialServer = null,
  onInitialServerConsumed,
  onBrowseDiscover,
  onNavigateToDiscoverMcp,
}: McpServersProps = {}) {
  const [servers, setServers] = useState<string[]>([]);
  const [recentRefresh, setRecentRefresh] = useState(0);
  const recentIds = useRecentlyAdded("mcp_servers", recentRefresh);
  const [selectedName, setSelectedName] = useState<string | null>(null);
  const [config, setConfig] = useState<McpServerConfig | null>(null);
  // Typed values for the `<token>` placeholders of a templated URL. Kept apart
  // from `config.url` so a half-typed value is not lost while it is invalid.
  const [urlTemplateValues, setUrlTemplateValues] = useState<Record<string, string>>({});
  const [dirty, setDirty] = useState(false);
  // Counts successful saves, so the OAuth section can re-check the stored token.
  const [savedRevision, setSavedRevision] = useState(0);
  const [isCreating, setIsCreating] = useState(false);
  const [newName, setNewName] = useState("");
  // Editable name for existing (non-creating) servers. When it differs from
  // `selectedName` on save, the backend rename op runs before save_mcp_server_config.
  const [editName, setEditName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [opencodeWarning, setOpencodeWarning] = useState<string[]>([]);
  // Parts of a rename that did not complete, such as moving the server's
  // source ownership. The rename itself worked, so these are not errors.
  const [renameWarnings, setRenameWarnings] = useState<string[]>([]);
  const [importOpen, setImportOpen] = useState(false);
  const [search, setSearch] = useState("");
  const [bulkDeleting, setBulkDeleting] = useState(false);
  const [bulkProgress, setBulkProgress] = useState<{ done: number; total: number } | null>(null);

  // Inline add state
  const [newArg, setNewArg] = useState("");

  // Validation of the config being edited, and of every stored config (for
  // the warning marker in the list).
  const [validation, setValidation] = useState<McpConfigValidation | null>(null);
  const [saveDespiteErrors, setSaveDespiteErrors] = useState(false);
  const [storedFindings, setStoredFindings] = useState<Record<string, McpConfigValidation>>({});

  // Project servers: server name → id of the only project that can see it,
  // and every project's name by id for the labels.
  const [scopes, setScopes] = useState<Record<string, string>>({});
  const [projectNames, setProjectNames] = useState<Record<string, string>>({});
  // Registered checkouts for the "Limit to one project" picker. A server is
  // limited by the checkout's local_key, so the backend knows which checkout
  // to accept for its id.
  const [checkouts, setCheckouts] = useState<McpCheckout[]>([]);
  // Checkout local_key → the project id whose servers it accepted.
  const [acceptedIds, setAcceptedIds] = useState<Record<string, string>>({});
  const [scopeBusy, setScopeBusy] = useState(false);
  // What each stored server connects to, for its catalogue logo in the list.
  const [connections, setConnections] = useState<Record<string, SavedMcpConnection>>({});
  // Connection status per server: the instant local answer, and the result of
  // the last live check, which wins where both exist.
  const [localStatus, setLocalStatus] = useState<Record<string, McpConnectionStatus>>({});
  const [liveStatus, setLiveStatus] = useState<Record<string, McpConnectionStatus>>({});
  // Servers a live check is probing now, by the id of the run probing them.
  // A run's done event clears only its own servers.
  const [checkingRuns, setCheckingRuns] = useState<Record<number, string[]>>({});
  // Runs whose done event has arrived. A check request can return after its
  // run ended, and its servers must not then wait for a done that came first.
  const finishedRuns = useRef<Set<number>>(new Set());
  const checkingNames: ReadonlySet<string> = new Set(Object.values(checkingRuns).flat());
  // Set once the status events are subscribed. A check started before then
  // could finish unheard.
  const statusListening = useRef(false);
  const [drawerTab, setDrawerTab] = useState<DrawerTab>("projects");
  const reportError = useCallback((message: string) => setError(message), []);


  useEffect(() => {
    // The status effect below starts the first live check.
    loadServers(false);
    if (localStorage.getItem(OPENCODE_WARNING_DISMISSED_KEY) !== "true") {
      checkOpencodeProjects();
    }
  }, []);

  // Live connection checks run in the background and report one server at a
  // time. Subscribe first, then ask for a check, so no result is missed.
  useEffect(() => {
    let active = true;
    const unlisteners: UnlistenFn[] = [];
    const subscribe = async () => {
      const onStatus = await listen<McpConnectionStatusEvent>(MCP_CONNECTION_STATUS_EVENT, ({ payload }) => {
        setLiveStatus((prev) => ({ ...prev, [payload.name]: payload.result }));
        setCheckingRuns((prev) => {
          const next: Record<number, string[]> = {};
          for (const [runId, names] of Object.entries(prev)) {
            next[Number(runId)] = names.filter((name) => name !== payload.name);
          }
          return next;
        });
      });
      const onDone = await listen<McpConnectionStatusDoneEvent>(MCP_CONNECTION_STATUS_DONE_EVENT, ({ payload }) => {
        finishedRuns.current.add(payload.run_id);
        setCheckingRuns((prev) => {
          const next = { ...prev };
          delete next[payload.run_id];
          return next;
        });
      });
      unlisteners.push(onStatus, onDone);
      if (!active) {
        unlisteners.forEach((unlisten) => unlisten());
        return;
      }
      statusListening.current = true;
      await runConnectionCheck(false);
    };
    subscribe().catch((err: unknown) => setError(`Failed to check server connections: ${err}`));
    return () => {
      active = false;
      statusListening.current = false;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, []);

  // When navigated here from another page (e.g. Projects), auto-select the
  // requested server once the list has loaded.
  useEffect(() => {
    if (initialServer && servers.includes(initialServer)) {
      selectServer(initialServer);
      onInitialServerConsumed?.();
    }
  }, [initialServer, servers]);

  /** `recheck` starts a live check of what changed. The first load leaves it
   *  to the status effect, which subscribes to the results first. */
  const loadServers = async (recheck = true) => {
    try {
      const result: string[] = await invoke("list_mcp_server_configs");
      setServers(result.sort());
      setError(null);
    } catch (err: any) {
      setError(`Failed to load servers: ${err}`);
    }
    await loadScopes();
    await loadStoredFindings();
    await loadConnections();
    await loadLocalStatus();
    // A save, rename, delete or import drops that server's live result, so a
    // check now probes only what changed.
    if (recheck && statusListening.current) await runConnectionCheck(false);
  };

  const loadLocalStatus = async () => {
    try {
      setLocalStatus(await invoke<Record<string, McpConnectionStatus>>("list_mcp_server_local_status"));
    } catch (err: unknown) {
      setError(`Failed to read server connection status: ${err}`);
    }
  };

  /** Show the cached live results, and start a background check of what is
   *  missing or stale, or of every remote server when `force` is set. */
  const runConnectionCheck = async (force: boolean) => {
    try {
      const requestedAt = Math.floor(Date.now() / 1000);
      const result = await invoke<McpConnectionCheck>("check_mcp_server_connections", { force });
      setLiveStatus((prev) => mergeLiveStatus(prev, result.statuses, requestedAt));
      const runId = result.run_id;
      if (runId !== null && result.checking.length > 0 && !finishedRuns.current.has(runId)) {
        setCheckingRuns((prev) => ({
          ...prev,
          [runId]: [...new Set([...(prev[runId] ?? []), ...result.checking])],
        }));
      }
    } catch (err: unknown) {
      setError(`Failed to check server connections: ${err}`);
    }
  };

  /** After a sign-in or revoke: that server's live result was dropped, so a
   *  check that is not forced probes it again. */
  const refreshConnectionStatus = () => {
    void loadLocalStatus();
    void runConnectionCheck(false);
  };

  const loadConnections = async () => {
    try {
      setConnections(await invoke<Record<string, SavedMcpConnection>>("list_mcp_server_connections"));
    } catch (err: unknown) {
      setError(`Failed to read server connections: ${err}`);
    }
  };

  const loadScopes = async () => {
    try {
      const [scopeMap, summaries, accepted] = await Promise.all([
        invoke<Record<string, string>>("list_mcp_server_scopes"),
        invoke<McpCheckout[]>("get_project_summaries"),
        invoke<Record<string, string>>("list_accepted_mcp_scope_ids"),
      ]);
      setScopes(scopeMap);
      setAcceptedIds(accepted);
      // Label an id only by a checkout that accepted it, so a copy with the
      // same id never names the server's project.
      const names: Record<string, string> = {};
      for (const summary of summaries) {
        if (summary.id && accepted[summary.local_key] === summary.id) names[summary.id] = summary.name;
      }
      setProjectNames(names);
      setCheckouts(
        summaries
          .filter((summary) => summary.id && summary.local_key)
          .map(({ local_key, id, name, directory, archived }) => ({ local_key, id, name, directory, archived })),
      );
    } catch (err: unknown) {
      setError(`Failed to load project servers: ${err}`);
    }
  };

  /** "Project: <name>" for a project a folder here accepted, or a plain label. */
  const scopeLabel = (projectId: string) =>
    projectNames[projectId] !== undefined
      ? `Project: ${projectNames[projectId]}`
      : "Project: not used on this machine";

  /** `projectName` is a checkout's local_key, or null to make the server global. */
  const changeScope = async (projectName: string | null) => {
    if (!selectedName) return;
    setScopeBusy(true);
    try {
      await invoke("set_mcp_server_scope", { name: selectedName, projectName });
      await loadScopes();
      await selectServer(selectedName);
      setError(null);
    } catch (err: unknown) {
      setError(`Failed to change who can use this server: ${err}`);
    } finally {
      setScopeBusy(false);
    }
  };

  const loadStoredFindings = async () => {
    try {
      setStoredFindings(await validateStoredMcpConfigs());
    } catch (err: unknown) {
      setError(`Failed to check stored server configs: ${err}`);
    }
  };

  // Re-validate as the user edits. Debounced so typing an argument does not
  // call the backend on every keystroke.
  const configToValidate = config ? JSON.stringify(cleanConfig(config)) : null;
  useEffect(() => {
    if (!configToValidate) {
      setValidation(null);
      return;
    }
    let cancelled = false;
    const handle = window.setTimeout(() => {
      validateMcpConfig(JSON.parse(configToValidate) as Record<string, unknown>)
        .then((result) => {
          if (cancelled) return;
          setValidation(result);
          if (!hasMcpConfigErrors(result)) setSaveDespiteErrors(false);
        })
        .catch((err: unknown) => {
          if (!cancelled) setError(`Failed to validate server config: ${err}`);
        });
    }, 200);
    return () => {
      cancelled = true;
      window.clearTimeout(handle);
    };
  }, [configToValidate]);

  const saveBlockedByErrors = hasMcpConfigErrors(validation) && !saveDespiteErrors;
  // The backend refuses these values. Checking here too stops a rename from
  // going through before a save that would then fail. "Save anyway" does not
  // override it, because the backend would still refuse.
  const valuePrefixError = config ? encryptedPrefixError(config) : null;

  const applyDockerFix = async () => {
    if (!config) return;
    try {
      const fixed = await fixMcpDockerArgs(config.command || "", config.args || []);
      updateConfig({ args: fixed });
    } catch (err: unknown) {
      setError(`Failed to fix arguments: ${err}`);
    }
  };

  const switchToRemoteEquivalent = () => {
    const remote = validation?.remote_equivalent;
    if (!config || !remote) return;
    updateConfig({ type: remote.transport, url: remote.url, headers: config.headers || {} });
  };

  const checkOpencodeProjects = async () => {
    try {
      const projectNames: string[] = await invoke("get_projects");
      const affectedProjects: string[] = [];

      for (const name of projectNames) {
        const raw: string = await invoke("read_project", { name });
        const project: Project = JSON.parse(raw);

        // Check if project uses OpenCode and has MCP servers configured
        if (project.agents.includes("opencode") && project.mcp_servers.length > 0) {
          affectedProjects.push(project.name);
        }
      }

      setOpencodeWarning(affectedProjects);
    } catch (err: any) {
      // Silently fail - warning is non-critical
      console.error("Failed to check OpenCode projects:", err);
    }
  };

  const dismissOpencodeWarning = () => {
    localStorage.setItem(OPENCODE_WARNING_DISMISSED_KEY, "true");
    setOpencodeWarning([]);
  };

  const selectServer = async (name: string) => {
    try {
      const raw: string = await invoke("read_mcp_server_config", { name });
      const data = JSON.parse(raw);
      setSelectedName(name);
      setEditName(name);
      const loaded = normalizeConfig(data);
      setConfig(loaded);
      const template = savedUrlTemplate(loaded._url_template, loaded.url || "", KNOWN_URL_TEMPLATES);
      setUrlTemplateValues(template ? readUrlTemplateValues(template, loaded.url || "") : {});
      setDirty(false);
      setIsCreating(false);
      setError(null);
      setRenameWarnings([]);
      resetInlineState();
    } catch (err: any) {
      setError(`Failed to read server: ${err}`);
    }
  };

  const resetInlineState = () => {
    setNewArg("");
  };

  /**
   * Store new token values for a templated URL. An incomplete or invalid set
   * leaves the template itself as the URL, which keeps Authenticate off and
   * never sends a token to a half-typed host.
   */
  const updateUrlTemplateValues = (template: string, values: Record<string, string>) => {
    setUrlTemplateValues(values);
    const filled = fillUrlTemplate(template, values);
    updateConfig({ url: "url" in filled ? filled.url : template, _url_template: template });
  };

  const closeDrawer = () => {
    setSelectedName(null);
    setRenameWarnings([]);
    setConfig(null);
    setDirty(false);
    setIsCreating(false);
    setNewName("");
    setEditName("");
    resetInlineState();
  };

  const updateConfig = (patch: Partial<McpServerConfig>) => {
    if (!config) return;
    setConfig({ ...config, ...patch });
    setDirty(true);
  };

  const handleSave = async () => {
    if (!config) return;
    const trimmedEdit = editName.trim();
    const name = isCreating ? newName.trim() : trimmedEdit;
    if (!name) return;
    if (saveBlockedByErrors || urlTemplateProblem) return;
    if (valuePrefixError) {
      setError(valuePrefixError);
      return;
    }
    let renamed = false;
    try {
      // Rename first when the user changed the name of an existing server.
      // The backend rewrites project + template references and re-syncs, so
      // we only need to save the config under the new name afterwards.
      if (!isCreating && selectedName && name !== selectedName) {
        const warnings = await invoke<string[]>("rename_mcp_server_config", {
          oldName: selectedName,
          newName: name,
        });
        renamed = true;
        setRenameWarnings(warnings);
        // The server now lives under the new name, even if the save below
        // fails, so the editor must not keep pointing at the old one.
        setSelectedName(name);
      }

      await invoke("save_mcp_server_config", {
        name,
        data: JSON.stringify(cleanConfig(config)),
      });
      if (isCreating) {
        trackMcpServerCreated(name);
      } else {
        trackMcpServerUpdated(name);
      }
      setDirty(false);
      setSavedRevision(prev => prev + 1);
      setSaveDespiteErrors(false);
      setSelectedName(name);
      setEditName(name);
      void loadStoredFindings();
      if (isCreating) {
        setIsCreating(false);
        await loadServers();
        setRecentRefresh(prev => prev + 1);
      } else if (name !== (selectedName ?? "")) {
        // Rename path: refresh the list so the sidebar reflects the new name.
        await loadServers();
      }
      setError(null);
    } catch (err: any) {
      // A rename that worked must still show in the sidebar when the save
      // after it fails. The list loads first because a successful load
      // clears the error, and the save error must stay visible.
      if (renamed) await loadServers();
      setError(`Failed to save server: ${err}`);
    }
  };

  /**
   * Save the selected server again under a fresh `<name>-copy` name and open
   * the copy. Re-reads from disk so the copy reflects the saved config, not
   * unsaved edits. An OAuth token is filed under the server's name and URL,
   * so the copy starts unauthorised and can be signed in to a different account.
   * That is the point of the feature (VEL-161).
   */
  const handleDuplicate = async () => {
    if (!selectedName || isCreating || config?._builtin) return;
    const copyName = nextAvailableName(`${selectedName}-copy`, servers);
    try {
      const raw: string = await invoke("read_mcp_server_config", { name: selectedName });
      const source = JSON.parse(raw) as Record<string, unknown>;
      // A copy is user-owned: it must never inherit the built-in lock.
      delete source._builtin;
      // A copy of a project server belongs to the same project.
      const owner = typeof source._project === "string" ? source._project : "";
      delete source._project;
      if (owner) {
        // The backend takes the scope from the stored source server.
        await invoke("duplicate_project_mcp_server", {
          source: selectedName,
          name: copyName,
          data: JSON.stringify(source),
        });
      } else {
        await invoke("save_mcp_server_config", {
          name: copyName,
          data: JSON.stringify(source),
        });
      }
      trackMcpServerCreated(copyName);
      await loadServers();
      setRecentRefresh(prev => prev + 1);
      await selectServer(copyName);
      setError(null);
    } catch (err: any) {
      setError(`Failed to duplicate server: ${err}`);
    }
  };

  const handleDelete = async (name: string, e: React.MouseEvent) => {
    e.stopPropagation();
    const confirmed = await ask(`Delete MCP server "${name}"?`, { title: "Delete Server", kind: "warning" });
    if (!confirmed) return;
    try {
      await invoke("delete_mcp_server_config", { name });
      trackMcpServerDeleted(name);
      selection.deselect([name]);
      if (selectedName === name) closeDrawer();
      await loadServers();
      setError(null);
    } catch (err: any) {
      setError(`Failed to delete server: ${err}`);
    }
  };

  const handleBulkDelete = async () => {
    const targets = servers.filter(name => selection.selectedIds.has(name) && isDeletable(name));
    if (targets.length === 0) return;

    const preview = targets.slice(0, 10).map(t => `• ${t}`).join("\n");
    const overflow = targets.length > 10 ? `\n…and ${targets.length - 10} more.` : "";
    const message = `Delete ${targets.length} MCP server${targets.length === 1 ? "" : "s"}?\n\n${preview}${overflow}\n\nThis cannot be undone.`;
    const confirmed = await ask(message, { title: "Delete MCP Servers", kind: "warning" });
    if (!confirmed) return;

    setBulkDeleting(true);
    setBulkProgress({ done: 0, total: targets.length });
    const failed: { name: string; error: string }[] = [];
    for (let i = 0; i < targets.length; i++) {
      const name = targets[i]!;
      try {
        await invoke("delete_mcp_server_config", { name });
        trackMcpServerDeleted(name);
      } catch (err: any) {
        failed.push({ name, error: String(err) });
      }
      setBulkProgress({ done: i + 1, total: targets.length });
    }

    if (selectedName && targets.includes(selectedName)) {
      closeDrawer();
    }

    await loadServers();
    selection.clearSelection();
    setBulkDeleting(false);
    setBulkProgress(null);
    if (failed.length > 0) {
      const detail = failed.slice(0, 5).map(f => `${f.name}: ${f.error}`).join("\n");
      const more = failed.length > 5 ? `\n…and ${failed.length - 5} more.` : "";
      setError(`Failed to delete ${failed.length} server${failed.length === 1 ? "" : "s"}:\n${detail}${more}`);
    } else {
      setError(null);
    }
  };

  const startCreate = () => {
    setSelectedName(null);
    setConfig(emptyConfig());
    setDirty(true);
    setIsCreating(true);
    setNewName("");
    setEditName("");
    resetInlineState();
  };

  const addArg = () => {
    if (!config || !newArg) return;
    updateConfig({ args: [...(config.args || []), newArg] });
    setNewArg("");
  };

  const removeArg = (idx: number) => {
    if (!config) return;
    updateConfig({ args: (config.args || []).filter((_, i) => i !== idx) });
  };

  const setTransport = (type: TransportType) => {
    if (!config) return;
    setConfig({
      ...config,
      type,
      ...(type === "stdio"
        ? { command: config.command || "", args: config.args || [], cwd: config.cwd || "" }
        : { url: config.url || "", headers: config.headers || {} }),
    });
    setDirty(true);
  };

  const isStdio = config?.type === "stdio";
  const githubRepo = parseGitHubRepo(config?._author?.repository_url);
  /** Server was installed from the MCP Directory or is built-in — lock core settings. */
  const isManaged = (!!config?._author && !githubRepo) || !!config?._builtin;
  /** Built-in server (e.g. Automatic itself) — lock everything including delete. */
  const isBuiltin = !!config?._builtin;
  /** A catalogue server whose URL differs per account. Its URL is built from
   *  the token fields, which stay editable although the server is managed. */
  const urlTemplate = config && !isStdio && isManaged && !isBuiltin
    ? savedUrlTemplate(config._url_template, config.url || "", KNOWN_URL_TEMPLATES)
    : null;
  /** Why the token values cannot be saved yet. A save would otherwise write
   *  the raw template over a working URL. */
  const urlTemplateProblem = (() => {
    if (!urlTemplate) return null;
    const filled = fillUrlTemplate(urlTemplate, urlTemplateValues);
    return "problem" in filled ? filled.problem : null;
  })();
  /** True when a templated server's URL is not the one its token fields build,
   *  for example after a hand edit or an edit from another source. The fields
   *  cannot show that URL, so OAuth must not use it. */
  const urlTemplateMismatch = (() => {
    if (!urlTemplate) return false;
    const filled = fillUrlTemplate(urlTemplate, urlTemplateValues);
    return !("url" in filled && filled.url === config?.url);
  })();
  /** The URL OAuth may use: none while it holds a placeholder or does not
   *  match the token fields. */
  const authUrl =
    urlTemplateMismatch || urlTemplateTokens(config?.url || "").length > 0 ? "" : config?.url || "";

  /** The Discover entry this server was installed from, matched on what it connects to. */
  const catalogueEntry = config && !isCreating && selectedName ? matchDiscoverEntry(selectedName, config) : null;
  /** Built-in servers and new ones have nothing to show on the Projects tab. */
  const showTabs = !isCreating && !isBuiltin && !!selectedName;
  const activeTab: DrawerTab = showTabs ? drawerTab : "connection";

  const searchLower = search.trim().toLowerCase();
  const filteredServers = servers.filter(name => !searchLower || name.toLowerCase().includes(searchLower));

  const selection = useBulkSelection(filteredServers, name => name, isDeletable);
  const drawerOpen = !!config;

  const renderTableRow = (name: string) => {
    const isRowSelected = selection.isSelected(name);
    const isFocused = selectedName === name && !isCreating;
    const deletable = isDeletable(name);
    const rowConnection = connections[name];
    const rowEntry = rowConnection ? matchDiscoverEntry(name, rowConnection) : null;
    return (
      <tr
        key={name}
        onClick={() => selectServer(name)}
        className={`group cursor-pointer border-b border-border-strong/20 last:border-b-0 transition-colors ${UI2_ROW} ${
          isFocused ? `bg-bg-sidebar/60 ${UI2_ROW_ON}` : `hover:bg-bg-input/70 ${UI2_ROW_OFF}`
        }`}
      >
        <td className="px-3 py-2 w-9" onClick={(e) => e.stopPropagation()}>
          {deletable ? (
            <input
              type="checkbox"
              checked={isRowSelected}
              onChange={() => selection.toggleSelected(name)}
              aria-label={`Select ${name}`}
              className="cursor-pointer accent-brand"
            />
          ) : (
            <LockCell tooltip="Built-in server — cannot be deleted." />
          )}
        </td>
        <td className="px-3 py-2 w-11">
          {rowEntry ? (
            <McpServerIcon icon={rowEntry.icon} title={rowEntry.title} size={32} />
          ) : (
            <div className={`${ICONS.mcp.iconBox} ${UI2_ROW_ICON}`}>
              <Server size={15} className={ICONS.mcp.iconColor} />
            </div>
          )}
        </td>
        <td className="px-3 py-2 min-w-0">
          <div className="flex items-center gap-2 min-w-0">
            <span className="text-[13px] font-medium text-text-base truncate">{name}</span>
            {storedFindings[name] && storedFindings[name]!.findings.some((f) => f.severity !== "info") && (
              <span
                className={`shrink-0 ${hasMcpConfigErrors(storedFindings[name]!) ? "text-danger ui2:text-danger-text" : "text-warning ui2:text-warning-text"}`}
                title={storedFindings[name]!.findings
                  .filter((f) => f.severity !== "info")
                  .map((f) => f.message.replace(/`/g, ""))
                  .join("\n")}
              >
                <AlertTriangle size={13} />
              </span>
            )}
            <McpConnectionBadge
              status={liveStatus[name] ?? localStatus[name]}
              checking={checkingNames.has(name)}
            />
            {recentIds.has(name) && (
              <span className={`shrink-0 px-1.5 py-0.5 rounded bg-brand/15 text-brand text-[9px] font-semibold uppercase tracking-wider ${UI2_NEW_MARK}`}>New</span>
            )}
            {scopes[name] !== undefined && (
              <span
                className={`shrink-0 px-1.5 py-0.5 rounded-full border border-brand/30 bg-brand/10 text-brand text-[10px] font-medium leading-none truncate max-w-[180px] ${UI2_PLAIN_PILL}`}
                title="Only this project can see this server"
              >
                {scopeLabel(scopes[name]!)}
              </span>
            )}
          </div>
        </td>
        <td className="px-3 py-2 w-16 text-right" onClick={(e) => e.stopPropagation()}>
          {deletable ? (
            <button
              onClick={(e) => handleDelete(name, e)}
              className="opacity-0 group-hover:opacity-100 p-1 text-text-muted hover:text-danger rounded transition-all"
              title="Delete server"
            >
              <X size={13} />
            </button>
          ) : null}
        </td>
      </tr>
    );
  };

  return (
    <div className="flex h-full w-full flex-col bg-bg-base">

      {/* ── Top Toolbar ──────────────────────────────────────────────────── */}
      <div className={`shrink-0 border-b border-border-strong/40 bg-bg-input/40 ${UI2_TOOLBAR}`}>
        <div className={`flex items-center justify-between px-4 pt-3 pb-2 gap-3 ${UI2_TOOLBAR_ROW}`}>
          <span className={`text-[11px] font-semibold text-text-muted tracking-wider uppercase ${UI2_PAGE_TITLE}`}>
            MCP Servers
          </span>

          <div className="flex items-center gap-2 shrink-0">
            <div className="relative">
              <Search size={12} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-text-muted pointer-events-none" />
              <input
                type="text"
                placeholder="Search servers…"
                value={search}
                onChange={e => setSearch(e.target.value)}
                className={`w-56 h-7 pl-7 pr-7 rounded-md bg-bg-input border border-border-strong/50 hover:border-border-strong focus:outline-none focus:ring-1 focus:ring-brand/60 focus:border-brand/60 text-[12px] text-text-base placeholder-text-muted/60 transition-colors ${UI2_SEARCH}`}
              />
              {search && (
                <button
                  onClick={() => setSearch("")}
                  className="absolute right-2 top-1/2 -translate-y-1/2 text-text-muted hover:text-text-base transition-colors"
                >
                  <X size={11} />
                </button>
              )}
            </div>

            <button
              onClick={() => {
                void loadLocalStatus();
                void runConnectionCheck(true);
              }}
              disabled={checkingNames.size > 0}
              className={`flex items-center gap-1.5 h-7 px-2.5 rounded-md border border-border-strong/50 bg-bg-input hover:bg-bg-sidebar text-[12px] text-text-base transition-colors disabled:opacity-50 ${UI2_BUTTON}`}
              title="Check the connection and sign-in status of every remote server"
            >
              <RefreshCw size={12} className={checkingNames.size > 0 ? "animate-spin" : ""} /> Check now
            </button>

            <button
              onClick={() => setImportOpen(true)}
              className={`flex items-center gap-1.5 h-7 px-2.5 rounded-md border border-border-strong/50 bg-bg-input hover:bg-bg-sidebar text-[12px] text-text-base transition-colors ${UI2_BUTTON}`}
              title="Import MCP Server from JSON"
            >
              <ClipboardPaste size={12} /> Import
            </button>

            <button
              onClick={startCreate}
              className={`flex items-center gap-1.5 h-7 px-2.5 rounded-md bg-brand hover:bg-brand-hover text-white text-[12px] font-medium transition-colors ${UI2_PRIMARY_BUTTON}`}
              title="New Server"
            >
              <Plus size={12} /> New Server
            </button>
          </div>
        </div>

        {/* Selection action bar — appears whenever anything is selected */}
        {selection.totalSelected > 0 && (
          <div className="flex items-center justify-between px-4 py-2 border-t border-border-strong/30 bg-brand/5">
            <span className="text-[12px] text-text-base">
              {selection.totalSelected} server{selection.totalSelected === 1 ? "" : "s"} selected
              {bulkProgress && (
                <span className="ml-2 text-text-muted">
                  · Deleting {bulkProgress.done}/{bulkProgress.total}…
                </span>
              )}
            </span>
            <div className="flex items-center gap-2">
              <button
                onClick={selection.clearSelection}
                disabled={bulkDeleting}
                className="h-7 px-2.5 rounded-md text-[12px] text-text-muted hover:text-text-base hover:bg-bg-sidebar transition-colors disabled:opacity-50"
              >
                Clear selection
              </button>
              <button
                onClick={handleBulkDelete}
                disabled={bulkDeleting}
                className="flex items-center gap-1.5 h-7 px-2.5 rounded-md bg-danger/90 hover:bg-danger text-white text-[12px] font-medium transition-colors disabled:opacity-50 disabled:cursor-wait"
              >
                <X size={12} /> Delete selected
              </button>
            </div>
          </div>
        )}
      </div>

      {/* Error + OpenCode banners */}
      {error && (
        <div className="bg-red-500/10 text-red-400 p-3 text-[13px] border-b border-red-500/20 flex items-center justify-between shrink-0 ui2:text-danger-text">
          {error}
          <button onClick={() => setError(null)}>
            <X size={14} />
          </button>
        </div>
      )}

      {renameWarnings.length > 0 && (
        <div className="bg-amber-500/10 text-amber-400 p-3 text-[13px] border-b border-amber-500/20 flex items-start gap-3 shrink-0 ui2:text-warning-text">
          <AlertTriangle size={16} className="flex-shrink-0 mt-0.5" />
          <div className="flex-1 whitespace-pre-wrap">{renameWarnings.join("\n")}</div>
          <button type="button" aria-label="Dismiss" onClick={() => setRenameWarnings([])}>
            <X size={14} />
          </button>
        </div>
      )}

      {opencodeWarning.length > 0 && (
        <div className="bg-amber-500/10 text-amber-400 p-3 text-[13px] border-b border-amber-500/20 flex items-start gap-3 shrink-0 ui2:text-warning-text">
          <AlertTriangle size={16} className="flex-shrink-0 mt-0.5" />
          <div className="flex-1">
            <div className="font-medium mb-1">OpenCode Restart Required for New MCP Servers</div>
            <div className="text-[12px] text-amber-300/90 leading-relaxed ui2:text-warning-text">
              The following project{opencodeWarning.length > 1 ? 's are' : ' is'} using OpenCode with MCP servers configured: <span className="font-medium">{opencodeWarning.join(", ")}</span>.
              OpenCode requires a restart to pick up new MCP servers. After syncing, restart OpenCode for any newly added servers to become available.
            </div>
          </div>
          <button onClick={dismissOpencodeWarning} className="text-amber-300 hover:text-amber-200 ui2:text-warning-text ui2:hover:text-warning-text">
            <X size={14} />
          </button>
        </div>
      )}

      {/* ── Table ────────────────────────────────────────────────────────── */}
      <AssetTable
        items={filteredServers}
        getId={name => name}
        isEmpty={servers.length === 0}
        emptyState={
          <>
            <div className={`w-14 h-14 mx-auto mb-5 rounded-2xl bg-icon-mcp/12 border border-icon-mcp/20 flex items-center justify-center ${UI2_EMPTY_ICON}`}>
              <Server size={22} className={ICONS.mcp.iconColor} strokeWidth={1.5} />
            </div>
            <h2 className="text-[15px] font-medium text-text-base mb-2">No MCP servers yet</h2>
            <p className="text-[13px] text-text-muted leading-relaxed max-w-xs mb-6">
              Configure Model Context Protocol servers that give your agents access to filesystems,
              databases, and developer tools. Add your own or browse ready-made servers in Discover,
              then assign them to projects.
            </p>
            <div className="flex items-center gap-3">
              <button
                onClick={startCreate}
                className="flex items-center gap-2 px-4 py-2 bg-brand hover:bg-brand-hover text-white rounded-lg text-[13px] font-medium transition-colors"
              >
                <Plus size={14} /> New Server
              </button>
              {onBrowseDiscover && (
                <button
                  onClick={onBrowseDiscover}
                  className="flex items-center gap-2 px-4 py-2 bg-bg-sidebar hover:bg-surface-hover border border-border-strong text-text-base rounded-lg text-[13px] font-medium transition-colors"
                >
                  <Compass size={14} /> Browse servers
                </button>
              )}
            </div>
          </>
        }
        noMatchState={
          <p className="text-[13px] text-text-muted">
            {searchLower ? `No servers match "${search}".` : "No servers configured."}
          </p>
        }
        columns={[
          { key: "icon", header: "", className: "w-11" },
          { key: "name", header: "Name" },
          { key: "actions", header: "", className: "w-16" },
        ]}
        renderRow={renderTableRow}
        selection={{
          allSelected: selection.allSelected,
          someSelected: selection.someSelected,
          disabled: selection.deletableItems.length === 0,
          onToggleAll: selection.toggleSelectAllVisible,
          ariaLabel: "Select all visible deletable servers",
        }}
        recentIds={recentIds}
      />

      {/* ── Drawer ───────────────────────────────────────────────────────── */}
      <AssetDrawer open={drawerOpen} onClose={closeDrawer} isEditing={dirty}>
        {config && (
          <div className="flex-1 flex flex-col h-full min-h-0">
            {/* Header */}
            <div className={`h-11 pl-6 pr-10 border-b border-surface flex justify-between items-center shrink-0 ${UI2_DRAWER_HEADER}`}>
              <div className="flex items-center gap-3">
                {catalogueEntry ? (
                  <McpServerIcon icon={catalogueEntry.icon} title={catalogueEntry.title} size={18} />
                ) : (
                  <Server size={14} className={`${ICONS.mcp.iconColor} ui2:hidden`} />
                )}
                {isCreating ? (
                  <input
                    type="text"
                    placeholder="server-name (no spaces/slashes)"
                    value={newName}
                    onChange={(e) => setNewName(e.target.value)}
                    autoCapitalize="none"
                    autoCorrect="off"
                    spellCheck={false}
                    autoFocus
                    className={`bg-transparent border-none outline-none text-[14px] font-medium text-text-base placeholder-text-muted/50 w-64 ${UI2_DRAWER_TITLE}`}
                  />
                ) : isBuiltin ? (
                  <h3 className={`text-[14px] font-medium text-text-base ${UI2_DRAWER_TITLE}`}>{selectedName}</h3>
                ) : (
                  <input
                    type="text"
                    value={editName}
                    onChange={(e) => {
                      setEditName(e.target.value);
                      setDirty(true);
                    }}
                    autoCapitalize="none"
                    autoCorrect="off"
                    spellCheck={false}
                    aria-label="MCP server name"
                    className={`bg-transparent border-none outline-none text-[14px] font-medium text-text-base placeholder-text-muted/50 w-64 ${UI2_DRAWER_TITLE}`}
                  />
                )}
              </div>

              <div className="flex items-center gap-2">
                {isBuiltin && <BuiltInBadge />}
                {!isCreating && !isBuiltin && !dirty && selectedName && (
                  <button
                    onClick={handleDuplicate}
                    className={`flex items-center gap-1.5 px-3 py-1.5 hover:bg-bg-sidebar text-text-muted hover:text-text-base rounded text-[12px] font-medium transition-colors ${UI2_QUIET_BUTTON}`}
                    title="Save a copy under a new name. The copy has no OAuth token, so it can be authorised against a different account."
                  >
                    <Copy size={12} /> Duplicate
                  </button>
                )}
                {dirty && !isBuiltin && (
                  <button
                    onClick={handleSave}
                    disabled={
                      (isCreating && !newName.trim()) ||
                      (!isCreating && !editName.trim()) ||
                      saveBlockedByErrors ||
                      !!urlTemplateProblem ||
                      valuePrefixError !== null
                    }
                    title={
                      valuePrefixError ??
                      urlTemplateProblem ??
                      (saveBlockedByErrors ? "Fix the errors under Arguments, or tick \"Save anyway\"." : undefined)
                    }
                    className={`flex items-center gap-1.5 px-3 py-1.5 bg-brand hover:bg-brand-hover text-white rounded text-[12px] font-medium transition-colors disabled:opacity-50 disabled:cursor-not-allowed shadow-sm ${UI2_PRIMARY_BUTTON}`}
                  >
                    <Check size={12} /> Save
                  </button>
                )}
              </div>
            </div>

            {/* Body */}
            <div className="flex-1 overflow-y-auto p-6 custom-scrollbar">
              <div className="max-w-2xl space-y-8">

                {/* Beta notice — library servers only */}
                {isManaged && (
                  <div className="flex items-start gap-3 px-4 py-3 rounded-lg bg-warning/10 border border-warning/20">
                    <Info size={15} className="flex-shrink-0 mt-0.5 text-warning ui2:text-warning-text" />
                    <p className="text-[12px] leading-relaxed text-warning/80 ui2:text-warning-text">
                      <span className="font-semibold text-warning ui2:text-warning-text">MCP configuration and authorisation is in beta.</span>{" "}
                      Some settings may change and certain authentication flows are not yet fully supported.
                    </p>
                  </div>
                )}

                {/* Catalogue entry, or the author for other servers */}
                <section className="pb-2 border-b border-border-strong/40 ui2:border-line">
                  {catalogueEntry && !isBuiltin ? (
                    <McpCatalogueCard entry={catalogueEntry} onViewInDiscover={onNavigateToDiscoverMcp} />
                  ) : (
                    (() => {
                      const descriptor: AuthorDescriptor = isBuiltin
                        ? { type: "provider", name: "Automatic", url: "https://automatic.sh" }
                        : githubRepo
                        ? { type: "github", repo: githubRepo, url: config._author?.repository_url }
                        : config._author
                        ? { type: "provider", name: config._author.name, url: config._author.url ?? config._author.repository_url }
                        : { type: "local" };
                      return <AuthorSection descriptor={descriptor} />;
                    })()
                  )}
                </section>

                {showTabs && (
                  <div role="tablist" aria-label="Server details" className="flex gap-1 border-b border-border-strong/40 ui2:border-line">
                    {([
                      { id: "projects", label: "Projects" },
                      { id: "connection", label: "Connection details" },
                    ] as const).map((tab) => (
                      <button
                        key={tab.id}
                        role="tab"
                        aria-selected={activeTab === tab.id}
                        onClick={() => setDrawerTab(tab.id)}
                        className={`px-4 py-2.5 text-[12px] font-medium border-b-2 -mb-[1px] transition-colors ${
                          activeTab === tab.id
                            ? "border-icon-mcp text-text-base"
                            : "border-transparent text-text-muted hover:text-text-base"
                        }`}
                      >
                        {tab.label}
                      </button>
                    ))}
                  </div>
                )}

                {activeTab === "projects" && selectedName && (
                  <McpServerProjectsTab
                    serverName={selectedName}
                    scopes={scopes}
                    projectNames={projectNames}
                    checkouts={checkouts}
                    acceptedIds={acceptedIds}
                    scopeBusy={scopeBusy}
                    dirty={dirty}
                    onChangeScope={changeScope}
                    onError={reportError}
                  />
                )}

                {activeTab === "connection" && (
                <>
                {/* Transport Type + Enabled */}
                <section>
                  <div className="flex items-center justify-between mb-2">
                    <label className={`text-[11px] font-semibold text-text-muted tracking-wider uppercase ${UI2_HEADING}`}>
                      Type
                    </label>
                    <div className="flex items-center gap-2">
                      <span
                        className={`text-[12px] font-medium transition-colors ${
                          config.enabled !== false ? "text-success ui2:text-success-text" : "text-text-muted"
                        } ${isBuiltin ? "opacity-60 ui2:opacity-100" : ""}`}
                      >
                        {config.enabled !== false ? "Enabled" : "Disabled"}
                      </span>
                      <button
                        role="switch"
                        aria-checked={config.enabled !== false}
                        onClick={() => !isBuiltin && updateConfig({ enabled: !config.enabled })}
                        disabled={isBuiltin}
                        title={isBuiltin ? "Built-in server — always enabled" : config.enabled !== false ? "Click to disable" : "Click to enable"}
                        className={`relative flex-shrink-0 w-9 h-5 rounded-full transition-colors focus:outline-none focus:ring-1 focus:ring-brand/60 ${
                          config.enabled !== false ? "bg-success" : "bg-surface-active"
                        } ${isBuiltin ? "opacity-60 ui2:opacity-80 cursor-not-allowed" : ""}`}
                      >
                        <span
                          className={`absolute top-0.5 w-4 h-4 rounded-full bg-white shadow transition-all ${
                            config.enabled !== false ? "left-[18px]" : "left-0.5"
                          }`}
                        />
                      </button>
                    </div>
                  </div>
                  <div role="tablist" aria-label="Transport type" className={`inline-flex gap-1 p-1 bg-bg-sidebar rounded-lg ${UI2_TABS}`}>
                    <button
                      role="tab"
                      aria-selected={isStdio}
                      onClick={() => !isManaged && setTransport("stdio")}
                      disabled={isManaged}
                      className={`px-3 py-1.5 rounded-md text-[12px] font-medium transition-colors ${
                        isStdio
                          ? `bg-bg-base text-text-base shadow-sm ${UI2_TAB_ON} ui2:shadow-none`
                          : `text-text-muted hover:text-text-base ${UI2_TAB_OFF}`
                      } ${isManaged ? "cursor-not-allowed" : ""} ${isManaged && !isStdio ? "opacity-60 ui2:opacity-100" : ""}`}
                    >
                      Local
                    </button>
                    <button
                      role="tab"
                      aria-selected={!isStdio}
                      onClick={() => !isManaged && setTransport(config.type === "sse" ? "sse" : "http")}
                      disabled={isManaged}
                      className={`px-3 py-1.5 rounded-md text-[12px] font-medium transition-colors ${
                        !isStdio
                          ? `bg-bg-base text-text-base shadow-sm ${UI2_TAB_ON} ui2:shadow-none`
                          : `text-text-muted hover:text-text-base ${UI2_TAB_OFF}`
                      } ${isManaged ? "cursor-not-allowed" : ""} ${isManaged && isStdio ? "opacity-60 ui2:opacity-100" : ""}`}
                    >
                      Remote
                    </button>
                  </div>
                  <p className="mt-1.5 text-[11px] text-text-muted">
                    {isStdio
                      ? "Launches a local process and communicates via stdin/stdout."
                      : "Connects to a remote MCP server over HTTP."}
                  </p>
                </section>

                {/* HTTP vs SSE sub-option for remote */}
                {!isStdio && (
                  <section>
                    <label className={`block text-[11px] font-semibold text-text-muted tracking-wider uppercase mb-2 ${UI2_HEADING}`}>
                      Transport Protocol
                    </label>
                    <div role="tablist" aria-label="Transport protocol" className={`inline-flex gap-1 p-1 bg-bg-sidebar rounded-lg ${UI2_TABS}`}>
                      <button
                        role="tab"
                        aria-selected={config.type === "http"}
                        onClick={() => !isManaged && setTransport("http")}
                        disabled={isManaged}
                        className={`px-3 py-1.5 rounded-md text-[12px] font-medium transition-colors ${
                          config.type === "http"
                            ? `bg-bg-base text-text-base shadow-sm ${UI2_TAB_ON} ui2:shadow-none`
                            : `text-text-muted hover:text-text-base ${UI2_TAB_OFF}`
                        } ${isManaged ? "cursor-not-allowed" : ""} ${isManaged && config.type !== "http" ? "opacity-60 ui2:opacity-100" : ""}`}
                      >
                        Streamable HTTP
                      </button>
                      <button
                        role="tab"
                        aria-selected={config.type === "sse"}
                        onClick={() => !isManaged && setTransport("sse")}
                        disabled={isManaged}
                        className={`px-3 py-1.5 rounded-md text-[12px] font-medium transition-colors ${
                          config.type === "sse"
                            ? `bg-bg-base text-text-base shadow-sm ${UI2_TAB_ON} ui2:shadow-none`
                            : `text-text-muted hover:text-text-base ${UI2_TAB_OFF}`
                        } ${isManaged ? "cursor-not-allowed" : ""} ${isManaged && config.type !== "sse" ? "opacity-60 ui2:opacity-100" : ""}`}
                      >
                        SSE (legacy)
                      </button>
                    </div>
                  </section>
                )}

                {/* ── stdio fields ────────────────────────────────────────── */}
                {isStdio && (
                  <>
                    <section>
                      <label className={`block text-[11px] font-semibold text-text-muted tracking-wider uppercase mb-2 ${UI2_HEADING}`}>
                        <span className="flex items-center gap-1.5">
                          <Terminal size={12} /> Command
                        </span>
                      </label>
                      <input
                        type="text"
                        value={config.command || ""}
                        onChange={(e) => !isManaged && updateConfig({ command: e.target.value })}
                        autoCapitalize="none"
                        autoCorrect="off"
                        spellCheck={false}
                        readOnly={isManaged}
                        placeholder="e.g. npx, node, /usr/local/bin/mcp-server"
                        className={`${inputClass} ${isManaged ? "opacity-60 ui2:opacity-80 cursor-not-allowed" : ""}`}
                      />
                      <CommandDependencyWarning command={config.command || ""} />
                    </section>

                    <section>
                      <label className={`block text-[11px] font-semibold text-text-muted tracking-wider uppercase mb-2 ${UI2_HEADING}`}>
                        Arguments
                      </label>
                      {(config.args || []).length > 0 && (
                      <ul className="space-y-1 mb-2">
                        {(config.args || []).map((arg, i) => (
                          <li
                            key={i}
                            className={`group flex items-center justify-between px-3 py-1.5 bg-bg-input rounded-md border border-border-strong/40 text-[13px] text-text-base font-mono ${UI2_BOX} ${isManaged ? "opacity-60 ui2:opacity-80" : ""}`}
                          >
                            <span className="truncate">{arg}</span>
                            {!isManaged && (
                              <button
                                onClick={() => removeArg(i)}
                                className="text-text-muted hover:text-danger opacity-0 group-hover:opacity-100 transition-all flex-shrink-0 ml-2"
                              >
                                <Trash2 size={12} />
                              </button>
                            )}
                          </li>
                        ))}
                      </ul>
                      )}
                      {!isManaged && (
                      <div className="flex gap-2">
                        <input
                          type="text"
                          value={newArg}
                          onChange={(e) => setNewArg(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter" && newArg) {
                              e.preventDefault();
                              addArg();
                            }
                          }}
                          placeholder="Add argument..."
                          className={smallInputClass}
                        />
                        <button onClick={addArg} disabled={!newArg} className={addBtnClass}>
                          Add
                        </button>
                      </div>
                      )}
                      {validation && (
                        <>
                          <McpConfigFindings findings={validation.findings} />
                          {validation.can_fix && (
                            <button
                              onClick={applyDockerFix}
                              className={`mt-2 text-[11px] font-medium text-brand hover:text-brand-hover border border-brand/40 rounded px-2 py-1 transition-colors ${UI2_ROW_BUTTON} ui2:text-text-base`}
                            >
                              Add <code className="font-mono">-i</code> and <code className="font-mono">--rm</code>
                            </button>
                          )}
                          {validation.remote_equivalent && (
                            <div className={`mt-3 px-3 py-2 rounded-md bg-bg-input border border-border-strong/40 text-[11px] text-text-muted leading-relaxed ${UI2_BOX}`}>
                              <p>
                                {validation.remote_equivalent.title} runs an official remote server at{" "}
                                <code className="font-mono text-text-base">{validation.remote_equivalent.url}</code>.
                                It needs no Docker. After switching, sign in under OAuth Authentication, or add an{" "}
                                <code className="font-mono">{validation.remote_equivalent.auth_header}</code> header.
                                Header values are never written to agent config files.
                              </p>
                              <button
                                onClick={switchToRemoteEquivalent}
                                className={`mt-2 text-[11px] font-medium text-brand hover:text-brand-hover border border-brand/40 rounded px-2 py-1 transition-colors ${UI2_ROW_BUTTON} ui2:text-text-base`}
                              >
                                Switch to Remote
                              </button>
                            </div>
                          )}
                          {hasMcpConfigErrors(validation) && (
                            <label className="mt-3 flex items-center gap-2 text-[11px] text-text-muted cursor-pointer">
                              <input
                                type="checkbox"
                                checked={saveDespiteErrors}
                                onChange={(e) => setSaveDespiteErrors(e.target.checked)}
                                className="cursor-pointer accent-brand"
                              />
                              Save anyway. Automatic will not sync this server to agents until the errors are fixed.
                            </label>
                          )}
                        </>
                      )}
                    </section>

                    {(!isManaged || config.cwd) && (
                    <section>
                      <label className={`block text-[11px] font-semibold text-text-muted tracking-wider uppercase mb-2 ${UI2_HEADING}`}>
                        Working Directory
                      </label>
                      <input
                        type="text"
                        value={config.cwd || ""}
                        onChange={(e) => !isManaged && updateConfig({ cwd: e.target.value })}
                        readOnly={isManaged}
                        placeholder="Optional — defaults to system default"
                        className={`${inputClass} ${isManaged ? "opacity-60 ui2:opacity-80 cursor-not-allowed" : ""}`}
                      />
                    </section>
                    )}

                  </>
                )}

                {/* ── Environment Variables — stdio always; remote when env keys exist ── */}
                {(isStdio || Object.keys(config.env || {}).length > 0) && (
                  <section>
                    <label className={`block text-[11px] font-semibold text-text-muted tracking-wider uppercase mb-2 ${UI2_HEADING}`}>
                      <span className="flex items-center gap-1.5">
                        <Variable size={12} /> Environment Variables
                      </span>
                    </label>
                    <KvEditor
                      entries={config.env || {}}
                      onChange={(updated) => updateConfig({ env: updated })}
                      keyPlaceholder="KEY"
                      valuePlaceholder="value"
                      colorKey
                      maskValue
                    />
                    {encryptedPrefixError({ env: config.env }) && (
                      <p className="mt-2 text-[11px] text-danger ui2:text-danger-text">
                        {encryptedPrefixError({ env: config.env })}
                      </p>
                    )}
                    <p className="mt-2 text-[11px] text-text-muted leading-relaxed">
                      Values are encrypted on this machine and added when an agent starts the server.
                      They are never written to your project. Leave a value empty to read it from your
                      shell instead.
                    </p>
                    {(() => {
                      const links = tokenLinksFor(catalogueEntry, config.env || {});
                      if (links.length === 0) return null;
                      return (
                        <div className="mt-2 flex flex-col gap-1">
                          {links.map((l) => (
                            <a
                              key={l.name}
                              href={l.url}
                              target="_blank"
                              rel="noopener noreferrer"
                              onClick={handleExternalLinkClick(l.url)}
                              className={`inline-flex items-center gap-1 text-[11px] text-brand hover:text-brand-hover w-fit ${UI2_LINK}`}
                            >
                              {l.label} for <code className="font-mono">{l.name}</code>
                              <ExternalLink size={10} />
                            </a>
                          ))}
                        </div>
                      );
                    })()}
                  </section>
                )}

                {/* ── http/sse fields ─────────────────────────────────────── */}
                {!isStdio && (
                  <>
                    <section>
                      <label className={`block text-[11px] font-semibold text-text-muted tracking-wider uppercase mb-2 ${UI2_HEADING}`}>
                        <span className="flex items-center gap-1.5">
                          <Globe size={12} /> URL
                        </span>
                      </label>
                      {urlTemplate ? (
                        <UrlTemplateFields
                          template={urlTemplate}
                          values={urlTemplateValues}
                          onChange={(values) => updateUrlTemplateValues(urlTemplate, values)}
                          inputClassName={inputClass}
                          showMissing
                        />
                      ) : (
                        <input
                          type="text"
                          value={config.url || ""}
                          onChange={(e) => !isManaged && updateConfig({ url: e.target.value })}
                          readOnly={isManaged}
                          placeholder={
                            config.type === "sse"
                              ? "https://example.com/sse"
                              : "https://example.com/mcp"
                          }
                          className={`${inputClass} ${isManaged ? "opacity-60 ui2:opacity-80 cursor-not-allowed" : ""}`}
                        />
                      )}
                      {urlTemplateMismatch && config.url && config.url !== urlTemplate && (
                        <p className="mt-2 text-[11px] text-warning break-all ui2:text-warning-text">
                          The saved address <code className="font-mono">{config.url}</code> does not match
                          this server's catalogue address. Enter your account name to replace it.
                        </p>
                      )}
                    </section>

                    {(!isManaged || Object.keys(config.headers || {}).length > 0) && (
                    <section>
                      <label className={`block text-[11px] font-semibold text-text-muted tracking-wider uppercase mb-2 ${UI2_HEADING}`}>
                        HTTP Headers
                      </label>
                      <KvEditor
                        entries={config.headers || {}}
                        onChange={(updated) => updateConfig({ headers: updated })}
                        readOnly={isManaged}
                        keyPlaceholder="Header-Name"
                        valuePlaceholder="value"
                        colorKey
                      />
                      {encryptedPrefixError({ headers: config.headers }) && (
                        <p className="mt-2 text-[11px] text-danger ui2:text-danger-text">
                          {encryptedPrefixError({ headers: config.headers })}
                        </p>
                      )}
                      <p className="mt-2 text-[11px] text-text-muted leading-relaxed">
                        Values are encrypted on this machine and added when an agent connects. They are
                        never written to your project.
                      </p>
                      {headerEnvReferences(config.headers || {}).length > 0 && (
                        <p className="mt-2 text-[11px] text-text-muted leading-relaxed">
                          Set{" "}
                          {headerEnvReferences(config.headers || {}).map((name, i) => (
                            <span key={name}>
                              {i > 0 && ", "}
                              <code className="font-mono">{name}</code>
                            </span>
                          ))}{" "}
                          in your shell environment. Each agent reads it when it starts.
                        </p>
                      )}
                    </section>
                    )}

                    {/* OAuth Authentication — only for servers with no env-var-based auth */}
                    {Object.keys(config.env || {}).length === 0 && (
                      <OAuthSection
                        key={selectedName || ""}
                        serverName={selectedName || ""}
                        url={authUrl}
                        offerSignIn={!hasAuthorizationHeader(config.headers || {})}
                        dirty={dirty}
                        savedRevision={savedRevision}
                        onCredentialsChanged={refreshConnectionStatus}
                      />
                    )}
                  </>
                )}

                {/* ── Timeout (common) ────────────────────────────────────── */}
                {(!isManaged || config.timeout) && (
                <section>
                  <label className={`block text-[11px] font-semibold text-text-muted tracking-wider uppercase mb-2 ${UI2_HEADING}`}>
                    Timeout (ms)
                  </label>
                  <input
                    type="number"
                    value={config.timeout ?? ""}
                    onChange={(e) =>
                      !isManaged && updateConfig({
                        timeout: e.target.value ? parseInt(e.target.value, 10) : undefined,
                      })
                    }
                    readOnly={isManaged}
                    placeholder="Optional — e.g. 5000"
                    className={`w-48 bg-bg-input border border-border-strong/40 hover:border-border-strong focus:border-brand rounded-md px-3 py-2 text-[13px] text-text-base placeholder-text-muted/40 outline-none font-mono transition-colors ${UI2_FIELD} ${isManaged ? "opacity-60 ui2:opacity-80 cursor-not-allowed" : ""}`}
                  />
                </section>
                )}
                </>
                )}
              </div>
            </div>
          </div>
        )}
      </AssetDrawer>

      <McpServerImportDialog
        isOpen={importOpen}
        existingNames={servers}
        onClose={() => setImportOpen(false)}
        onImported={async (names) => {
          await loadServers();
          setRecentRefresh((prev) => prev + 1);
          const first = names[0];
          if (first) await selectServer(first);
        }}
      />
    </div>
  );
}
