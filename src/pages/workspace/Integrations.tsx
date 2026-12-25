import { useCallback, useEffect, useMemo, useState } from "react";
import { Compass, ExternalLink, Plug, RefreshCw, Search, X } from "lucide-react";
import { AssetDrawer } from "../../components/AssetDrawer";
import { AssetTable } from "../../components/AssetTable";
import { AccountStatusBadge } from "../../components/integrations/AccountStatusBadge";
import { ErrorNote } from "../../components/integrations/ErrorNote";
import { IncludedList } from "../../components/integrations/IncludedList";
import { McpServerIcon } from "../../components/McpServerIcon";
import { handleExternalLinkClick } from "../../lib/externalLinks";
import {
  accountToShow,
  isAdded,
  matchesIntegrationSearch,
  needsAccount,
  partFacts,
  withLiveStatus,
  type Integration,
} from "../../lib/integrations";
import { loadProjectSummaries, projectLabelFor, projectLabels, projectLabelText } from "../../lib/projectIdentity";
import {
  UI2_BUTTON,
  UI2_DRAWER_HEADER,
  UI2_DRAWER_TITLE,
  UI2_EMPTY_ICON,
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
import { useIntegrations } from "../../lib/useIntegrations";
import { useMcpConnectionChecks } from "../../lib/useMcpConnectionChecks";
import { IntegrationAccounts } from "./integrations/IntegrationAccounts";
import { IntegrationProjects } from "./integrations/IntegrationProjects";
import { UpdateReview } from "./integrations/UpdateReview";
import type { ProjectSummary } from "./projects/types";

interface IntegrationsProps {
  /** Opens this integration's drawer once the list has loaded. */
  initialIntegration?: string | null;
  onInitialIntegrationConsumed?: () => void;
  onBrowseDiscover: () => void;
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
 */
export default function Integrations({
  initialIntegration = null,
  onInitialIntegrationConsumed,
  onBrowseDiscover,
}: IntegrationsProps) {
  const { items: read, error: loadError, reload } = useIntegrations();
  const [error, setError] = useState<string | null>(null);
  const reportError = useCallback((message: string) => setError(message), []);
  const hasAccounts = (read ?? []).some((item) => item.connections.length > 0);
  const { liveStatus, checkingNames, check, recheck } = useMcpConnectionChecks(reportError, hasAccounts);
  const [summaries, setSummaries] = useState<ProjectSummary[] | null>(null);
  const [search, setSearch] = useState("");
  const [openId, setOpenId] = useState<string | null>(null);

  const items = useMemo(() => (read ? withLiveStatus(read, liveStatus) : null), [read, liveStatus]);
  const added = (items ?? []).filter(isAdded);
  const rows = added.filter((item) => matchesIntegrationSearch(item, search));
  const open = items?.find((item) => item.id === openId) ?? null;
  const checking = checkingNames.size > 0;

  useEffect(() => {
    loadProjectSummaries()
      .then(setSummaries)
      .catch((err: unknown) => reportError(`Projects could not be loaded: ${err}`));
  }, [reportError]);

  useEffect(() => {
    if (!initialIntegration || !read) return;
    setOpenId(initialIntegration);
    onInitialIntegrationConsumed?.();
  }, [initialIntegration, read, onInitialIntegrationConsumed]);

  const labels = useMemo(() => projectLabels(summaries ?? [], { markArchived: false }), [summaries]);
  const projectName = (localKey: string | null, name: string) =>
    localKey === null ? name : projectLabelText(projectLabelFor(labels, localKey, name));

  /** A new or renewed sign-in drops the server's live result, so check it again. */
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

      {(error || (loadError && read)) && (
        <div className="shrink-0 space-y-2 px-4 py-3">
          {error && <ErrorNote message={error} onDismiss={() => setError(null)} />}
          {loadError && read && <ErrorNote message={loadError} onRetry={() => void reload()} />}
        </div>
      )}

      {items === null ? (
        <div className="flex flex-1 items-center justify-center p-8 text-[13px] text-text-muted">
          {loadError ? <ErrorNote message={loadError} onRetry={() => void reload()} /> : "Loading integrations…"}
        </div>
      ) : (
        <AssetTable
          items={rows}
          getId={(item) => item.id}
          isEmpty={added.length === 0}
          emptyState={<EmptyState available={items.length > 0} onBrowseDiscover={onBrowseDiscover} />}
          noMatchState={<p className="text-[13px] text-text-muted">No integrations match "{search}".</p>}
          columns={COLUMNS}
          renderRow={(item) => (
            <IntegrationRow
              key={item.id}
              item={item}
              open={openId === item.id}
              checkingNames={checkingNames}
              onOpen={() => setOpenId(item.id)}
            />
          )}
        />
      )}

      <AssetDrawer open={open !== null} onClose={() => setOpenId(null)}>
        {open && (
          <IntegrationDetails
            key={open.id}
            item={open}
            checkingNames={checkingNames}
            summaries={summaries}
            projectName={projectName}
            onChanged={afterChange}
          />
        )}
      </AssetDrawer>
    </div>
  );
}

function EmptyState({ available, onBrowseDiscover }: { available: boolean; onBrowseDiscover: () => void }) {
  return (
    <>
      <div
        className={`w-14 h-14 mx-auto mb-5 rounded-2xl bg-brand/10 border border-brand/20 flex items-center justify-center ${UI2_EMPTY_ICON}`}
      >
        <Plug size={22} className="text-brand" strokeWidth={1.5} />
      </div>
      <h2 className="text-[15px] font-medium text-text-base mb-2">No integrations yet</h2>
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
    </>
  );
}

function IntegrationRow({
  item,
  open,
  checkingNames,
  onOpen,
}: {
  item: Integration;
  open: boolean;
  checkingNames: ReadonlySet<string>;
  onOpen: () => void;
}) {
  const shown = accountToShow(item.connections);
  return (
    <tr
      onClick={onOpen}
      className={`group cursor-pointer border-b border-border-strong/20 last:border-b-0 transition-colors ${UI2_ROW} ${
        open ? `bg-bg-sidebar/60 ${UI2_ROW_ON}` : `hover:bg-bg-input/70 ${UI2_ROW_OFF}`
      }`}
    >
      <td className={`px-3 py-2 ${LOGO_COLUMN}`}>
        <McpServerIcon icon={item.icon} title={item.name} size={32} />
      </td>
      <td className="px-3 py-2 min-w-0">
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1 min-w-0">
          <button type="button" className="text-left text-[13px] font-medium text-text-base">
            {item.name}
          </button>
          <AccountStatusBadge
            item={item}
            status={shown?.status}
            checking={item.connections.some((account) => checkingNames.has(account.server))}
          />
          {item.update && (
            <span className="shrink-0 text-[10px] font-medium text-warning ui2:text-warning-text">Update to review</span>
          )}
        </div>
        <span className={`block text-[11px] text-text-muted ${UI2_QUIET}`}>
          {item.connections.map((account) => account.label).join(", ") || (needsAccount(item) ? "No account" : "No account needed")}
        </span>
      </td>
      <td className={`px-3 py-2 text-text-muted ${UI2_QUIET}`}>{partFacts(item).join(", ")}</td>
      <td className={`px-3 py-2 w-24 text-text-muted tabular-nums ${UI2_QUIET}`}>{item.projects.length}</td>
    </tr>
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
  summaries,
  projectName,
  onChanged,
}: {
  item: Integration;
  checkingNames: ReadonlySet<string>;
  summaries: readonly ProjectSummary[] | null;
  projectName: (localKey: string | null, name: string) => string;
  onChanged: () => Promise<void>;
}) {
  const [tab, setTab] = useState<(typeof TABS)[number]["id"]>("accounts");
  return (
    <div className="flex-1 flex flex-col h-full min-h-0">
      <div
        className={`h-11 pl-6 pr-10 border-b border-surface flex justify-between items-center shrink-0 ${UI2_DRAWER_HEADER}`}
      >
        <div className="flex items-center gap-3">
          <McpServerIcon icon={item.icon} title={item.name} size={18} />
          <h3 className={`text-[14px] font-medium text-text-base ${UI2_DRAWER_TITLE}`}>{item.name}</h3>
        </div>
      </div>
      <div className="flex-1 overflow-y-auto p-6 custom-scrollbar">
        <div className="max-w-2xl space-y-8">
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
          {/* Stays mounted, so a sign-in that waits for the browser survives a look at another tab. */}
          <div hidden={tab !== "accounts"}>
            <IntegrationAccounts item={item} checkingNames={checkingNames} projectName={projectName} onChanged={onChanged} />
          </div>
          {tab === "projects" && (
            <IntegrationProjects item={item} summaries={summaries} projectName={projectName} onChanged={onChanged} />
          )}
          {tab === "included" && <IncludedList item={item} />}
        </div>
      </div>
    </div>
  );
}
