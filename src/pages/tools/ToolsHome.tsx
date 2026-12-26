import {
  ArrowRight,
  ChevronRight,
  FlaskConical,
  Gauge,
  Hash,
  Lightbulb,
  Mail,
  Puzzle,
  ServerCog,
  Sparkles,
  Wrench,
  type LucideIcon,
} from "lucide-react";
import { useUi2 } from "../../lib/ui2";
import { flag } from "../../lib/flags";
import { usePlugin } from "../../plugins/usePlugin";

interface ToolsHomeProps {
  onNavigate: (tab: string) => void;
}

interface ToolCard {
  tab: string;
  title: string;
  description: string;
  /** The description cut to one line, for the UI 2.0 list. */
  summary: string;
  icon: LucideIcon;
  classes: {
    cardHover: string;
    iconBg: string;
    iconBgHover: string;
    iconBorder: string;
    iconText: string;
    ctaText: string;
  };
}

const BASE_CARDS: ToolCard[] = [
  {
    tab: "usage",
    title: "Usage",
    description:
      "See how much of each Claude Code and Codex plan you have used, and when its limits reset.",
    summary: "See how much of each coding agent plan you have used.",
    icon: Gauge,
    classes: {
      cardHover: "hover:border-icon-agent/50",
      iconBg: "bg-icon-agent/10",
      iconBgHover: "group-hover:bg-icon-agent/20",
      iconBorder: "border-icon-agent/20",
      iconText: "text-icon-agent",
      ctaText: "text-icon-agent",
    },
  },
  {
    tab: "library-generator",
    title: "Library Generator",
    description:
      "Generate a new skill, command, rule, or sub-agent from a short description, then review and save.",
    summary: "Write a new skill, command, rule or sub-agent from a short description.",
    icon: Sparkles,
    classes: {
      cardHover: "hover:border-brand/50",
      iconBg: "bg-brand/10",
      iconBgHover: "group-hover:bg-brand/20",
      iconBorder: "border-brand/20",
      iconText: "text-brand",
      ctaText: "text-brand",
    },
  },
  {
    tab: "token-estimator",
    title: "Token Estimator",
    description:
      "Estimate token counts and per-call costs for files across Anthropic, OpenAI, and Google models.",
    summary: "Count tokens and compare what each model charges.",
    icon: Hash,
    classes: {
      cardHover: "hover:border-icon-skill/50",
      iconBg: "bg-icon-skill/10",
      iconBgHover: "group-hover:bg-icon-skill/20",
      iconBorder: "border-icon-skill/20",
      iconText: "text-icon-skill",
      ctaText: "text-icon-skill",
    },
  },
  {
    tab: "recommendations",
    title: "Insights",
    description:
      "Review tailored recommendations for skills, MCP servers, and templates based on your projects.",
    summary: "See what your projects could add or improve.",
    icon: Lightbulb,
    classes: {
      cardHover: "hover:border-icon-rule/50",
      iconBg: "bg-icon-rule/10",
      iconBgHover: "group-hover:bg-icon-rule/20",
      iconBorder: "border-icon-rule/20",
      iconText: "text-icon-rule",
      ctaText: "text-icon-rule",
    },
  },
  {
    tab: "mcp-setup",
    title: "MCP Setup",
    description:
      "Install Automatic's MCP server in Claude Code, Claude Desktop, Cursor, Codex, OpenCode, and other MCP-compatible tools.",
    summary: "Add Automatic's MCP server to other tools.",
    icon: Puzzle,
    classes: {
      cardHover: "hover:border-icon-mcp/50",
      iconBg: "bg-icon-mcp/10",
      iconBgHover: "group-hover:bg-icon-mcp/20",
      iconBorder: "border-icon-mcp/20",
      iconText: "text-icon-mcp",
      ctaText: "text-icon-mcp",
    },
  },
];

const DEV_SERVERS_CARD: ToolCard = {
  tab: "dev-servers",
  title: "Servers",
  description:
    "Start, stop, and monitor dev servers across all your projects.",
  summary: "Start, stop and watch dev servers across your projects.",
  icon: ServerCog,
  classes: {
    cardHover: "hover:border-icon-mcp/50",
    iconBg: "bg-icon-mcp/10",
    iconBgHover: "group-hover:bg-icon-mcp/20",
    iconBorder: "border-icon-mcp/20",
    iconText: "text-icon-mcp",
    ctaText: "text-icon-mcp",
  },
};

const MAILDEV_CARD: ToolCard = {
  tab: "maildev",
  title: "Maildev",
  description:
    "Catch outgoing SMTP mail in a local inbox during development, with a web UI and an MCP server.",
  summary: "Catch outgoing mail in a local inbox while you develop.",
  icon: Mail,
  classes: {
    cardHover: "hover:border-icon-mcp/50",
    iconBg: "bg-icon-mcp/10",
    iconBgHover: "group-hover:bg-icon-mcp/20",
    iconBorder: "border-icon-mcp/20",
    iconText: "text-icon-mcp",
    ctaText: "text-icon-mcp",
  },
};

