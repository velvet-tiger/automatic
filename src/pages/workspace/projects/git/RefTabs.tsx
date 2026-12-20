import { useState, type ReactNode } from "react";
import { ChevronRight } from "lucide-react";
import { FooterSelect } from "../../../../components/FooterSelect";
import {
  parseBranches,
  parseDeleteOutcome,
  parseNothing,
  parsePushOutcome,
  parseRemotes,
  parseStashes,
  parseTags,
  parseText,
  type Branches,
  type GitStatus,
  type IntegrateAction,
  type LocalBranch,
  type RemoteBranch,
  type StashEntry,
  type TagInfo,
} from "./gitTypes";
import { useGitWrite } from "./useGitWrite";
import { ActionButton, ConfirmPanel, NameForm, OptionBox, RowMenu, SubmitButton, useCopy } from "./writeParts";
import { hasChanges, LOCAL_PUSH_REASON, localNameFor, pushBlockText } from "./writeLogic";
import { groupByPrefix, isoAgo, parseOpenGroups, shortHash, trackText, type BranchListEntry, type ListedBranch } from "./logic";
import { Box, EmptyLine, Pill, ReadView, SectionHead } from "./parts";
import { useGitRead } from "./useGitRead";
import { sessionForBranch, type GitLinks } from "./links";
import { RemotePicker, usePushFlow } from "./NetworkActions";
import { IntegratePanel } from "./OperationViews";

/** A remote's name, and why Automatic refuses to push to it (null when it may). */
interface RemoteChoice {
  name: string;
  blocked: string | null;
}

/** The repository's remotes, read with the tab. Empty until read. */
function useRemoteNames(projectKey: string, tick: number): RemoteChoice[] {
  const read = useGitRead("git_remotes", { project: projectKey }, parseRemotes, projectKey, tick);
  const value = read.status === "loaded" ? read.value : read.status === "failed" ? read.last : null;
  return (value ?? []).map((r) => ({ name: r.name, blocked: pushBlockText(r.pushBlock) }));
}

function Sub({ children }: { children: ReactNode }) {
  return <span className="text-[11px] text-text-muted whitespace-nowrap">{children}</span>;
}

/** The Branches tab: local branches with their tracking state and actions, then remote branches by remote. */
export function BranchesTab({ projectKey, status, tick, links }: { projectKey: string; status: GitStatus; tick: number; links: GitLinks }) {
  const read = useGitRead("git_branches", { project: projectKey }, parseBranches, projectKey, tick);
  const remotes = useRemoteNames(projectKey, tick);
  return (
    <ReadView read={read} what="the branches">
      {(branches) => <BranchLists projectKey={projectKey} branches={branches} status={status} links={links} remotes={remotes} />}
    </ReadView>
  );
}

const LINK_BUTTON =
  "shrink-0 h-6 px-2 rounded-md border border-border-strong/50 text-[11px] text-text-base hover:bg-surface-hover";

/** Remote branches grouped by remote, in the order the remotes first appear. */
export function byRemote(branches: readonly RemoteBranch[]): [string, RemoteBranch[]][] {
  const groups = new Map<string, RemoteBranch[]>();
  for (const branch of branches) groups.set(branch.remote, [...(groups.get(branch.remote) ?? []), branch]);
  return [...groups.entries()];
}

/** A remote branch's name without its remote, so `origin/claude/x` groups under `claude`. */
function withoutRemote(branch: RemoteBranch): string {
  const lead = `${branch.remote}/`;
  return branch.name.startsWith(lead) ? branch.name.slice(lead.length) : branch.name;
}

/** localStorage key, per project, for the branch groups the user opened. */
const OPEN_GROUPS_STORAGE_KEY = "automatic.git.openBranchGroups";

function loadOpenGroups(projectKey: string): Set<string> {
  try {
    return new Set(parseOpenGroups(localStorage.getItem(`${OPEN_GROUPS_STORAGE_KEY}.${projectKey}`)));
  } catch (err) {
    console.error("Could not read the open branch groups:", err);
    return new Set();
  }
}

