import { useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import { Compass, ExternalLink, RefreshCw, Search, X } from "lucide-react";
import { AssetDrawer } from "../../components/AssetDrawer";
import { AssetTable } from "../../components/AssetTable";
import { AccountStatusBadge } from "../../components/integrations/AccountStatusBadge";
import { BackToTasks } from "../../components/integrations/BackToTasks";
import { ErrorNote } from "../../components/integrations/ErrorNote";
import { IncludedList } from "../../components/integrations/IncludedList";
import { LinearKeys } from "../../components/integrations/LinearKeys";
import { SignInNotices } from "../../components/integrations/SignInNotices";
import { McpServerIcon } from "../../components/McpServerIcon";
import { handleExternalLinkClick } from "../../lib/externalLinks";
import {
  accountToShow,
  isAdded,
  LINEAR_ID,
  matchesIntegrationSearch,
  needsAccount,
  partFacts,
  withLiveStatus,
  type Integration,
} from "../../lib/integrations";
import {
  UI2_BUTTON,
  UI2_DRAWER_HEADER,
  UI2_DRAWER_TITLE,
  UI2_LINK,
  UI2_PAGE_TITLE,
  UI2_QUIET,
  UI2_ROW,
  UI2_ROW_OFF,
  UI2_ROW_ON,
  UI2_SEARCH,
  UI2_TOOLBAR,
  UI2_TOOLBAR_ROW,
} from "../../lib/ui2Classes";
import { useIntegrations, useIntegrationsChanged } from "../../lib/useIntegrations";
import { useMcpConnectionChecks } from "../../lib/useMcpConnectionChecks";
import { useProjectNames, type ProjectNames } from "../../lib/useProjectNames";
import { useLinearAccounts, type LinearAccounts } from "../../plugins/tasks/useLinearAccounts";
import { IntegrationAccounts } from "./integrations/IntegrationAccounts";
import { IntegrationProjects } from "./integrations/IntegrationProjects";
import { UpdateReview } from "./integrations/UpdateReview";

interface IntegrationsProps {
  /** Opens this integration's drawer once the list has loaded. */
  initialIntegration?: string | null;
  onInitialIntegrationConsumed?: () => void;
  onBrowseDiscover: () => void;
  /** The project whose Tasks area sent the user here for an API key, or null. */
  tasksProject?: string | null;
  /** Goes back to that project's Tasks area. */
  onBackToTasks?: () => void;
  /** The user closed the drawer they were sent to, so there is no way back to offer. */
  onForgetTasksProject?: () => void;
}

/** The app's own Linear row, shown while Linear's integration is not in use. It holds the API keys of Tasks. */
const LINEAR_KEYS = { id: "linear-keys", name: "Linear", icon: "linear.app", search: "linear tasks api key" } as const;

/** One row of the page: an integration in use, or the app's own Linear row. */
type Row = { id: string; integration: Integration | null };

/** `added` in its own order, with the app's Linear row in its place by name unless Linear is there. */
function rowsOf(added: readonly Integration[]): Row[] {
  const rows: Row[] = added.map((integration) => ({ id: integration.id, integration }));
  if (added.some((item) => item.id === LINEAR_ID)) return rows;
  const next = added.findIndex((item) => item.name.localeCompare(LINEAR_KEYS.name) > 0);
  rows.splice(next === -1 ? rows.length : next, 0, { id: LINEAR_KEYS.id, integration: null });
  return rows;
}

function matchesSearch({ integration }: Row, query: string): boolean {
  if (integration === null || integration.id === LINEAR_ID) {
    if (LINEAR_KEYS.search.includes(query.trim().toLowerCase())) return true;
  }
  return integration !== null && matchesIntegrationSearch(integration, query);
}

/** Room for a 32px logo and the cell's padding, which UI 2.0 widens on the first column. */
const LOGO_COLUMN = "w-14 ui2:w-16";

const COLUMNS = [
  { key: "icon", header: "", className: LOGO_COLUMN },
  { key: "name", header: "Name" },
  { key: "includes", header: "Includes" },
  { key: "projects", header: "Projects", className: "w-24" },
];

/**
 * Library > Integrations: the integrations in use, one row each, and a drawer
 * with an integration's accounts, projects, contents and waiting update.
 * Linear is always here once, because Tasks keeps its API keys here even when
 * the library has no Linear integration or the user has not added it.
 */
export default function Integrations({
  initialIntegration = null,
  onInitialIntegrationConsumed,
  onBrowseDiscover,
  tasksProject = null,
  onBackToTasks,
  onForgetTasksProject,
}: IntegrationsProps) {
  const { items: read, error: loadError, reload } = useIntegrations();
  const [error, setError] = useState<string | null>(null);
  const reportError = useCallback((message: string) => setError(message), []);
  const hasAccounts = (read ?? []).some((item) => item.connections.length > 0);
  const { liveStatus, checkingNames, check, recheck } = useMcpConnectionChecks(reportError, hasAccounts);
  // A new or renewed sign-in drops the server's live result, so check it again.
  useIntegrationsChanged(recheck);
  const projects = useProjectNames();
  const linearKeys = useLinearAccounts();
  const [search, setSearch] = useState("");
  const [openId, setOpenId] = useState<string | null>(null);

  const items = useMemo(() => (read ? withLiveStatus(read, liveStatus) : null), [read, liveStatus]);
  const added = (items ?? []).filter(isAdded);
  const rows = rowsOf(added).filter((row) => matchesSearch(row, search));
  const open = items?.find((item) => item.id === openId) ?? null;
  // Linear's integration can go while its drawer is open. Its API keys stay.
  const keysOpen = openId === LINEAR_KEYS.id || (openId === LINEAR_ID && open === null);
  const checking = checkingNames.size > 0;

  useEffect(() => {
    if (!initialIntegration) return;
    if (initialIntegration === LINEAR_ID) {
      // The API keys do not depend on the list, so a failed read of it is enough to go on.
      if (!read && !loadError) return;
      setOpenId(read?.some((item) => item.id === LINEAR_ID && isAdded(item)) ? LINEAR_ID : LINEAR_KEYS.id);
    } else {
      if (!read) return;
      setOpenId(initialIntegration);
    }
    onInitialIntegrationConsumed?.();
  }, [initialIntegration, read, loadError, onInitialIntegrationConsumed]);

  const closeDrawer = () => {
    setOpenId(null);
    onForgetTasksProject?.();
  };
  const back =
    tasksProject !== null && onBackToTasks ? <BackToTasks key={tasksProject} projectKey={tasksProject} onBack={onBackToTasks} /> : null;

  const afterChange = async () => {
    await recheck();
    await reload();
  };

  return (
    <div className="flex h-full w-full flex-col bg-bg-base">
      <div className={`shrink-0 border-b border-border-strong/40 bg-bg-input/40 ${UI2_TOOLBAR}`}>
        <div className={`flex items-center justify-between px-4 pt-3 pb-2 gap-3 ${UI2_TOOLBAR_ROW}`}>
          <span className={`text-[11px] font-semibold text-text-muted tracking-wider uppercase ${UI2_PAGE_TITLE}`}>
            Integrations
          </span>
          <div className="flex items-center gap-2 shrink-0">
            <div className="relative">
              <Search size={12} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-text-muted pointer-events-none" />
              <input
                type="text"
                placeholder="Search integrations…"
                aria-label="Search integrations"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                className={`w-56 h-7 pl-7 pr-7 rounded-md bg-bg-input border border-border-strong/50 hover:border-border-strong focus:outline-none focus:ring-1 focus:ring-brand/60 focus:border-brand/60 text-[12px] text-text-base placeholder-text-muted/60 transition-colors ${UI2_SEARCH}`}
              />
              {search && (
                <button
                  type="button"
                  onClick={() => setSearch("")}
                  aria-label="Clear search"
                  className="absolute right-2 top-1/2 -translate-y-1/2 text-text-muted hover:text-text-base transition-colors"
                >
                  <X size={11} />
                </button>
              )}
            </div>
            <button
              type="button"
              onClick={() => void check(true)}
              disabled={checking || !hasAccounts}
              title="Check the sign-in of every account"
              className={`flex items-center gap-1.5 h-7 px-2.5 rounded-md border border-border-strong/50 bg-bg-input hover:bg-bg-sidebar text-[12px] text-text-base transition-colors disabled:opacity-50 ${UI2_BUTTON}`}
            >
              <RefreshCw size={12} className={checking ? "animate-spin" : ""} /> Check now
            </button>
          </div>
        </div>
      </div>

      {(error || loadError) && (
        <div className="shrink-0 space-y-2 px-4 py-3">
          {error && <ErrorNote message={error} onDismiss={() => setError(null)} />}
          {loadError && <ErrorNote message={loadError} onRetry={() => void reload()} />}
        </div>
      )}

      {/* The drawer shows its own integration's results. */}
      {open === null && !keysOpen && (
        <div className="shrink-0 px-4 py-3 empty:hidden">
          <SignInNotices />
        </div>
      )}

      {items === null && loadError === null ? (
        <div className="flex flex-1 items-center justify-center p-8 text-[13px] text-text-muted">
          Loading integrations…
        </div>
      ) : (
        <AssetTable
          items={rows}
          getId={(row) => row.id}
          isEmpty={false}
          emptyState={null}
          noMatchState={<p className="text-[13px] text-text-muted">No integrations match "{search}".</p>}
          columns={COLUMNS}
          renderRow={({ id, integration }) =>
            integration === null ? (
              <Row
                key={id}
                icon={LINEAR_KEYS.icon}
                name={LINEAR_KEYS.name}
                detail={<KeysFact keys={linearKeys} />}
                includes="Tasks"
                projects={null}
                open={keysOpen}
                onOpen={() => setOpenId(id)}
              />
            ) : (
              <IntegrationRow
                key={id}
                item={integration}
                linearKeys={linearKeys}
                open={openId === id}
                checkingNames={checkingNames}
                onOpen={() => setOpenId(id)}
              />
            )
          }
        />
      )}
      {items !== null && added.length === 0 && search === "" && (
        <MoreIntegrations available={items.length > 0} onBrowseDiscover={onBrowseDiscover} />
      )}

      <AssetDrawer open={open !== null || keysOpen} onClose={closeDrawer}>
        {keysOpen && (
          <DrawerPage icon={LINEAR_KEYS.icon} name={LINEAR_KEYS.name}>
            {back}
            <LinearKeys keys={linearKeys} />
          </DrawerPage>
        )}
        {open && (
          <IntegrationDetails
            key={open.id}
            item={open}
            checkingNames={checkingNames}
            projects={projects}
            onChanged={afterChange}
            linearKeys={linearKeys}
            back={open.id === LINEAR_ID ? back : null}
          />
        )}
      </AssetDrawer>
    </div>
  );
}

/** Below the table while no integration is in use: what they are, and where to find them. */
function MoreIntegrations({ available, onBrowseDiscover }: { available: boolean; onBrowseDiscover: () => void }) {
  return (
    <div className="flex flex-1 flex-col items-center px-8 text-center">
      <p className="text-[13px] text-text-muted leading-relaxed max-w-xs">
        {available
          ? "Connect an app once, then use it in any project."
          : "Integrations connect an app once, for use in any project. The first ones arrive with an update to Automatic's library."}
      </p>
      {available && (
        <button
          type="button"
          onClick={onBrowseDiscover}
          className="mt-6 flex items-center gap-2 px-4 py-2 bg-brand hover:bg-brand-hover text-white rounded-lg text-[13px] font-medium transition-colors"
        >
          <Compass size={14} /> Browse integrations
        </button>
      )}
    </div>
  );
}

/** Which Linear API keys are saved, or why that is not known. */
function KeysFact({ keys: { accounts, error, reload } }: { keys: LinearAccounts }) {
  if (error !== null) {
    return (
      <span role="alert">
        API keys could not be read: {error.message}{" "}
        <button
          type="button"
          onClick={(e) => {
            // The row opens the drawer on a click.
            e.stopPropagation();
            void reload();
          }}
          className="font-medium underline underline-offset-2 hover:text-text-base"
        >
          Try again
        </button>
      </span>
    );
  }
  if (accounts === null) return <>Loading API keys…</>;
  const damaged = accounts.damaged.length;
  const facts = [
    ...(accounts.accounts.length > 0 ? [`API key: ${accounts.accounts.map((account) => account.label).join(", ")}`] : []),
    ...(damaged > 0 ? [`${damaged} damaged ${damaged === 1 ? "account" : "accounts"}`] : []),
  ];
  return <>{facts.join(", ") || "No API key yet"}</>;
}

/** One row of the table. `projects` is null where a count means nothing. */
function Row({
  icon,
  name,
  badges,
  detail,
  includes,
  projects,
  open,
  onOpen,
}: {
  icon: string;
  name: string;
  badges?: ReactNode;
  detail: ReactNode;
  includes: string;
  projects: number | null;
  open: boolean;
  onOpen: () => void;
}) {
  return (
    <tr
      onClick={onOpen}
      className={`group cursor-pointer border-b border-border-strong/20 last:border-b-0 transition-colors ${UI2_ROW} ${
        open ? `bg-bg-sidebar/60 ${UI2_ROW_ON}` : `hover:bg-bg-input/70 ${UI2_ROW_OFF}`
      }`}
    >
      <td className={`px-3 py-2 ${LOGO_COLUMN}`}>
        <McpServerIcon icon={icon} title={name} size={32} />
      </td>
      <td className="px-3 py-2 min-w-0">
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1 min-w-0">
          <button type="button" className="text-left text-[13px] font-medium text-text-base">
            {name}
          </button>
          {badges}
        </div>
        <span className={`block text-[11px] text-text-muted ${UI2_QUIET}`}>{detail}</span>
      </td>
      <td className={`px-3 py-2 text-text-muted ${UI2_QUIET}`}>{includes}</td>
      <td className={`px-3 py-2 w-24 text-text-muted tabular-nums ${UI2_QUIET}`}>{projects}</td>
    </tr>
  );
}

function IntegrationRow({
  item,
  linearKeys,
  open,
  checkingNames,
  onOpen,
}: {
  item: Integration;
  linearKeys: LinearAccounts;
  open: boolean;
  checkingNames: ReadonlySet<string>;
  onOpen: () => void;
}) {
  const shown = accountToShow(item.connections);
  const labels = item.connections.map((account) => account.label).join(", ");
  return (
    <Row
      icon={item.icon}
      name={item.name}
      badges={
        <>
          <AccountStatusBadge
            item={item}
            status={shown?.status}
            checking={item.connections.some((account) => checkingNames.has(account.server))}
          />
          {item.update && (
            <span className="shrink-0 text-[10px] font-medium text-warning ui2:text-warning-text">Update to review</span>
          )}
        </>
      }
      detail={
        item.id === LINEAR_ID ? (
          <>
            {labels ? `Browser sign-in: ${labels}` : "No browser sign-in"} · <KeysFact keys={linearKeys} />
          </>
        ) : (
          labels || (needsAccount(item) ? "No account" : "No account needed")
        )
      }
      includes={partFacts(item).join(", ")}
      projects={item.projects.length}
      open={open}
      onOpen={onOpen}
    />
  );
}

/** A drawer's title row and its scrolling content. */
function DrawerPage({ icon, name, children }: { icon: string; name: string; children: ReactNode }) {
  return (
    <div className="flex-1 flex flex-col h-full min-h-0">
      <div
        className={`h-11 pl-6 pr-10 border-b border-surface flex justify-between items-center shrink-0 ${UI2_DRAWER_HEADER}`}
      >
        <div className="flex items-center gap-3">
          <McpServerIcon icon={icon} title={name} size={18} />
          <h3 className={`text-[14px] font-medium text-text-base ${UI2_DRAWER_TITLE}`}>{name}</h3>
        </div>
      </div>
      <div className="flex-1 overflow-y-auto p-6 custom-scrollbar">
        <div className="max-w-2xl space-y-8">{children}</div>
      </div>
    </div>
  );
}

const TABS = [
  { id: "accounts", label: "Accounts" },
  { id: "projects", label: "Projects" },
  { id: "included", label: "What's included" },
] as const;

function IntegrationDetails({
  item,
  checkingNames,
  projects,
  onChanged,
  linearKeys,
  back,
}: {
  item: Integration;
  checkingNames: ReadonlySet<string>;
  projects: ProjectNames;
  onChanged: () => Promise<void>;
  linearKeys: LinearAccounts;
  /** The way back to the screen that sent the user here, or null. */
  back: ReactNode;
}) {
  const { summaries, error: summariesError, reload: reloadSummaries, projectName } = projects;
  const [tab, setTab] = useState<(typeof TABS)[number]["id"]>("accounts");
  return (
    <DrawerPage icon={item.icon} name={item.name}>
      {back}
      {item.update && <UpdateReview key={item.update.digest} item={item} update={item.update} onChanged={onChanged} />}
      <div className="space-y-2">
        <p className="text-[13px] leading-relaxed text-text-muted">{item.description}</p>
        {item.docs_url && (
          <a
            href={item.docs_url}
            onClick={handleExternalLinkClick(item.docs_url)}
            className={`inline-flex items-center gap-1 text-[12px] text-brand hover:text-brand-hover ${UI2_LINK}`}
          >
            Documentation <ExternalLink size={10} />
          </a>
        )}
      </div>
      <div role="tablist" aria-label="Integration details" className="flex gap-1 border-b border-border-strong/40 ui2:border-line">
        {TABS.map(({ id, label }) => (
          <button
            key={id}
            type="button"
            role="tab"
            aria-selected={tab === id}
            onClick={() => setTab(id)}
            className={`px-4 py-2.5 text-[12px] font-medium border-b-2 -mb-[1px] transition-colors ${
              tab === id ? "border-icon-mcp text-text-base" : "border-transparent text-text-muted hover:text-text-base"
            }`}
          >
            {label}
          </button>
        ))}
      </div>
      {/* Stays mounted, so a name the user typed survives a look at another tab. */}
      <div hidden={tab !== "accounts"} className="space-y-8">
        {item.id === LINEAR_ID && <LinearKeys keys={linearKeys} />}
        <IntegrationAccounts item={item} checkingNames={checkingNames} projectName={projectName} onChanged={onChanged} />
      </div>
      {tab === "projects" && (
        <IntegrationProjects
          item={item}
          summaries={summaries}
          summariesError={summariesError}
          onRetrySummaries={reloadSummaries}
          projectName={projectName}
          onChanged={onChanged}
        />
      )}
      {tab === "included" && <IncludedList item={item} />}
    </DrawerPage>
  );
}
