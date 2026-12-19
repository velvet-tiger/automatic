import type { ReactNode } from "react";
import { parseBranches, parseRemotes, parseStashes, parseTags, type Branches, type RemoteBranch } from "./gitTypes";
import { isoAgo, shortHash, trackText } from "./logic";
import { Box, EmptyLine, Pill, ReadView, SectionHead } from "./parts";
import { useGitRead } from "./useGitRead";
import { sessionForBranch, type GitLinks } from "./links";

/** A row in a list box. */
function Row({ children, title }: { children: ReactNode; title?: string }) {
  return (
    <li title={title} className="flex items-center gap-2 px-3 py-2 text-[12px] border-b border-border-strong/40 last:border-b-0">
      {children}
    </li>
  );
}

function Sub({ children }: { children: ReactNode }) {
  return <span className="text-[11px] text-text-muted whitespace-nowrap">{children}</span>;
}

/** The Branches tab: local branches with their tracking state, then remote branches by remote. */
export function BranchesTab({ projectKey, tick, links }: { projectKey: string; tick: number; links: GitLinks }) {
  const read = useGitRead("git_branches", { project: projectKey }, parseBranches, projectKey, tick);
  return <ReadView read={read} what="the branches">{(branches) => <BranchLists branches={branches} links={links} />}</ReadView>;
}

const LINK_BUTTON =
  "shrink-0 h-6 px-2 rounded-md border border-border-strong/50 text-[11px] text-text-base hover:bg-surface-hover";

/** Remote branches grouped by remote, in the order the remotes first appear. */
export function byRemote(branches: readonly RemoteBranch[]): [string, RemoteBranch[]][] {
  const groups = new Map<string, RemoteBranch[]>();
  for (const branch of branches) groups.set(branch.remote, [...(groups.get(branch.remote) ?? []), branch]);
  return [...groups.entries()];
}

function BranchLists({ branches, links }: { branches: Branches; links: GitLinks }) {
  const now = Date.now();
  return (
    <div className="overflow-y-auto custom-scrollbar h-full pr-1">
      <SectionHead label="Local branches" note={branches.local.length} />
      {branches.local.length === 0 ? (
        <EmptyLine>No branches yet. The first commit makes one.</EmptyLine>
      ) : (
        <Box>
          <ul aria-label="Local branches">
            {branches.local.map((branch) => (
              <Row key={branch.fullRef} title={branch.worktree ?? undefined}>
                <span className="min-w-0 flex-1 flex items-center gap-1.5">
                  <span className="truncate font-mono text-text-base">{branch.name}</span>
                  {branch.current && <Pill tone="info">current</Pill>}
                  {branch.sessionWorktree && <Pill tone="info">session worktree</Pill>}
                  {branch.worktree !== null && !branch.sessionWorktree && <Pill tone="muted">in another worktree</Pill>}
                  {branch.merged && !branch.current && <Pill tone="ok">merged</Pill>}
                </span>
                <Sub>{trackText(branch)}</Sub>
                <Sub>{isoAgo(branch.date, now)}</Sub>
                <OpenSessionButton branch={branch.name} worktree={branch.worktree} links={links} />
              </Row>
            ))}
          </ul>
        </Box>
      )}
      {byRemote(branches.remote).map(([remote, list]) => (
        <div key={remote}>
          <SectionHead label="Remote branches" note={remote} />
          <Box>
            <ul aria-label={`Remote branches on ${remote}`}>
              {list.map((branch) => (
                <Row key={branch.fullRef}>
                  <span className="min-w-0 flex-1 truncate font-mono text-text-base">{branch.name}</span>
                  <Sub>{shortHash(branch.head)}</Sub>
                  <Sub>{isoAgo(branch.date, now)}</Sub>
                </Row>
              ))}
            </ul>
          </Box>
        </div>
      ))}
    </div>
  );
}

/** "Open session" for a branch a session works on, while agents are on. */
function OpenSessionButton({ branch, worktree, links }: { branch: string; worktree: string | null; links: GitLinks }) {
  const { sessions, openSession } = links;
  if (sessions === undefined || openSession === undefined) return null;
  const session = sessionForBranch(sessions, branch, worktree);
  if (session === null) return null;
  return (
    <button type="button" onClick={() => openSession(session.id)} className={LINK_BUTTON}>
      Open session
    </button>
  );
}