const PLAYGROUND_CARD: ToolCard = {
  tab: "ai-playground",
  title: "AI Playground",
  description:
    "Chat directly with Anthropic, OpenAI, or Google models without leaving Automatic.",
  summary: "Chat with a model without leaving Automatic.",
  icon: FlaskConical,
  classes: {
    cardHover: "hover:border-icon-agent/50",
    iconBg: "bg-icon-agent/10",
    iconBgHover: "group-hover:bg-icon-agent/20",
    iconBorder: "border-icon-agent/20",
    iconText: "text-icon-agent",
    ctaText: "text-icon-agent",
  },
};

/** The tools as a plain list, in the style of the UI 2.0 Library page. */
function ToolList({ cards, onNavigate }: ToolsHomeProps & { cards: ToolCard[] }) {
  return (
    <div className="flex-1 h-full overflow-y-auto custom-scrollbar bg-bg-base">
      <div className="mx-auto max-w-[840px] px-5 py-7">
        <h1 className="text-[19px] font-semibold tracking-tight text-text-base">Tools</h1>
        <p className="mt-1 text-[13px] text-text-subtle">Helpers that do not belong to a single project.</p>
        <ul className="mt-6 overflow-hidden rounded-[10px] border border-line">
          {cards.map(({ tab, title, summary, icon: Icon }) => (
            <li key={tab} className="border-t border-line first:border-t-0">
              <button
                type="button"
                onClick={() => onNavigate(tab)}
                className="flex w-full items-center gap-3 px-3.5 py-2.5 text-left text-[13px] transition-colors hover:bg-hovered"
              >
                <Icon size={15} aria-hidden="true" className="shrink-0 text-text-subtle" />
                <span className="w-[124px] shrink-0 font-medium text-text-base">{title}</span>
                <span className="min-w-0 flex-1 truncate text-text-subtle">{summary}</span>
                <ChevronRight size={14} aria-hidden="true" className="shrink-0 text-text-subtle" />
              </button>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

export default function ToolsHome({ onNavigate }: ToolsHomeProps) {
  const ui2 = useUi2();
  const devServersEnabled = usePlugin("dev-servers");
  const maildevEnabled = usePlugin("maildev");

  const cards: ToolCard[] = [
    ...BASE_CARDS,
    ...(devServersEnabled ? [DEV_SERVERS_CARD] : []),
    ...(maildevEnabled ? [MAILDEV_CARD] : []),
    ...(flag("ai_playground") ? [PLAYGROUND_CARD] : []),
  ];

  if (ui2) return <ToolList cards={cards} onNavigate={onNavigate} />;

  return (
    <div className="flex-1 h-full overflow-y-auto p-8 custom-scrollbar bg-bg-base">
      <div className="max-w-5xl mx-auto space-y-8">
        {/* Header */}
        <div className="flex items-start gap-4">
          <div className="p-3 rounded-xl bg-brand/10 border border-brand/20 shrink-0">
            <Wrench size={20} className="text-brand" />
          </div>
          <div>
            <h1 className="text-2xl font-semibold text-text-base mb-2">Tools</h1>
            <p className="text-text-muted text-[13px] leading-relaxed max-w-2xl">
              Utilities that run inside Automatic — quick estimators, model chats, and
              other helpers that don't belong to a single project.
            </p>
          </div>
        </div>

        {/* Tool cards */}
        <div className="grid grid-cols-2 gap-4">
          {cards.map((card) => {
            const Icon = card.icon;
            const c = card.classes;
            return (
              <button
                key={card.tab}
                onClick={() => onNavigate(card.tab)}
                className={`bg-bg-input border border-border-strong/40 rounded-xl p-6 text-left ${c.cardHover} hover:bg-surface-hover transition-all group flex flex-col`}
              >
                <div className="flex items-start gap-3 mb-3">
                  <div
                    className={`p-2.5 ${c.iconBg} rounded-lg border ${c.iconBorder} flex-shrink-0 ${c.iconBgHover} transition-colors`}
                  >
                    <Icon size={20} className={c.iconText} />
                  </div>
                  <div className="flex-1 min-w-0">
                    <h3 className="text-[15px] font-semibold text-text-base leading-snug pt-0.5">
                      {card.title}
                    </h3>
                  </div>
                </div>
                <p className="text-[12px] text-text-muted leading-relaxed flex-1 mb-4">
                  {card.description}
                </p>
                <div
                  className={`w-full flex items-center justify-between gap-2 px-3 py-2 rounded-lg text-[12px] font-medium transition-all group/btn bg-bg-sidebar border border-transparent hover:border-border-strong/60 hover:bg-surface-hover ${c.ctaText}`}
                >
                  <span className="text-text-base">Open</span>
                  <ArrowRight
                    size={11}
                    className={`flex-shrink-0 opacity-40 group-hover/btn:opacity-100 group-hover/btn:translate-x-0.5 transition-all ${c.ctaText}`}
                  />
                </div>
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}