function saveOpenGroups(projectKey: string, open: ReadonlySet<string>): void {
  try {
    localStorage.setItem(`${OPEN_GROUPS_STORAGE_KEY}.${projectKey}`, JSON.stringify([...open]));
  } catch (err) {
    console.error("Could not save the open branch groups:", err);
  }
}

/** Which branch groups are open. Groups start closed; the choice is kept per project across visits. */
interface OpenGroups {
  isOpen: (id: string) => boolean;
  toggle: (id: string) => void;
}

function useOpenGroups(projectKey: string): OpenGroups {
  const [state, setState] = useState(() => ({ key: projectKey, open: loadOpenGroups(projectKey) }));
  const open = state.key === projectKey ? state.open : loadOpenGroups(projectKey);
  return {
    isOpen: (id) => open.has(id),
    toggle: (id) => {
      const next = new Set(open);
      if (!next.delete(id)) next.add(id);
      saveOpenGroups(projectKey, next);
      setState({ key: projectKey, open: next });
    },
  };
}

/**
 * A branch list with branches that share a prefix under a header that opens
 * and closes them. `row` draws one branch; `nested` is true inside a group.
 */
function GroupedList<T>({
  label,
  entries,
  groupId,
  groups,
  row,
}: {
  label: string;
  entries: BranchListEntry<T>[];
  groupId: (prefix: string) => string;
  groups: OpenGroups;
  row: (item: ListedBranch<T>, nested: boolean) => ReactNode;
}) {
  return (
    <ul aria-label={label}>
      {entries.map((entry) => {
        if (entry.kind === "branch") return row(entry.item, false);
        const id = groupId(entry.prefix);
        const open = groups.isOpen(id);
        return (
          <li key={`group:${entry.prefix}`} className="border-b border-border-strong/40 last:border-b-0">
            <button
              type="button"
              aria-expanded={open}
              onClick={() => groups.toggle(id)}
              className="flex w-full items-center gap-2 px-3 py-2 text-left text-[12px] hover:bg-surface-hover"
            >
              <ChevronRight size={13} aria-hidden="true" className={`shrink-0 text-text-muted transition-transform ${open ? "rotate-90" : ""}`} />
              <span className="min-w-0 flex-1 truncate font-mono text-text-base">{entry.prefix}/</span>
              <Sub>{`${entry.items.length} branches`}</Sub>
            </button>
            {open && (
              <ul aria-label={`${entry.prefix}/ branches`} className="border-t border-border-strong/40">
                {entry.items.map((item) => row(item, true))}
              </ul>
            )}
          </li>
        );
      })}
    </ul>
  );
}

/** What a local branch row shows below it: a form or a question. */
type BranchPanel = { kind: "rename" } | { kind: "delete" } | { kind: "switch" } | { kind: "integrate"; action: IntegrateAction } | null;