/** The Remotes tab: each remote's addresses, and the GitHub repository it names. */
export function RemotesTab({ projectKey, tick, links }: { projectKey: string; tick: number; links: GitLinks }) {
  const read = useGitRead("git_remotes", { project: projectKey }, parseRemotes, projectKey, tick);
  return (
    <ReadView read={read} what="the remotes">
      {(remotes) =>
        remotes.length === 0 ? (
          <EmptyLine>This repository has no remotes.</EmptyLine>
        ) : (
          <div className="overflow-y-auto custom-scrollbar h-full pr-1">
            <SectionHead label="Remotes" note={remotes.length} />
            <Box>
              <ul aria-label="Remotes">
                {remotes.map((remote) => (
                  <Row key={remote.name}>
                    <span className="min-w-0 flex-1">
                      <span className="block truncate">
                        <span className="font-mono text-text-base">{remote.name}</span>
                        {remote.fetchUrl !== null && <span className="text-text-muted"> · {remote.fetchUrl}</span>}
                      </span>
                      {remote.pushUrl !== null && <span className="block truncate text-[11px] text-text-muted">Pushes to {remote.pushUrl}</span>}
                    </span>
                    {remote.github !== null && (
                      <Pill tone="info" title={`${remote.github.owner}/${remote.github.name} on GitHub`}>
                        GitHub
                      </Pill>
                    )}
                    {remote.github !== null && links.openPulls !== undefined && (
                      <button type="button" onClick={links.openPulls} className={LINK_BUTTON}>
                        Pull requests
                      </button>
                    )}
                  </Row>
                ))}
              </ul>
            </Box>
          </div>
        )
      }
    </ReadView>
  );
}

/** The Stashes tab: every stash, newest first, with the branch it was made on. */
export function StashesTab({ projectKey, tick }: { projectKey: string; tick: number }) {
  const read = useGitRead("git_stashes", { project: projectKey }, parseStashes, projectKey, tick);
  const now = Date.now();
  return (
    <ReadView read={read} what="the stashes">
      {(stashes) =>
        stashes.length === 0 ? (
          <EmptyLine>No stashes.</EmptyLine>
        ) : (
          <div className="overflow-y-auto custom-scrollbar h-full pr-1">
            <SectionHead label="Stashes" note={stashes.length} />
            <Box>
              <ul aria-label="Stashes">
                {stashes.map((stash) => (
                  <Row key={stash.hash} title={stash.hash}>
                    <span className="min-w-0 flex-1 truncate text-text-base">{stash.message}</span>
                    <Sub>
                      {stash.branch !== null ? `on ${stash.branch} · ` : ""}
                      {isoAgo(stash.timestamp, now)} · {stash.files === 1 ? "1 file" : `${stash.files} files`}
                    </Sub>
                    <span className="font-mono text-[11px] text-text-muted">{shortHash(stash.hash)}</span>
                  </Row>
                ))}
              </ul>
            </Box>
            <p className="mt-2 text-[11px] text-text-muted">Every worktree and agent session shares this list.</p>
          </div>
        )
      }
    </ReadView>
  );
}

/** The Tags tab: every tag, newest first. */
export function TagsTab({ projectKey, tick }: { projectKey: string; tick: number }) {
  const read = useGitRead("git_tags", { project: projectKey }, parseTags, projectKey, tick);
  const now = Date.now();
  return (
    <ReadView read={read} what="the tags">
      {(tags) =>
        tags.length === 0 ? (
          <EmptyLine>No tags.</EmptyLine>
        ) : (
          <div className="overflow-y-auto custom-scrollbar h-full pr-1">
            <SectionHead label="Tags" note={tags.length} />
            <Box>
              <ul aria-label="Tags">
                {tags.map((tag) => (
                  <Row key={tag.name} title={tag.subject}>
                    <span className="font-mono text-text-base">{tag.name}</span>
                    <span className="min-w-0 flex-1 truncate text-[11px] text-text-muted">{tag.subject}</span>
                    <Sub>
                      {tag.annotated ? "annotated" : "lightweight"} · {isoAgo(tag.date, now)}
                    </Sub>
                    <span className="font-mono text-[11px] text-text-muted">{shortHash(tag.target)}</span>
                  </Row>
                ))}
              </ul>
            </Box>
          </div>
        )
      }
    </ReadView>
  );
}
