import { attachedContexts, contextInstruction, contextProvenance } from "../../../../lib/contextRail";
import { summariseContext } from "../../../workspace/contexts/types";
import { useRail } from "./RailContext";
import { Act, Item, List, Muted, Note } from "./ui";

/**
 * The contexts the project's agents can read. "Tell the agent" adds a
 * short instruction that names the context, not its pages, to keep the
 * message small. Contexts that wait for approval point to the project.
 */
export function ContextsPanel({ onDone }: { onDone?: () => void }) {
  const rail = useRail();
  const { project, library, pageCounts } = rail.project;
  if (!project) return <Muted>Loading the project</Muted>;

  const pending = new Set(project.pending_contexts ?? []);
  const attached = attachedContexts(project);
  const bySlug = new Map(library.map((c) => [c.slug, c]));

  return (
    <>
      {attached.length === 0 ? (
        <Muted>No contexts are attached to this project.</Muted>
      ) : (
        <List label="Attached contexts">
          {attached.map((slug) => {
            const context = bySlug.get(slug);
            const name = context?.display_name || slug;
            const pages = pageCounts[slug];
            const detail = [
              pages === undefined ? (context ? summariseContext(context) : null) : `${pages} page${pages === 1 ? "" : "s"}`,
              contextProvenance(project, slug),
            ]
              .filter(Boolean)
              .join(" · ");
            return (
              <Item key={slug} title={name} detail={detail || undefined}>
                <Act
                  asksAgent
                  aria-label={`Tell the agent about ${name}`}
                  onClick={() => {
                    rail.insert(contextInstruction(name, slug));
                    onDone?.();
                  }}
                >
                  Tell the agent
                </Act>
              </Item>
            );
          })}
        </List>
      )}
      {pending.size > 0 && (
        <Note tone="warn">
          {pending.size === 1 ? "One context waits" : `${pending.size} contexts wait`} for approval in the project. Agents
          cannot read {pending.size === 1 ? "it" : "them"} until you attach {pending.size === 1 ? "it" : "them"}.
        </Note>
      )}
      <Note>The agent reads contexts through the Automatic MCP server. "Tell the agent" adds a short instruction, not the page text.</Note>
    </>
  );
}
