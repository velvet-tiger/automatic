import { uiText } from "../../../../lib/i18n";
import { McpConnectionBadge } from "../../../../components/McpConnectionBadge";
import { loadoutCounts, loadoutLine } from "../../../../lib/contextRail";
import { useRail } from "./RailContext";
import { Act, Item, List, Muted, Note, Sub } from "./ui";

/**
 * What the project gives its agents: MCP servers with their connection
 * status, and counts of skills, rules, sub-agents and hooks. Read-only:
 * the app has no command that turns one project server off, so servers
 * are changed in the project.
 */
export function LoadoutPanel({ onDone }: { onDone?: () => void }) {
  const rail = useRail();
  const { project } = rail.project;
  if (!project) return <Muted>{uiText("Loading the project")}</Muted>;

  const disabled = project.disabled_mcp_servers ?? [];
  const servers = [...project.mcp_servers, ...disabled.filter((s) => !project.mcp_servers.includes(s))];
  const status = rail.mcpStatus.status === "loaded" ? rail.mcpStatus.value : {};

  return (
    <>
      <Sub>{uiText("MCP servers")}</Sub>
      {servers.length === 0 ? (
        <Muted>{uiText("The project has no MCP servers.")}</Muted>
      ) : (
        <List label={uiText("MCP servers")}>
          {servers.map((name) => (
            <Item key={name} title={name}>
              {disabled.includes(name) ? (
                <span className="shrink-0 text-[10px] font-medium text-text-muted">{uiText("Off")}</span>
              ) : (
                <McpConnectionBadge status={status[name]} />
              )}
            </Item>
          ))}
        </List>
      )}
      {rail.mcpStatus.status === "failed" && (
        <Note tone="error">{uiText("Could not read the connection status:")} {rail.mcpStatus.error}</Note>
      )}
      <Note>{uiText("MCP server changes apply to the next session or on resume. Turn servers on or off in the project.")}</Note>
      <Sub>{uiText("Loaded")}</Sub>
      <List label={uiText("Loaded")}>
        <Item title={loadoutLine(loadoutCounts(project))}>
          <Act
            onClick={() => {
              rail.openSkills();
              onDone?.();
            }}
          >
            {uiText("Run a skill")}
          </Act>
        </Item>
      </List>
    </>
  );
}