function BranchLists({ projectKey, branches, status, links, remotes }: { projectKey: string; branches: Branches; status: GitStatus; links: GitLinks; remotes: RemoteChoice[] }) {
  const write = useGitWrite();
  const now = Date.now();
  const [creating, setCreating] = useState(false);
  const localNames = new Set(branches.local.map((b) => b.name));
  const [asking, setAsking] = useState<RemoteBranch | null>(null);
  const checkout = async (branch: RemoteBranch, changes: SwitchChoice) => {
    const result = await write.run(`Checking out ${branch.name}`, "git_checkout_remote", { remoteRef: branch.fullRef, local: localNameFor(branch), changes }, parseNothing);
    if (result.ok) setAsking(null);
  };
  const askCheckout = (branch: RemoteBranch) => (write.dirty ? setAsking(branch) : void checkout(branch, "bring"));
  const groups = useOpenGroups(projectKey);
  return (
    <div className="overflow-y-auto custom-scrollbar h-full pr-1">
      <div className="flex items-center gap-2 mb-1.5">
        <div className="flex-1">
          <SectionHead label="Local branches" note={branches.local.length} />
        </div>
        <ActionButton onClick={() => setCreating(true)}>New branch</ActionButton>
      </div>
      {creating && <NewBranchForm branches={branches} start={null} onDone={() => setCreating(false)} />}
      {branches.worktreesUnavailable !== null && (
        <p role="note" className="mt-1 text-[11px] text-text-muted">
          {branches.worktreesUnavailable}
        </p>
      )}
      {branches.local.length === 0 ? (
        <EmptyLine>No branches yet. The first commit makes one.</EmptyLine>
      ) : (
        <Box>
          <GroupedList
            label="Local branches"
            entries={groupByPrefix(branches.local, (b) => b.name)}
            groupId={(prefix) => `local:${prefix}`}
            groups={groups}
            row={({ branch, label }, nested) => (
              <LocalBranchRow key={branch.fullRef} projectKey={projectKey} branch={branch} label={label} nested={nested} status={status} links={links} now={now} remotes={remotes} />
            )}
          />
        </Box>
      )}
      <p className="mt-2 text-[11px] text-text-muted">A branch checked out in another worktree cannot be switched to here.</p>
      {byRemote(branches.remote).map(([remote, list]) => (
        <div key={remote}>
          <SectionHead label="Remote branches" note={remote} />
          <Box>
            <GroupedList
              label={`Remote branches on ${remote}`}
              entries={groupByPrefix(list, (b) => withoutRemote(b))}
              groupId={(prefix) => `remote:${remote}:${prefix}`}
              groups={groups}
              row={({ branch, label }, nested) => {
                const local = localNameFor(branch);
                const exists = localNames.has(local);
                return (
                  <li key={branch.fullRef} title={nested ? branch.name : undefined} className="border-b border-border-strong/40 last:border-b-0">
                    <div className={`flex items-center gap-2 py-2 pr-3 text-[12px] ${nested ? "pl-8" : "pl-3"}`}>
                      <span className="min-w-0 flex-1 truncate font-mono text-text-base">{nested ? label : branch.name}</span>
                      <Sub>{shortHash(branch.head)}</Sub>
                      <Sub>{isoAgo(branch.date, now)}</Sub>
                      {!local.endsWith("HEAD") && (
                        <ActionButton
                          onClick={() => askCheckout(branch)}
                          disabled={exists}
                          label={`Check out ${branch.name}`}
                          title={exists ? `A local branch named ${local} exists. Switch to it instead.` : `Makes a local branch ${local} that tracks it`}
                        >
                          Check out
                        </ActionButton>
                      )}
                    </div>
                    {asking?.fullRef === branch.fullRef && (
                      <SwitchQuestion target={local} onChoose={(changes) => void checkout(branch, changes)} onCancel={() => setAsking(null)} />
                    )}
                  </li>
                );
              }}
            />
          </Box>
        </div>
      ))}
    </div>
  );
}

