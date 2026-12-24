import { uiText } from "../lib/i18n";
import { useState, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Bot,
  Code,
  Server,
  ScrollText,
  LayoutTemplate,
  Layers,
  RefreshCw,
  AlertCircle,
  Plus,
  Puzzle,
  Store,
} from "lucide-react";

interface ConfigSection {
  id: string;
  label: string;
  description: string;
  helpText: string;
  icon: React.ElementType;
  iconColorClass: string;
  iconBgClass: string;
  borderHoverClass: string;
  count: number | null;
  countLabel: string;
  primaryAction: {
    label: string;
    tab: string;
  };
  secondaryActions: {
    label: string;
    tab: string;
    icon: React.ElementType;
  }[];
}

interface ConfigurationDashboardProps {
  onNavigate: (tab: string) => void;
}

export default function ConfigurationDashboard({ onNavigate }: ConfigurationDashboardProps) {
  const [counts, setCounts] = useState<Record<string, number>>({});
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    loadCounts();
  }, []);

  const loadCounts = async () => {
    setLoading(true);
    try {
      const [agentsJson, skills, mcpServers, rules, templates, projectTemplates] = await Promise.all([
        invoke<string>("list_agents_with_projects").catch(() => "[]"),
        invoke<unknown[]>("get_skills").catch(() => [] as unknown[]),
        invoke<string[]>("list_mcp_server_configs").catch(() => [] as string[]),
        invoke<unknown[]>("get_rules").catch(() => [] as unknown[]),
        invoke<string[]>("get_instructions").catch(() => [] as string[]),
        invoke<string[]>("get_templates").catch(() => [] as string[]),
      ]);

      let agentCount = 0;
      try {
        const parsed = JSON.parse(agentsJson) as unknown[];
        agentCount = parsed.length;
      } catch {
        agentCount = 0;
      }

      setCounts({
        agents: agentCount,
        skills: skills.length,
        mcp: mcpServers.length,
        rules: rules.length,
        templates: templates.length,
        projectTemplates: projectTemplates.length,
      });
      setError(null);
    } catch (err: any) {
      setError(uiText("Failed to load configuration data: {0}", err));
    } finally {
      setLoading(false);
    }
  };

  const SECTIONS: ConfigSection[] = [
    {
      id: "agents",
      label: uiText("Providers"),
      description: uiText("Connected AI providers and their project associations."),
      helpText:
        "Providers are AI tools like Claude Code, Cursor, or custom bots linked to your projects. Automatic syncs configuration to each provider's expected directory.",
      icon: Bot,
      iconColorClass: "text-icon-agent",
      iconBgClass: "bg-icon-agent/10 group-hover:bg-icon-agent/20",
      borderHoverClass: "hover:border-icon-agent/50",
      count: counts.agents ?? null,
      countLabel: "configured",
      primaryAction: { label: uiText("View Providers"), tab: "agents" },
      secondaryActions: [],
    },
    {
      id: "skills",
      label: uiText("Skills"),
      description: uiText("Reusable instructions and capabilities for your agents."),
      helpText:
        "Skills are markdown documents containing instructions, workflows, or domain knowledge loaded into agent context. Install community skills or write your own.",
      icon: Code,
      iconColorClass: "text-icon-skill",
      iconBgClass: "bg-icon-skill/10 group-hover:bg-icon-skill/20",
      borderHoverClass: "hover:border-icon-skill/50",
      count: counts.skills ?? null,
      countLabel: "installed",
      primaryAction: { label: uiText("Manage Skills"), tab: "skills" },
      secondaryActions: [
        { label: uiText("Browse Skill Store"), tab: "skill-store", icon: Store },
      ],
    },
    {
      id: "mcp",
      label: uiText("MCP Servers"),
      description: uiText("Model Context Protocol server connections for your agents."),
      helpText:
        "MCP servers extend agent capabilities with tools like GitHub, databases, web search, and more. Automatic manages and syncs server configs across projects.",
      icon: Server,
      iconColorClass: "text-icon-mcp",
      iconBgClass: "bg-icon-mcp/10 group-hover:bg-icon-mcp/20",
      borderHoverClass: "hover:border-icon-mcp/50",
      count: counts.mcp ?? null,
      countLabel: "connected",
      primaryAction: { label: uiText("Manage MCP Servers"), tab: "mcp" },
      secondaryActions: [
        { label: uiText("Discover MCP Servers"), tab: "discover-mcp", icon: Store },
      ],
    },
    {
      id: "rules",
      label: uiText("Rules"),
      description: uiText("Persistent instructions injected into every agent session."),
      helpText:
        "Rules are always-on instructions automatically prepended to agent context. Use them for team conventions, style guides, or project-wide constraints.",
      icon: ScrollText,
      iconColorClass: "text-icon-rule",
      iconBgClass: "bg-icon-rule/10 group-hover:bg-icon-rule/20",
      borderHoverClass: "hover:border-icon-rule/50",
      count: counts.rules ?? null,
      countLabel: "active",
      primaryAction: { label: uiText("Manage Rules"), tab: "rules" },
      secondaryActions: [],
    },
    {
      id: "templates",
      label: uiText("Instructions"),
      description: uiText("Reusable instruction templates for agent prompts and tasks."),
      helpText:
        "Instruction templates are reusable text blocks you can reference in agent sessions. Great for recurring workflows, review checklists, or structured prompts.",
      icon: LayoutTemplate,
      iconColorClass: "text-icon-file-template",
      iconBgClass: "bg-icon-file-template/10 group-hover:bg-icon-file-template/20",
      borderHoverClass: "hover:border-icon-file-template/50",
      count: counts.templates ?? null,
      countLabel: "saved",
      primaryAction: { label: uiText("Manage Instructions"), tab: "instructions" },
      secondaryActions: [],
    },
    {
      id: "templates",
      label: uiText("Project Templates"),
      description: uiText("Scaffold new projects from pre-built configuration bundles."),
      helpText:
        "Project templates bundle skills, MCP servers, rules, and instructions into a reusable starting point. Create new projects in seconds with the right tools pre-configured.",
      icon: Layers,
      iconColorClass: "text-icon-file-template",
      iconBgClass: "bg-icon-file-template/10 group-hover:bg-icon-file-template/20",
      borderHoverClass: "hover:border-icon-file-template/50",
      count: counts.projectTemplates ?? null,
      countLabel: "templates",
      primaryAction: { label: uiText("Manage Templates"), tab: "templates" },
      secondaryActions: [
        { label: uiText("Discover Templates"), tab: "discover-templates", icon: Store },
      ],
    },
  ];

  if (loading) {
    return (
      <div className="flex-1 flex items-center justify-center h-full bg-bg-base">
        <div className="flex items-center gap-2 text-text-muted">
          <RefreshCw size={16} className="animate-spin" />
          <span>{uiText("Loading configuration...")}</span>
        </div>
      </div>
    );
  }

  return (
    <div className="flex-1 h-full overflow-y-auto p-8 custom-scrollbar bg-bg-base">
      <div className="max-w-5xl mx-auto space-y-8">

        {error && (
          <div className="bg-red-500/10 text-red-400 p-4 rounded-md border border-red-500/20 flex items-start gap-3">
            <AlertCircle size={16} className="mt-0.5 shrink-0" />
            <div className="text-sm">{error}</div>
          </div>
        )}

        {/* Header */}
        <div>
          <h1 className="text-2xl font-semibold text-text-base mb-2">{uiText("Configuration")}</h1>
          <p className="text-text-muted text-sm">
            {uiText("Your local set of capabilities — skills, instructions, rules, MCP servers, and templates that power your AI agents.")}
          </p>
        </div>

        {/* Quick-add strip */}
        <div className="flex flex-wrap gap-2">
          {[
            { label: uiText("New Skill"), tab: "skills", icon: Code },
            { label: uiText("New Rule"), tab: "rules", icon: ScrollText },
            { label: uiText("New Instruction"), tab: "instructions", icon: LayoutTemplate },
            { label: uiText("Add MCP Server"), tab: "mcp", icon: Server },
            { label: uiText("New Project Template"), tab: "templates", icon: Layers },
          ].map(({ label, tab }) => (
            <button
              key={tab}
              onClick={() => onNavigate(tab)}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] font-medium bg-bg-input border border-border-strong/40 text-text-muted hover:text-text-base hover:border-border-strong transition-colors"
            >
              <Plus size={12} />
              {label}
            </button>
          ))}
        </div>

        {/* Section cards */}
        <div className="grid grid-cols-3 gap-4">
          {SECTIONS.map((section) => {
            const Icon = section.icon;
            return (
              <div
                key={section.id}
                className={`group bg-bg-input border border-border-strong/40 rounded-xl p-5 flex flex-col transition-all ${section.borderHoverClass}`}
              >
                {/* Header row */}
                <div className="flex items-center gap-3 mb-3">
                  <div className={`p-2 rounded-lg transition-colors shrink-0 ${section.iconBgClass}`}>
                    <Icon size={16} className={section.iconColorClass} />
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="text-[13px] font-semibold text-text-base leading-snug truncate">
                      {section.label}
                    </div>
                    {section.count !== null && (
                      <div className="text-[11px] text-text-muted">
                        <span className={`font-semibold ${section.iconColorClass}`}>{section.count}</span>
                        {" "}{section.countLabel}
                      </div>
                    )}
                  </div>
                </div>

                {/* Help text */}
                <p className="text-[11px] text-text-muted leading-relaxed flex-1 mb-4">{section.helpText}</p>

                {/* Actions */}
                <div className="flex flex-col gap-1.5 border-t border-border-strong/30 pt-3">
                  <button
                    onClick={() => onNavigate(section.primaryAction.tab)}
                    className={`flex items-center justify-center gap-1.5 w-full px-3 py-1.5 rounded-md text-[11px] font-medium bg-surface border border-border-strong/60 hover:border-border-strong hover:bg-surface-hover transition-colors ${section.iconColorClass}`}
                  >
                    <Icon size={11} />
                    {section.primaryAction.label}
                  </button>
                  {section.secondaryActions.map((action) => {
                    const ActionIcon = action.icon;
                    return (
                      <button
                        key={action.tab}
                        onClick={() => onNavigate(action.tab)}
                        className="flex items-center justify-center gap-1.5 w-full px-3 py-1.5 rounded-md text-[11px] font-medium bg-surface border border-border-strong/60 text-text-muted hover:text-text-base hover:border-border-strong hover:bg-surface-hover transition-colors"
                      >
                        <ActionIcon size={11} />
                        {action.label}
                      </button>
                    );
                  })}
                </div>
              </div>
            );
          })}
        </div>

        {/* Discover callout */}
        <div className="bg-bg-input border border-border-strong/40 rounded-xl p-6">
          <div className="flex items-start gap-4">
            <div className="p-3 bg-brand/10 rounded-lg shrink-0">
              <Puzzle size={20} className="text-brand" />
            </div>
            <div className="flex-1 min-w-0">
              <h3 className="text-[14px] font-semibold text-text-base mb-1">{uiText("Extend your configuration")}</h3>
              <p className="text-[13px] text-text-muted leading-relaxed mb-4">
                {uiText("Discover community-built skills, project templates, and MCP server configs you can install with one click.")}
              </p>
              <div className="flex flex-wrap gap-2">
                {[
                  { label: uiText("Browse Skills"), tab: "skill-store", icon: Code },
                  { label: uiText("Browse Templates"), tab: "discover-templates", icon: Layers },
                  { label: uiText("Browse MCP Servers"), tab: "discover-mcp", icon: Server },
                  { label: uiText("Collections"), tab: "discover-collections", icon: Store },
                ].map(({ label, tab, icon: Icon }) => (
                  <button
                    key={tab}
                    onClick={() => onNavigate(tab)}
                    className="flex items-center gap-1.5 px-3 py-1.5 rounded-md text-[12px] font-medium bg-brand/10 border border-brand/20 text-brand hover:bg-brand/20 hover:border-brand/40 transition-colors"
                  >
                    <Icon size={12} />
                    {label}
                  </button>
                ))}
              </div>
            </div>
          </div>
        </div>

      </div>
    </div>
  );
}
