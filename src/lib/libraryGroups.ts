import {
  BookMarked,
  Bot,
  ClipboardList,
  Code,
  Layers,
  LayoutTemplate,
  MessagesSquare,
  Plug,
  ScrollText,
  Server,
  Terminal,
  Webhook,
  Wrench,
  type LucideIcon,
} from "lucide-react";

export interface LibrarySection {
  /** The tab the section opens. */
  tab: string;
  title: string;
  description: string;
  icon: LucideIcon;
}

export interface LibraryGroup {
  title: string;
  sections: readonly LibrarySection[];
}

/** The Library's sections as UI 2.0 groups them, in the sidebar and on the overview. */
export const LIBRARY_GROUPS = [
  {
    title: "Set up projects",
    sections: [
      { tab: "templates", title: "Templates", description: "Starting points for new projects", icon: LayoutTemplate },
      { tab: "profiles", title: "Profiles", description: "Sets of settings shared by several projects", icon: Layers },
      { tab: "contexts", title: "Contexts", description: "Reference material agents read on demand", icon: BookMarked },
    ],
  },
  {
    title: "Guide agents",
    sections: [
      { tab: "instructions", title: "Instructions", description: "The main guidance file for each project", icon: ClipboardList },
      { tab: "rules", title: "Rules", description: "Standards every agent follows", icon: ScrollText },
      { tab: "subagents", title: "Sub-Agents", description: "Specialists an agent can hand work to", icon: MessagesSquare },
      { tab: "commands", title: "Commands", description: "Shortcuts for prompts you repeat", icon: Terminal },
      { tab: "hooks", title: "Hooks", description: "Scripts that run on agent events", icon: Webhook },
      { tab: "skills", title: "Skills", description: "Workflows agents load when needed", icon: Code },
    ],
  },
  {
    title: "Connect",
    sections: [
      { tab: "integrations", title: "Integrations", description: "Apps your agents can use, with one sign-in", icon: Plug },
      { tab: "mcp", title: "MCP Servers", description: "Databases, APIs and search for agents", icon: Server },
      { tab: "providers", title: "Providers", description: "The coding agents you use", icon: Bot },
      { tab: "tools", title: "Tools", description: "Developer tools found on this computer", icon: Wrench },
    ],
  },
] as const satisfies readonly LibraryGroup[];

/** The tab of any Library section. */
export type LibraryTab = (typeof LIBRARY_GROUPS)[number]["sections"][number]["tab"];
