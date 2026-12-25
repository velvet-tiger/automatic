import { useEffect, useState } from "react";
import { ArrowLeft, ArrowRight, CheckCircle2, ExternalLink, Plug, Search } from "lucide-react";
import { ConnectAccount } from "../../components/integrations/ConnectAccount";
import { ErrorNote } from "../../components/integrations/ErrorNote";
import { IncludedList } from "../../components/integrations/IncludedList";
import { SignInNotices } from "../../components/integrations/SignInNotices";
import { McpServerIcon } from "../../components/McpServerIcon";
import { handleExternalLinkClick } from "../../lib/externalLinks";
import {
  isAdded,
  matchesIntegrationSearch,
  needsAccount,
  partFacts,
  type Integration,
} from "../../lib/integrations";
import { useUi2 } from "../../lib/ui2";
import { UI2_LINK } from "../../lib/ui2Classes";
import { useIntegrations } from "../../lib/useIntegrations";
import { useProjectNames } from "../../lib/useProjectNames";
import { DISCOVER_GRID, DiscoverCard } from "./DiscoverCard";
import { DiscoverFilter, DiscoverHeader } from "./DiscoverHeader";
import { ItemPageHeader, UI2_ITEM_PAGE } from "./ItemPageHeader";

const ALL = "All";
const FACT_PILL =
  "inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-bg-sidebar border border-border-strong/40 text-[10px] text-text-muted";

interface DiscoverIntegrationsProps {
  /** Opens this integration's page once the list has loaded. */
  initialIntegration?: string | null;
  onInitialIntegrationConsumed?: () => void;
  /** Opens the integration in Library > Integrations. */
  onOpenInLibrary: (id: string) => void;
}

/** Discover > Integrations: a grid of integrations, and a page to connect one. */
export default function DiscoverIntegrations({
  initialIntegration = null,
  onInitialIntegrationConsumed,
  onOpenInLibrary,
}: DiscoverIntegrationsProps) {
  const { items, error, reload } = useIntegrations();
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const selected = items?.find((item) => item.id === selectedId) ?? null;

  useEffect(() => {
    if (!initialIntegration || !items) return;
    setSelectedId(initialIntegration);
    onInitialIntegrationConsumed?.();
  }, [initialIntegration, items, onInitialIntegrationConsumed]);

  if (selected) {
    return (
      <IntegrationPage
        key={selected.id}
        item={selected}
        error={error}
        onRetry={reload}
        onBack={() => setSelectedId(null)}
        onOpenInLibrary={() => onOpenInLibrary(selected.id)}
      />
    );
  }
  return <IntegrationGrid items={items} error={error} onRetry={reload} onSelect={setSelectedId} />;
}