function LocalBranchRow({
  projectKey,
  branch,
  label,
  nested,
  status,
  links,
  now,
  remotes,
}: {
  projectKey: string;
  branch: LocalBranch;
  /** The name the row shows: the full name, or the part after its group's prefix. */
  label: string;
  /** Whether the row sits inside a group, so it is indented. */
  nested: boolean;
  status: GitStatus;
  links: GitLinks;
  now: number;
  remotes: RemoteChoice[];
}) {
  const write = useGitWrite();
  const flow = usePushFlow();
  const { copied, copy } = useCopy();
  const [panel, setPanel] = useState<BranchPanel>(null);
  const elsewhere = branch.worktree !== null;
  const done = (ok: boolean) => ok && setPanel(null);

  const switchTo = async (changes: "bring" | "stash") =>
    done((await write.run(`Switching to ${branch.name}`, "git_switch_branch", { name: branch.name, changes }, parseNothing)).ok);
  const askSwitch = () => (hasChanges(status) ? setPanel({ kind: "switch" }) : void switchTo("bring"));
  const remove = async (force: boolean) => {
    const result = await write.run(`Deleting ${branch.name}`, "git_delete_branch", { name: branch.name, force }, parseDeleteOutcome);
    // The engine checks merged the way git does; only then is forcing offered.
    if (result.ok && result.value === "notMerged") setPanel({ kind: "delete" });
    else done(result.ok);
  };
  const askDelete = () => (branch.merged ? void remove(false) : setPanel({ kind: "delete" }));

  // Merge and rebase need a current branch, and a rebase switches to the
  // branch it rebases, so one checked out elsewhere cannot be rebased.
  const current = status.branch;
  const integrate =
    branch.current || current === null
      ? []
      : [
          { label: `Merge into ${current}`, onSelect: () => setPanel({ kind: "integrate", action: "merge" }), write: true },
          {
            label: `Rebase onto ${current} (switches to ${branch.name})`,
            onSelect: () => setPanel({ kind: "integrate", action: "rebase" }),
            write: true,
            disabledReason: elsewhere ? `${branch.name} is checked out in another worktree, so it cannot be rebased here.` : undefined,
          },
        ];
  const items = [
    ...(!branch.current && !elsewhere ? [{ label: "Switch to this branch", onSelect: askSwitch, write: true }] : []),
    ...integrate,
    ...remotes.map(({ name: remote, blocked }) => ({
      label: `Push and track ${remote}`,
      onSelect: () => flow.push({ branch: branch.name, remote, track: true, label: `Pushing ${branch.name} to ${remote}` }),
      write: true,
      disabledReason: blocked ?? undefined,
    })),
    ...(!elsewhere ? [{ label: "Rename…", onSelect: () => setPanel({ kind: "rename" }), write: true }] : []),
    { label: copied === branch.name ? "Copied" : "Copy name", onSelect: () => copy(branch.name) },
    ...(!branch.current && !elsewhere ? [{ label: branch.merged ? "Delete" : "Delete…", onSelect: askDelete, write: true, danger: true }] : []),
  ];

  return (
    <li title={branch.worktree ?? (nested ? branch.name : undefined)} className="border-b border-border-strong/40 last:border-b-0">
      <div className={`flex items-center gap-2 py-2 pr-3 text-[12px] ${nested ? "pl-8" : "pl-3"}`}>
        <span className="min-w-0 flex-1 flex items-center gap-1.5">
          <span className="truncate font-mono text-text-base">{label}</span>
          {branch.current && <Pill tone="info">current</Pill>}
          {branch.sessionWorktree && <Pill tone="info">session worktree</Pill>}
          {elsewhere && !branch.sessionWorktree && <Pill tone="muted">in another worktree</Pill>}
          {branch.merged && !branch.current && <Pill tone="ok">merged</Pill>}
        </span>
        <Sub>{trackText(branch)}</Sub>
        <Sub>{isoAgo(branch.date, now)}</Sub>
        <OpenSessionButton branch={branch.name} worktree={branch.worktree} links={links} />
        {!branch.current && !elsewhere && (
          <ActionButton onClick={askSwitch} label={`Switch to ${branch.name}`}>
            Switch
          </ActionButton>
        )}
        <RowMenu label={`More for ${branch.name}`} items={items} />
      </div>
      {panel?.kind === "integrate" && <IntegratePanel projectKey={projectKey} action={panel.action} branch={branch.name} onDone={() => setPanel(null)} />}
      {panel?.kind === "switch" && <SwitchQuestion target={branch.name} onChoose={(changes) => void switchTo(changes)} onCancel={() => setPanel(null)} />}
      {panel?.kind === "rename" && (
        <NameForm
          label={`Rename ${branch.name}`}
          submit="Rename"
          initial={branch.name}
          onCancel={() => setPanel(null)}
          onSubmit={(to) => void write.run(`Renaming ${branch.name}`, "git_rename_branch", { from: branch.name, to }, parseNothing).then((r) => done(r.ok))}
        />
      )}
      {panel?.kind === "delete" && (
        <ConfirmPanel label={`Delete ${branch.name}`} confirm="Delete anyway" onConfirm={() => void remove(true)} onCancel={() => setPanel(null)}>
          <p className="text-text-base">
            <span className="font-mono">{branch.name}</span> has commits that are not merged. Deleting it loses them unless another branch has them.
          </p>
        </ConfirmPanel>
      )}
    </li>
  );
}

export type SwitchChoice = "bring" | "stash";

