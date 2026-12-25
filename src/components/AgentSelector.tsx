import { useState } from "react";
import { Bot, ChevronDown, Plus, Search, Trash2, X } from "lucide-react";
import { AgentIcon } from "./AgentIcon";
import { InheritedBadge, LockedRemoveButton, type ItemProvider } from "./ProtectionBadge";
import { UI2_PANEL_BOX, UI2_PANEL_HEADING, UI2_PANEL_TEXT_ACTION } from "../lib/ui2Classes";

export interface AgentCapabilities {
  skills: boolean;
  instructions: boolean;
  mcp_servers: boolean;
  /**
   * Automatic can write user-level MCP config for this agent (Providers > MCP tab).
   * Decoupled from mcp_servers — some agents are global-yes / project-no
   * (Cline, Warp, Antigravity) and Pi is the opposite.
   */
  global_mcp_servers: boolean;
  agents: boolean;
  commands: boolean;
  hooks: boolean;
}

export interface AgentInfo {
  id: string;
  label: string;
  description: string;
  capabilities?: AgentCapabilities;
  /** Lifecycle event names this agent's hook system accepts. Empty when
   * `capabilities.hooks` is false. Source of truth is the backend's
   * `Agent::hook_events()` — do not hardcode a per-agent list here. */
  hook_events?: string[];
}

/** Per-agent configuration options (mirrors the Rust AgentOptions struct). */
export interface AgentOptions {
  claude_rules_in_dot_claude: boolean;
  cursor_rules_in_dot_cursor: boolean;
  claude_md_imports_agents_md: boolean;
}

/** Describes one toggleable option for an agent. */
interface OptionDef {
  key: keyof AgentOptions;
  label: string;
  description: string;
}

/**
 * Static catalogue of configurable options per agent id.
 * Only agents with at least one entry show the settings panel.
 */
const AGENT_OPTION_DEFS: Record<string, OptionDef[]> = {
  claude: [
    {
      key: "claude_rules_in_dot_claude",
      label: "Store rules in .claude/rules/",
      description:
        "Write each rule as an individual .md file under .claude/rules/ instead of injecting " +
        "them into CLAUDE.md. Claude Code loads these files automatically every session.",
    },
    {
      key: "claude_md_imports_agents_md",
      label: "Point CLAUDE.md at AGENTS.md",
      description:
        "Write CLAUDE.md as one line, @AGENTS.md, so Claude Code reads the same " +
        "instructions as your other agents. Automatic replaces the text in CLAUDE.md. " +
        "Claude then gets its rules through AGENTS.md, not .claude/rules/. " +
        "This only applies when another selected agent uses AGENTS.md.",
    },
  ],
  cursor: [
    {
      key: "cursor_rules_in_dot_cursor",
      label: "Store rules in .cursor/rules/",
      description:
        "Write each rule as an individual .mdc file under .cursor/rules/ instead of injecting " +
        "them into AGENTS.md. This is Cursor's native project-rule format.",
    },
  ],
};

/** Default values for AgentOptions — must match Rust defaults. */
export function defaultAgentOptions(): AgentOptions {
  return {
    claude_rules_in_dot_claude: true,
    cursor_rules_in_dot_cursor: false,
    claude_md_imports_agents_md: false,
  };
}

interface AgentSelectorProps {
  /** IDs of currently selected agents */
  agentIds: string[];
  /** All available agents to pick from */
  availableAgents: AgentInfo[];
  /** Called when an agent is added (passes the agent id) */
  onAdd: (id: string) => void;
  /** Called when an agent is removed by index */
  onRemove: (index: number) => void;
  /** Optional label override (default: "Agent Tools") */
  label?: string;
  /** Empty-state message (default: "No agents configured.") */
  emptyMessage?: string;
  /** Current per-agent options keyed by agent id */
  agentOptions?: Record<string, AgentOptions>;
  /** Called when an option changes for a specific agent */
  onOptionChange?: (agentId: string, patch: Partial<AgentOptions>) => void;  /** Agent ids that cannot be removed (e.g. provided by a profile). */
  lockedAgents?: string[];
  /** The profile or integration that provides an agent, when one does. Renders a badge. */
  lockedLabel?: (id: string) => ItemProvider | undefined;
}

/**
 * Shared agent selector used by both Projects and ProjectTemplates.
 * Renders:
 *   - A section header with an "Add" button
 *   - The current list of agents as styled card rows (label + description)
 *   - An inline collapsed settings panel for agents that have configurable options
 *   - A searchable dropdown panel when adding
 */