function IntegrationGrid({
  items,
  error,
  onRetry,
  onSelect,
}: {
  items: Integration[] | null;
  error: string | null;
  onRetry: () => Promise<void>;
  onSelect: (id: string) => void;
}) {
  const ui2 = useUi2();
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState(ALL);
  const all = items ?? [];
  const categories = [ALL, ...[...new Set(all.map((item) => item.category))].sort((a, b) => a.localeCompare(b))];
  // The category can disappear when the list is read again.
  const shownCategory = categories.includes(category) ? category : ALL;
  const inCategory = (name: string) => (name === ALL ? all : all.filter((item) => item.category === name));
  const shown = inCategory(shownCategory).filter((item) => matchesIntegrationSearch(item, query));

  return (
    <div className="flex h-full flex-col overflow-y-auto custom-scrollbar bg-bg-base">
      <div className="flex flex-col px-6 pt-10 pb-10 w-full ui2:px-5 ui2:pt-0 ui2:pb-5">
        {ui2 ? (
          <DiscoverHeader
            title="Integrations"
            total={items === null ? null : all.length}
            shown={items === null ? null : shown.length}
            query={query}
            onQuery={setQuery}
            placeholder="Search integrations"
          />
        ) : (
          <div className="text-center mb-6 max-w-lg mx-auto">
            <div className="w-12 h-12 mx-auto mb-4 rounded-2xl bg-brand/10 border-brand/20 border flex items-center justify-center">
              <Plug size={20} className="text-brand" strokeWidth={1.5} />
            </div>
            <h2 className="text-[18px] font-semibold text-text-base mb-1.5">Integrations</h2>
            <p className="text-[13px] text-text-muted leading-relaxed">
              Connect the apps you work with. Each integration sets up the servers and skills your agents need, with
              one sign-in.
            </p>
          </div>
        )}

        {error && (
          <div className="mx-auto mb-4 w-full max-w-2xl">
            <ErrorNote message={error} onRetry={() => void onRetry()} />
          </div>
        )}
        <div className="mx-auto mb-4 w-full max-w-2xl empty:hidden">
          <SignInNotices />
        </div>
        {items === null && !error && (
          <p className="py-12 text-center text-[13px] text-text-muted">Loading integrations…</p>
        )}
        {items !== null && all.length === 0 && (
          <div className="py-12 text-center">
            <p className="mb-1 text-[13px] font-medium text-text-base">No integrations yet</p>
            <p className="text-[13px] text-text-muted">The first ones arrive with an update to Automatic's library.</p>
          </div>
        )}

        {all.length > 0 && (
          <>
            {ui2 ? (
              <div className="mb-3.5 -ml-1.5 flex flex-wrap items-center gap-0.5">
                {categories.map((name) => (
                  <DiscoverFilter key={name} on={shownCategory === name} onClick={() => setCategory(name)}>
                    {name}
                  </DiscoverFilter>
                ))}
              </div>
            ) : (
              <>
                <div className="max-w-2xl mx-auto w-full mb-6">
                  <div className="relative mb-3">
                    <Search size={16} className="absolute left-4 top-1/2 -translate-y-1/2 text-text-muted pointer-events-none" />
                    <input
                      type="text"
                      value={query}
                      onChange={(e) => setQuery(e.target.value)}
                      placeholder="Search integrations..."
                      aria-label="Search integrations"
                      className="w-full bg-bg-input border border-border-strong/40 hover:border-border-strong focus:border-brand rounded-xl pl-11 pr-4 py-3 text-[14px] text-text-base placeholder-text-muted/60 outline-none transition-colors shadow-sm"
                    />
                  </div>
                  <div className="flex gap-2 flex-wrap justify-center">
                    {categories.map((name) => {
                      const on = shownCategory === name;
                      return (
                        <button
                          key={name}
                          type="button"
                          aria-pressed={on}
                          onClick={() => setCategory(name)}
                          className={`flex items-center gap-1.5 px-3 py-1.5 rounded-full text-[12px] font-medium border transition-colors ${
                            on
                              ? "bg-brand/15 text-brand border-brand/30"
                              : "bg-bg-sidebar border-border-strong/40 text-text-muted hover:text-text-base hover:border-border-strong"
                          }`}
                        >
                          {name}
                          <span
                            className={`text-[10px] px-1.5 py-0.5 rounded-full font-mono ${
                              on ? "bg-brand/20 text-brand" : "bg-border-strong/20 text-text-muted"
                            }`}
                          >
                            {inCategory(name).length}
                          </span>
                        </button>
                      );
                    })}
                  </div>
                </div>
                <div className="flex items-center justify-between mb-3">
                  <h3 className="text-[11px] font-semibold text-text-muted tracking-wider uppercase">
                    {shown.length} integration{shown.length === 1 ? "" : "s"}
                  </h3>
                  <span className="text-[11px] text-success">{all.filter(isAdded).length} added</span>
                </div>
              </>
            )}
            {shown.length === 0 && (
              <p className="py-12 text-center text-[13px] text-text-muted">No integrations match your search.</p>
            )}
            <div className={ui2 ? DISCOVER_GRID : "grid grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4 gap-4"}>
              {shown.map((item) => (
                <IntegrationCard key={item.id} item={item} onClick={() => onSelect(item.id)} />
              ))}
            </div>
          </>
        )}
      </div>
    </div>
  );
}

