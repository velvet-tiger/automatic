import type { LucideIcon } from "lucide-react";
import { Code, ScrollText, Server } from "lucide-react";
import { readableName, serverHost, type Integration } from "../../lib/integrations";
import { LIST_BOX, SECTION_LABEL } from "./styles";

interface Part {
  key: string;
  icon: LucideIcon;
  colour: string;
  name: string;
  detail: string | null;
  kind: string;
}

function partsOf(item: Integration): Part[] {
  return [
    ...item.servers.map((server) => ({
      key: `server:${server.name}`,
      icon: Server,
      colour: "text-icon-mcp",
      name: server.name,
      detail: server.needs_sign_in ? serverHost(server) : `${serverHost(server)}, no sign-in`,
      kind: "MCP server",
    })),
    ...item.skills.map((skill) => ({
      key: `skill:${skill.name}`,
      icon: Code,
      colour: "text-icon-skill",
      name: skill.name,
      detail: skill.description || null,
      kind: "Skill",
    })),
    ...item.rules.map((rule) => ({
      key: `rule:${rule}`,
      icon: ScrollText,
      colour: "text-icon-rule",
      name: readableName(rule),
      detail: null,
      kind: "Rule",
    })),
  ];
}

/** Everything an integration sets up: its servers, skills and rules. */
export function IncludedList({ item }: { item: Integration }) {
  return (
    <section>
      <span className={SECTION_LABEL}>What's included</span>
      <ul className={LIST_BOX}>
        {partsOf(item).map(({ key, icon: Icon, colour, name, detail, kind }) => (
          <li key={key} className="flex items-center gap-3 px-3 py-2">
            <Icon size={14} aria-hidden="true" className={`shrink-0 ${colour} ui2:text-text-subtle`} />
            <div className="min-w-0 flex-1">
              <span className="block truncate text-[13px] text-text-base">{name}</span>
              {detail && (
                <span className="block truncate text-[11px] text-text-muted" title={detail}>
                  {detail}
                </span>
              )}
            </div>
            <span className="shrink-0 text-[11px] text-text-muted">{kind}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}