/** The question before a switch with uncommitted changes: bring them, stash them, or cancel. */
export function SwitchQuestion({ target, onChoose, onCancel }: { target: string; onChoose: (changes: SwitchChoice) => void; onCancel: () => void }) {
  return (
    <div role="alertdialog" aria-label={`Switch to ${target}`} className="m-2 space-y-2 rounded-md border border-border-strong/40 bg-bg-sidebar p-3 text-[12px]">
      <p className="text-text-base">You have changes that are not committed. What should happen to them?</p>
      <div className="flex justify-end gap-2 flex-wrap">
        <button type="button" onClick={onCancel} className={LINK_BUTTON}>
          Cancel
        </button>
        <ActionButton onClick={() => onChoose("stash")} title="Saves them in a stash, so the branch starts clean">
          Stash them
        </ActionButton>
        <ActionButton tone="primary" onClick={() => onChoose("bring")} title="git refuses if a change would be overwritten">
          Bring them
        </ActionButton>
      </div>
    </div>
  );
}

/**
 * The New branch form: a name, where it starts, and whether to switch to
 * it. `start` fixes the start at a commit, as "New branch here" does. A
 * switch with uncommitted changes asks first what happens to them.
 */
export function NewBranchForm({ branches, start, onDone }: { branches: Branches | null; start: string | null; onDone: () => void }) {
  const write = useGitWrite();
  const [from, setFrom] = useState<string>("HEAD");
  const [switchTo, setSwitchTo] = useState(true);
  const [pending, setPending] = useState<string | null>(null);
  const options = [
    { value: "HEAD", label: "The current commit" },
    ...(branches?.local ?? []).map((b) => ({ value: b.fullRef, label: b.name })),
    ...(branches?.remote ?? []).filter((b) => !b.name.endsWith("/HEAD")).map((b) => ({ value: b.fullRef, label: b.name })),
  ];
  const create = (name: string, changes: SwitchChoice | null) => {
    const startArg = start ?? (from === "HEAD" ? null : from);
    void write
      .run(`Creating ${name}`, "git_create_branch", { name, start: startArg, switch: switchTo, changes }, parseNothing)
      .then((r) => r.ok && onDone());
  };
  if (pending !== null) {
    return <SwitchQuestion target={pending} onChoose={(changes) => create(pending, changes)} onCancel={() => setPending(null)} />;
  }
  return (
    <NameForm
      label="New branch"
      submit="Create branch"
      placeholder="feature/name"
      onCancel={onDone}
      extra={
        <div className="flex items-center gap-3 flex-wrap">
          {start === null ? (
            <span className="flex items-center gap-1.5 text-[12px] text-text-muted">
              Start from
              <FooterSelect
                label="Start from"
                value={from}
                options={options}
                onChange={setFrom}
                className="text-[12px] text-text-base border border-border-strong/50 rounded-md bg-bg-input"
              />
            </span>
          ) : (
            <span className="text-[12px] text-text-muted">
              Starts at <span className="font-mono text-text-base">{shortHash(start)}</span>
            </span>
          )}
          <OptionBox label="Switch to it" checked={switchTo} onChange={setSwitchTo} />
        </div>
      }
      onSubmit={(name) => (switchTo && write.dirty ? setPending(name) : create(name, switchTo ? "bring" : null))}
    />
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

/** The Stashes tab: every stash, newest first, with the branch it was made on, and stash actions. */
export function StashesTab({ projectKey, status, tick }: { projectKey: string; status: GitStatus; tick: number }) {
  const read = useGitRead("git_stashes", { project: projectKey }, parseStashes, projectKey, tick);
  const [creating, setCreating] = useState(false);
  return (
    <div className="overflow-y-auto custom-scrollbar h-full pr-1">
      <div className="flex items-center gap-2 mb-1.5">
        <div className="flex-1">
          <SectionHead label="Stashes" note={read.status === "loaded" && read.value !== null ? read.value.length : undefined} />
        </div>
        <ActionButton onClick={() => setCreating(true)} disabled={!hasChanges(status)} title={hasChanges(status) ? undefined : "There are no changes to stash"}>
          Stash changes…
        </ActionButton>
      </div>
      {creating && <StashForm onDone={() => setCreating(false)} />}
      <ReadView read={read} what="the stashes">
        {(stashes) =>
          stashes.length === 0 ? (
            <EmptyLine>No stashes.</EmptyLine>
          ) : (
            <>
              <Box>
                <ul aria-label="Stashes">
                  {stashes.map((stash) => (
                    <StashRow key={stash.hash} stash={stash} />
                  ))}
                </ul>
              </Box>
              <p className="mt-2 text-[11px] text-text-muted">
                Every worktree and agent session shares this list. Actions use each stash's hash, so another session cannot change which stash you act on.
              </p>
            </>
          )
        }
      </ReadView>
    </div>
  );
}

function StashForm({ onDone }: { onDone: () => void }) {
  const write = useGitWrite();
  const [message, setMessage] = useState("");
  const [untracked, setUntracked] = useState(true);
  return (
    <form
      aria-label="Stash changes"
      onSubmit={(e) => {
        e.preventDefault();
        void write
          .run("Stashing changes", "git_stash_push", { message: message.trim() === "" ? null : message.trim(), includeUntracked: untracked }, parseText)
          .then((r) => r.ok && onDone());
      }}
      className="mb-2 space-y-2 rounded-md border border-border-strong/40 bg-bg-sidebar p-3 text-[12px]"
    >
      <input
        type="text"
        value={message}
        autoFocus
        maxLength={200}
        onChange={(e) => setMessage(e.target.value)}
        onKeyDown={(e) => e.key === "Escape" && onDone()}
        placeholder="What these changes are (optional)"
        aria-label="Stash message"
        className="w-full h-7 px-2 rounded-md border border-border-strong/50 bg-bg-input text-[12px] text-text-base focus:outline-none focus:border-brand/60"
      />
      <div className="flex items-center gap-2">
        <OptionBox label="Include new files" checked={untracked} onChange={setUntracked} />
        <span className="flex-1" />
        <button type="button" onClick={onDone} className={LINK_BUTTON}>
          Cancel
        </button>
        <SubmitButton>Stash</SubmitButton>
      </div>
    </form>
  );
}

function StashRow({ stash }: { stash: StashEntry }) {
  const write = useGitWrite();
  const [dropping, setDropping] = useState(false);
  const now = Date.now();
  const short = shortHash(stash.hash);
  const act = (label: string, command: string) => write.run(`${label} stash ${short}`, command, { hash: stash.hash }, parseNothing);
  return (
    <li title={stash.hash} className="border-b border-border-strong/40 last:border-b-0">
      <div className="flex items-center gap-2 px-3 py-2 text-[12px]">
        <span className="min-w-0 flex-1 truncate text-text-base">{stash.message}</span>
        <Sub>
          {stash.branch !== null ? `on ${stash.branch} · ` : ""}
          {isoAgo(stash.timestamp, now)} · {stash.files === 1 ? "1 file" : `${stash.files} files`}
        </Sub>
        <span className="font-mono text-[11px] text-text-muted">{short}</span>
        <ActionButton onClick={() => void act("Applying", "git_stash_apply")} label={`Apply ${stash.message}`}>
          Apply
        </ActionButton>
        <ActionButton onClick={() => void act("Applying and dropping", "git_stash_pop")} label={`Apply and drop ${stash.message}`}>
          Apply and drop
        </ActionButton>
        <ActionButton tone="danger" onClick={() => setDropping(true)} label={`Drop ${stash.message}`}>
          Drop
        </ActionButton>
      </div>
      {dropping && (
        <ConfirmPanel
          label={`Drop ${stash.message}`}
          confirm="Drop stash"
          onCancel={() => setDropping(false)}
          onConfirm={() => void act("Dropping", "git_stash_drop").then((r) => r.ok && setDropping(false))}
        >
          <p className="text-text-base">
            Drop the stash "{stash.message}"? Its {stash.files === 1 ? "1 file" : `${stash.files} files`} of changes cannot easily be brought back.
          </p>
        </ConfirmPanel>
      )}
    </li>
  );
}

/** The Tags tab: every tag, newest first, with New tag and delete. */
export function TagsTab({ projectKey, tick }: { projectKey: string; tick: number }) {
  const read = useGitRead("git_tags", { project: projectKey }, parseTags, projectKey, tick);
  const remotes = useRemoteNames(projectKey, tick);
  const [creating, setCreating] = useState(false);
  return (
    <div className="overflow-y-auto custom-scrollbar h-full pr-1">
      <div className="flex items-center gap-2 mb-1.5">
        <div className="flex-1">
          <SectionHead label="Tags" note={read.status === "loaded" && read.value !== null ? read.value.length : undefined} />
        </div>
        <ActionButton onClick={() => setCreating(true)}>New tag</ActionButton>
      </div>
      {creating && <NewTagForm target={null} onDone={() => setCreating(false)} />}
      <ReadView read={read} what="the tags">
        {(tags) =>
          tags.length === 0 ? (
            <EmptyLine>No tags.</EmptyLine>
          ) : (
            <Box>
              <ul aria-label="Tags">
                {tags.map((tag) => (
                  <TagRow key={tag.name} tag={tag} remotes={remotes} />
                ))}
              </ul>
            </Box>
          )
        }
      </ReadView>
    </div>
  );
}

/** The New tag form. `target` fixes the commit, as History's "Tag…" does; null tags the current commit. */
export function NewTagForm({ target, onDone }: { target: string | null; onDone: () => void }) {
  const write = useGitWrite();
  const [annotated, setAnnotated] = useState(false);
  const [message, setMessage] = useState("");
  const needsMessage = annotated && message.trim() === "";
  return (
    <NameForm
      label="New tag"
      submit="Create tag"
      placeholder="v1.0.0"
      onCancel={onDone}
      extra={
        <div className="space-y-2">
          <p className="text-[12px] text-text-muted">
            Tags {target === null ? "the current commit" : <span className="font-mono text-text-base">{shortHash(target)}</span>}.
          </p>
          <OptionBox label="Annotated, with a message" checked={annotated} onChange={setAnnotated} />
          {annotated && (
            <textarea
              value={message}
              onChange={(e) => setMessage(e.target.value)}
              placeholder="What this release or point is"
              aria-label="Tag message"
              className="w-full min-h-[52px] resize-y rounded-md border border-border-strong/50 bg-bg-input p-2 text-[12px] text-text-base focus:outline-none focus:border-brand/60"
            />
          )}
          {needsMessage && <p className="text-[11px] text-text-muted">An annotated tag needs a message.</p>}
        </div>
      }
      onSubmit={(name) => {
        if (needsMessage) return;
        void write
          .run(`Creating tag ${name}`, "git_create_tag", { name, target, message: annotated ? message : null }, parseNothing)
          .then((r) => r.ok && onDone());
      }}
    />
  );
}

/** What a tag row shows below it: a delete question, or a remote to push or delete on. */
type TagPanel = { kind: "delete" } | { kind: "push"; remotes: string[]; remote: string } | { kind: "deleteRemote"; remote: string } | null;

function TagRow({ tag, remotes }: { tag: TagInfo; remotes: RemoteChoice[] }) {
  const write = useGitWrite();
  const { copied, copy } = useCopy();
  const [panel, setPanel] = useState<TagPanel>(null);
  const now = Date.now();
  const push = (remote: string | null) =>
    void write.run(`Pushing tag ${tag.name}`, "git_push_tag", { name: tag.name, remote }, parsePushOutcome).then((r) => {
      if (!r.ok) return;
      if (r.value.kind === "chooseRemote") {
        const choices = r.value.remotes.filter((name) => pushable.includes(name));
        setPanel({ kind: "push", remotes: choices, remote: choices[0] ?? "" });
      }
      else if (r.value.kind === "pushed") {
        setPanel(null);
        write.setNotice(`Pushed tag ${tag.name} to ${r.value.remote}.`);
      }
    });
  const deleteRemote = (remote: string) =>
    void write.run(`Deleting tag ${tag.name} on ${remote}`, "git_delete_remote_tag", { name: tag.name, remote }, parsePushOutcome).then((r) => {
      if (!r.ok) return;
      setPanel(null);
      write.setNotice(`Deleted tag ${tag.name} on ${remote}. The tag here stays.`);
    });
  // Automatic never pushes to a remote that is a local folder.
  const names = remotes.map((r) => r.name);
  const pushable = remotes.filter((r) => r.blocked === null).map((r) => r.name);
  const tagDefault = names.includes("origin") ? "origin" : names.length === 1 ? names[0] : null;
  const pushBlocked = pushable.length === 0 || (tagDefault !== null && !pushable.includes(tagDefault)) ? LOCAL_PUSH_REASON : null;
  const defaultRemote = pushable.includes("origin") ? "origin" : (pushable[0] ?? "");
  const items = [
    { label: copied === tag.name ? "Copied" : "Copy name", onSelect: () => copy(tag.name) },
    ...(remotes.length > 0
      ? [
          {
            label: "Delete on remote…",
            onSelect: () => setPanel({ kind: "deleteRemote", remote: defaultRemote }),
            write: true,
            danger: true,
            disabledReason: pushable.length === 0 ? LOCAL_PUSH_REASON : undefined,
          },
        ]
      : []),
  ];
  return (
    <li title={tag.subject} className="border-b border-border-strong/40 last:border-b-0">
      <div className="flex items-center gap-2 px-3 py-2 text-[12px]">
        <span className="font-mono text-text-base">{tag.name}</span>
        <span className="min-w-0 flex-1 truncate text-[11px] text-text-muted">{tag.subject}</span>
        <Sub>
          {tag.annotated ? "annotated" : "lightweight"} · {isoAgo(tag.date, now)}
        </Sub>
        <span className="font-mono text-[11px] text-text-muted">{shortHash(tag.target)}</span>
        {remotes.length > 0 && (
          <ActionButton onClick={() => push(null)} label={`Push tag ${tag.name}`} disabled={pushBlocked !== null} title={pushBlocked ?? undefined}>
            Push tag
          </ActionButton>
        )}
        <ActionButton tone="danger" onClick={() => setPanel({ kind: "delete" })} label={`Delete tag ${tag.name}`}>
          Delete…
        </ActionButton>
        <RowMenu label={`More for tag ${tag.name}`} items={items} />
      </div>
      {panel?.kind === "push" && (
        <div role="alertdialog" aria-label={`Push tag ${tag.name}`} className="m-2 flex items-center gap-2 flex-wrap rounded-md border border-border-strong/40 bg-bg-sidebar p-3 text-[12px]">
          <span className="flex-1 text-text-base">Which remote should the tag go to?</span>
          <RemotePicker remotes={panel.remotes} value={panel.remote} onChange={(remote) => setPanel({ ...panel, remote })} />
          <button type="button" onClick={() => setPanel(null)} className={LINK_BUTTON}>
            Cancel
          </button>
          <ActionButton tone="primary" onClick={() => push(panel.remote)} disabled={panel.remote === ""}>
            Push tag
          </ActionButton>
        </div>
      )}
      {panel?.kind === "delete" && (
        <ConfirmPanel
          label={`Delete tag ${tag.name}`}
          confirm="Delete tag"
          onCancel={() => setPanel(null)}
          onConfirm={() => void write.run(`Deleting tag ${tag.name}`, "git_delete_tag", { name: tag.name }, parseNothing).then((r) => r.ok && setPanel(null))}
        >
          <p className="text-text-base">
            Delete the tag <span className="font-mono">{tag.name}</span> here? A copy already pushed to a remote stays there.
          </p>
        </ConfirmPanel>
      )}
      {panel?.kind === "deleteRemote" && (
        <ConfirmPanel label={`Delete tag ${tag.name} on a remote`} confirm={`Delete on ${panel.remote}`} onCancel={() => setPanel(null)} onConfirm={() => deleteRemote(panel.remote)}>
          <div className="text-text-base">
            Delete the tag <span className="font-mono">{tag.name}</span> on{" "}
            {pushable.length > 1 ? <RemotePicker remotes={pushable} value={panel.remote} onChange={(remote) => setPanel({ kind: "deleteRemote", remote })} /> : <span className="font-mono">{panel.remote}</span>}? Anyone who already fetched it keeps their copy.
            The tag here stays.
          </div>
        </ConfirmPanel>
      )}
    </li>
  );
}