export function AgentSelector({
  agentIds,
  availableAgents,
  onAdd,
  onRemove,
  label = "Agent Tools",
  emptyMessage = "No agents configured.",
  agentOptions,
  onOptionChange,
  lockedAgents = [],
  lockedLabel,
}: AgentSelectorProps) {
  const [adding, setAdding] = useState(false);
  const [search, setSearch] = useState("");
  // Track which agent cards have their settings panel expanded
  const [expandedSettings, setExpandedSettings] = useState<Set<string>>(new Set());

  // Sort current agents alphabetically by label for display, keeping original indices for onRemove.
  const sortedAgentIds = agentIds
    .map((id, idx) => ({ id, idx, label: availableAgents.find((a) => a.id === id)?.label ?? id }))
    .sort((a, b) => a.label.localeCompare(b.label, undefined, { sensitivity: "base" }));

  const unaddedAgents = availableAgents
    .filter((a) => !agentIds.includes(a.id))
    .sort((a, b) => a.label.localeCompare(b.label, undefined, { sensitivity: "base" }));
  const filteredAgents = search.trim()
    ? unaddedAgents.filter(
        (a) =>
          a.label.toLowerCase().includes(search.toLowerCase()) ||
          a.description.toLowerCase().includes(search.toLowerCase())
      )
    : unaddedAgents;

  function handleAdd(id: string) {
    onAdd(id);
    setAdding(false);
    setSearch("");
  }

  function handleCancel() {
    setAdding(false);
    setSearch("");
  }

  function toggleSettings(id: string) {
    setExpandedSettings((prev) => {
      const next = new Set(prev);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  }

  return (
    <div>
      {/* Header */}
      <div className="flex items-center justify-between mb-3">
        <div className="flex items-center gap-2">
          <Bot size={13} className="text-icon-agent ui2-panel:text-text-subtle" />
          <span className={`text-[11px] font-semibold text-text-muted tracking-wider uppercase ${UI2_PANEL_HEADING}`}>
            {label}
          </span>
        </div>
        <button
          onClick={(e) => { e.stopPropagation(); setAdding(true); }}
          className={`text-[11px] text-brand hover:text-text-base flex items-center gap-1 px-2 py-1 rounded border border-brand/50 hover:border-brand hover:bg-brand/15 transition-all ${UI2_PANEL_TEXT_ACTION} ui2-panel:border-transparent ui2-panel:hover:border-transparent ui2-panel:hover:bg-hovered`}
        >
          <Plus size={11} /> Add
        </button>
      </div>

      {/* Empty state */}
      {agentIds.length === 0 && !adding && (
        <p className="text-[12px] text-text-muted italic pl-1">{emptyMessage}</p>
      )}

      {/* Current agents list */}
      <div className="space-y-2">
        {sortedAgentIds.map(({ id, idx }) => {
          const info = availableAgents.find((a) => a.id === id);
          const optionDefs = AGENT_OPTION_DEFS[id] ?? [];
          const hasOptions = optionDefs.length > 0 && !!onOptionChange;
          const isExpanded = expandedSettings.has(id);
          const opts: AgentOptions = {
            ...defaultAgentOptions(),
            ...(agentOptions?.[id] ?? {}),
          };
          const inheritedFrom = lockedLabel?.(id);
          const isLocked = lockedAgents.includes(id) || !!inheritedFrom;

          return (
            <div
              key={id}
              className={`bg-bg-input border border-border-strong/40 rounded-lg overflow-hidden ${UI2_PANEL_BOX}`}
            >
              {/* Main agent row — clicking anywhere toggles settings if available */}
              <div
                className={`flex items-center gap-3 px-3 py-3 group ${hasOptions ? "cursor-pointer hover:bg-bg-sidebar/30 transition-colors" : ""}`}
                onClick={hasOptions ? () => toggleSettings(id) : undefined}
              >
                <AgentIcon agentId={id} size={20} />
                <div className="flex-1 min-w-0">
                  <div className="text-[13px] font-medium text-text-base">{info?.label ?? id}</div>
                  {info?.description && (
                    <div className="text-[11px] text-text-muted mt-0.5">{info.description}</div>
                  )}
                </div>

                {inheritedFrom && <InheritedBadge by={inheritedFrom} />}

                {/* Chevron indicator for agents with options */}
                {hasOptions && (
                  <ChevronDown
                    size={13}
                    className={`flex-shrink-0 transition-transform duration-150 ${
                      isExpanded ? "rotate-0 text-brand ui2-panel:text-text-subtle" : "-rotate-90 text-text-muted"
                    }`}
                  />
                )}

                {!isLocked && (
                  <button
                    onClick={(e) => { e.stopPropagation(); onRemove(idx); }}
                    className="text-text-muted hover:text-danger opacity-0 group-hover:opacity-100 transition-all p-1 hover:bg-surface rounded flex-shrink-0"
                  >
                    <Trash2 size={12} />
                  </button>
                )}
                {isLocked && <LockedRemoveButton by={inheritedFrom} padding="p-1" />}
              </div>

              {/* Collapsed settings panel */}
              {hasOptions && isExpanded && (
                <div className="border-t border-border-strong/30 divide-y divide-border-strong/20 ui2-panel:border-line ui2-panel:divide-line">
                  {optionDefs.map((opt) => (
                    <label
                      key={opt.key}
                      className="flex items-start gap-3 px-3 py-2.5 cursor-pointer hover:bg-bg-sidebar/40 transition-colors"
                    >
                      <div className="flex-1 min-w-0">
                        <div className="text-[12px] text-text-base font-medium leading-snug">
                          {opt.label}
                        </div>
                        <div className="text-[11px] text-text-muted mt-0.5 leading-relaxed">
                          {opt.description}
                        </div>
                      </div>
                      <div className="flex-shrink-0 pt-0.5">
                        <input
                          type="checkbox"
                          checked={opts[opt.key] as boolean}
                          onChange={(e) =>
                            onOptionChange!(id, { [opt.key]: e.target.checked })
                          }
                          className="w-4 h-4 accent-brand cursor-pointer"
                        />
                      </div>
                    </label>
                  ))}
                </div>
              )}
            </div>
          );
        })}
      </div>

      {/* Searchable add dropdown */}
      {adding && (
        <div className={`mt-2 bg-bg-input border border-border-strong/40 rounded-lg overflow-hidden ${UI2_PANEL_BOX}`}>
          {/* Search input */}
          <div className="flex items-center gap-2 px-3 py-2 border-b border-border-strong/40 ui2-panel:border-line">
            <Search size={12} className="text-text-muted shrink-0" />
            <input
              type="text"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") handleCancel();
                if (e.key === "Enter" && filteredAgents.length === 1) handleAdd(filteredAgents[0]!.id);
              }}
              placeholder="Search agents..."
              autoFocus
              className="flex-1 bg-transparent outline-none text-[13px] text-text-base placeholder-text-muted/50"
            />
            {search && (
              <button
                onClick={() => setSearch("")}
                className="text-text-muted hover:text-text-base transition-colors"
              >
                <X size={11} />
              </button>
            )}
          </div>

          {/* Results list */}
          <div className="max-h-48 overflow-y-auto custom-scrollbar py-1">
            {filteredAgents.length > 0 ? (
              filteredAgents.map((a) => (
                <button
                  key={a.id}
                  onClick={() => handleAdd(a.id)}
                  className="w-full flex items-center gap-2.5 px-3 py-2 hover:bg-bg-sidebar text-left transition-colors ui2-panel:hover:bg-hovered"
                >
                  <AgentIcon agentId={a.id} size={14} />
                  <div className="flex-1 min-w-0">
                    <span className="text-[13px] text-text-base font-medium">{a.label}</span>
                    {a.description && (
                      <span className="text-[11px] text-text-muted ml-2">{a.description}</span>
                    )}
                  </div>
                </button>
              ))
            ) : (
              <p className="text-[12px] text-text-muted italic px-3 py-3">
                {unaddedAgents.length === 0 ? "All agents already added." : "No agents match."}
              </p>
            )}
          </div>

          {/* Footer */}
          <div className="border-t border-border-strong/40 px-3 py-2 flex items-center justify-between ui2-panel:border-line">
            <span className="text-[11px] text-text-muted">
              {filteredAgents.length} of {unaddedAgents.length} agent{unaddedAgents.length !== 1 ? "s" : ""}
            </span>
            <button
              onClick={handleCancel}
              className="text-[11px] text-text-muted hover:text-text-base transition-colors"
            >
              Cancel
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