function IntegrationCard({ item, onClick }: { item: Integration; onClick: () => void }) {
  const ui2 = useUi2();
  if (ui2) {
    return (
      <DiscoverCard
        icon={<McpServerIcon icon={item.icon} title={item.name} size={28} />}
        title={item.name}
        subtitle={item.category}
        status={isAdded(item) ? "Added" : null}
        description={item.description}
        details={partFacts(item)}
        onClick={onClick}
      />
    );
  }
  return (
    <button
      type="button"
      onClick={onClick}
      className="group w-full h-full text-left p-5 rounded-xl bg-bg-input border border-border-strong/40 hover:border-border-strong hover:bg-surface-hover transition-all flex flex-col"
    >
      <div className="flex w-full items-start justify-between gap-3 mb-4 min-h-[52px]">
        <div className="flex items-center gap-2.5 min-w-0">
          <McpServerIcon icon={item.icon} title={item.name} size={36} />
          <div className="min-w-0">
            <div className="text-[14px] font-semibold text-text-base leading-snug truncate">{item.name}</div>
            <span className="text-[11px] text-text-muted">{item.category}</span>
          </div>
        </div>
        <div className="flex items-center gap-1.5 flex-shrink-0 mt-0.5">
          {isAdded(item) && (
            <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-success/10 border border-success/20 text-[10px] font-medium text-success">
              <CheckCircle2 size={10} />
              Added
            </span>
          )}
          <ArrowRight size={13} className="text-surface group-hover:text-text-muted transition-colors" />
        </div>
      </div>
      {/* The wrapper stretches, because a clamped paragraph that stretches shows a cut-off fourth line. */}
      <div className="flex-1">
        <p className="text-[12px] text-text-muted leading-relaxed line-clamp-3">{item.description}</p>
      </div>
      <div className="flex flex-wrap gap-1.5 mt-3">
        {partFacts(item).map((fact) => (
          <span key={fact} className={FACT_PILL}>
            {fact}
          </span>
        ))}
      </div>
    </button>
  );
}

function IntegrationPage({
  item,
  error,
  onRetry,
  onBack,
  onOpenInLibrary,
}: {
  item: Integration;
  error: string | null;
  onRetry: () => Promise<void>;
  onBack: () => void;
  onOpenInLibrary: () => void;
}) {
  const ui2 = useUi2();
  const added = isAdded(item);
  // When the projects cannot be read, the names in the integration still show.
  const { projectName } = useProjectNames();
  return (
    <div className="flex h-full flex-col overflow-y-auto custom-scrollbar bg-bg-base">
      <div className={`flex flex-col items-center px-8 pt-8 pb-10 w-full ui2:block ${UI2_ITEM_PAGE}`}>
        <div className="w-full max-w-2xl ui2:max-w-none">
          {ui2 ? (
            <ItemPageHeader
              backLabel="Integrations"
              onBack={onBack}
              icon={<McpServerIcon icon={item.icon} title={item.name} size={40} />}
              title={item.name}
              facts={[item.category, ...partFacts(item)]}
              status={added ? "Added" : null}
              description={item.description}
              actions={
                added ? (
                  <button
                    type="button"
                    onClick={onOpenInLibrary}
                    className="flex h-[30px] items-center gap-1.5 rounded-lg border border-line px-3 text-[12px] font-medium text-text-base transition-colors hover:bg-hovered"
                  >
                    View in library
                    <ArrowRight size={12} />
                  </button>
                ) : null
              }
            />
          ) : (
            <>
              <button
                type="button"
                onClick={onBack}
                className="flex items-center gap-1.5 text-[12px] text-text-muted hover:text-text-base transition-colors mb-6"
              >
                <ArrowLeft size={13} />
                Back to integrations
              </button>
              <div className="flex items-start gap-4 mb-6">
                <McpServerIcon icon={item.icon} title={item.name} size={48} />
                <div className="flex-1 min-w-0">
                  <h1 className="text-[20px] font-semibold text-text-base leading-tight mb-1.5">{item.name}</h1>
                  <p className="text-[13px] text-text-muted leading-relaxed">{item.description}</p>
                </div>
              </div>
              {added && (
                <button
                  type="button"
                  onClick={onOpenInLibrary}
                  className="mb-6 w-full flex items-center gap-2 px-4 py-2.5 rounded-lg bg-success/10 border border-success/20 hover:border-success/40 transition-colors text-left group"
                >
                  <CheckCircle2 size={15} className="text-success" />
                  <span className="text-[13px] text-success font-medium">Added to Integrations</span>
                  <span className="ml-auto flex items-center gap-1 text-[11px] text-text-muted group-hover:text-success transition-colors">
                    View in library
                    <ArrowRight size={11} />
                  </span>
                </button>
              )}
            </>
          )}
          <div className="space-y-8 ui2:max-w-2xl">
            {error && <ErrorNote message={error} onRetry={() => void onRetry()} />}
            <SignInNotices ids={[item.id]} />
            {needsAccount(item) && item.connections.length === 0 && <ConnectAccount item={item} projectName={projectName} />}
            <IncludedList item={item} />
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
        </div>
      </div>
    </div>
  );
}
