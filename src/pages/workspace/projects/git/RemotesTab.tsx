import { uiText } from "../../../../lib/i18n";
import { useState, type ChangeEvent } from "react";
import { parseNothing, parseRemotes, type RemoteInfo } from "./gitTypes";
import type { GitLinks } from "./links";
import { Box, EmptyLine, Pill, ReadView, SectionHead } from "./parts";
import { useGitRead } from "./useGitRead";
import { useGitWrite } from "./useGitWrite";
import { ActionButton, ConfirmPanel, SubmitButton } from "./writeParts";
import { refNameProblem, remoteUrlProblem } from "./writeLogic";

const LINK_BUTTON = "shrink-0 h-6 px-2 rounded-md border border-border-strong/50 text-[11px] text-text-base hover:bg-surface-hover";
const FIELD = "w-full h-7 px-2 rounded-md border border-border-strong/50 bg-bg-input font-mono text-[12px] text-text-base focus:outline-none focus:border-brand/60";

/** The Remotes tab: each remote's addresses and the GitHub repository it names, with fetch, add, edit and remove. */
export function RemotesTab({ projectKey, tick, links }: { projectKey: string; tick: number; links: GitLinks }) {
  const read = useGitRead("git_remotes", { project: projectKey }, parseRemotes, projectKey, tick);
  const write = useGitWrite();
  const [adding, setAdding] = useState(false);
  const add = (form: RemoteFields) =>
    void write.run(`Adding remote ${form.name}`, "git_add_remote", { name: form.name, url: form.url }, parseNothing).then((r) => r.ok && setAdding(false));
  return (
    <div className="overflow-y-auto custom-scrollbar h-full pr-1">
      <div className="flex items-center gap-2 mb-1.5">
        <div className="flex-1">
          <SectionHead label={uiText("Remotes")} note={read.status === "loaded" && read.value !== null ? read.value.length : undefined} />
        </div>
        <ActionButton onClick={() => setAdding(true)}>{uiText("Add remote")}</ActionButton>
      </div>
      {adding && <RemoteForm label={uiText("Add remote")} submit="Add remote" initial={{ name: "", url: "", pushUrl: "" }} withPush={false} onSubmit={add} onCancel={() => setAdding(false)} />}
      <ReadView read={read} what="the remotes">
        {(remotes) =>
          remotes.length === 0 ? (
            <EmptyLine>{uiText("This repository has no remotes.")}</EmptyLine>
          ) : (
            <Box>
              <ul aria-label={uiText("Remotes")}>
                {remotes.map((remote) => (
                  <RemoteRow key={remote.name} remote={remote} links={links} />
                ))}
              </ul>
            </Box>
          )
        }
      </ReadView>
      <p className="mt-2 text-[11px] text-text-muted">
        {uiText("Fetch, pull and push use your own git sign-in: SSH keys and credential helpers. Automatic never stores them. A remote whose push address differs from its fetch address shows both.")}
      </p>
    </div>
  );
}

function RemoteRow({ remote, links }: { remote: RemoteInfo; links: GitLinks }) {
  const write = useGitWrite();
  const [panel, setPanel] = useState<"edit" | "remove" | null>(null);
  const fetch = () => void write.run(`Fetching ${remote.name}`, "git_fetch", { remote: remote.name }, parseNothing);
  const save = async (form: RemoteFields) => {
    let name = remote.name;
    if (form.name !== remote.name) {
      const renamed = await write.run(`Renaming ${remote.name}`, "git_rename_remote", { from: remote.name, to: form.name }, parseNothing);
      if (!renamed.ok) return;
      name = form.name;
    }
    const pushUrl = form.pushUrl.trim() === "" ? null : form.pushUrl.trim();
    if (form.url !== (remote.fetchUrl ?? "") || pushUrl !== remote.pushUrl) {
      const set = await write.run(`Changing ${name}`, "git_set_remote_urls", { name, url: form.url, pushUrl }, parseNothing);
      if (!set.ok) return;
    }
    setPanel(null);
  };
  const remove = () => void write.run(`Removing ${remote.name}`, "git_remove_remote", { name: remote.name }, parseNothing).then((r) => r.ok && setPanel(null));
  return (
    <li className="border-b border-border-strong/40 last:border-b-0">
      <div className="flex items-center gap-2 px-3 py-2 text-[12px]">
        <span className="min-w-0 flex-1">
          <span className="block truncate">
            <span className="font-mono text-text-base">{remote.name}</span>
            {remote.fetchUrl !== null && <span className="text-text-muted"> · {remote.fetchUrl}</span>}
          </span>
          {remote.pushUrl !== null && <span className="block truncate text-[11px] text-text-muted">{uiText("Pushes to")} {remote.pushUrl}</span>}
        </span>
        {remote.github !== null && (
          <Pill tone="info" title={uiText("{0}/{1} on GitHub", remote.github.owner, remote.github.name)}>
            GitHub
          </Pill>
        )}
        {remote.github !== null && links.openPulls !== undefined && (
          <button type="button" onClick={links.openPulls} className={LINK_BUTTON}>
            {uiText("Pull requests")}
          </button>
        )}
        <ActionButton onClick={fetch} label={uiText("Fetch {0}", remote.name)}>
          {uiText("Fetch")}
        </ActionButton>
        <ActionButton onClick={() => setPanel("edit")} label={uiText("Edit {0}", remote.name)}>
          {uiText("Edit")}
        </ActionButton>
        <ActionButton tone="danger" onClick={() => setPanel("remove")} label={uiText("Remove {0}", remote.name)}>
          {uiText("Remove")}
        </ActionButton>
      </div>
      {panel === "edit" && (
        <RemoteForm
          label={uiText("Edit {0}", remote.name)}
          submit="Save"
          initial={{ name: remote.name, url: remote.fetchUrl ?? "", pushUrl: remote.pushUrl ?? "" }}
          withPush
          onSubmit={(form) => void save(form)}
          onCancel={() => setPanel(null)}
        />
      )}
      {panel === "remove" && (
        <ConfirmPanel label={uiText("Remove {0}", remote.name)} confirm="Remove remote" onConfirm={remove} onCancel={() => setPanel(null)}>
          <p className="text-text-base">
            {uiText("Remove the remote")} <span className="font-mono">{remote.name}</span>{uiText("? Its remote branches here go too, and branches that track it lose their upstream. Nothing changes on the remote.")}
          </p>
        </ConfirmPanel>
      )}
    </li>
  );
}

interface RemoteFields {
  name: string;
  url: string;
  pushUrl: string;
}

/** The add and edit form: a name, an address and, when editing, a separate push address. */
function RemoteForm({
  label,
  submit,
  initial,
  withPush,
  onSubmit,
  onCancel,
}: {
  label: string;
  submit: string;
  initial: RemoteFields;
  withPush: boolean;
  onSubmit: (form: RemoteFields) => void;
  onCancel: () => void;
}) {
  const [form, setForm] = useState(initial);
  const name = form.name.trim();
  const url = form.url.trim();
  const pushUrl = form.pushUrl.trim();
  const problem =
    (name === "" ? "Enter a name" : refNameProblem(name)) ?? remoteUrlProblem(url) ?? (withPush && pushUrl !== "" ? remoteUrlProblem(pushUrl) : null);
  const changed = name !== initial.name || url !== initial.url || pushUrl !== initial.pushUrl;
  const set = (key: keyof RemoteFields) => (e: ChangeEvent<HTMLInputElement>) => setForm({ ...form, [key]: e.target.value });
  return (
    <form
      aria-label={label}
      onSubmit={(e) => {
        e.preventDefault();
        if (problem === null && changed) onSubmit({ name, url, pushUrl });
      }}
      className="m-2 space-y-2 rounded-md border border-border-strong/40 bg-bg-sidebar p-3 text-[12px]"
    >
      <input type="text" value={form.name} autoFocus onChange={set("name")} placeholder={uiText("upstream")} aria-label={uiText("Remote name")} className={FIELD} />
      <input type="text" value={form.url} onChange={set("url")} placeholder="git@github.com:owner/repo.git" aria-label={uiText("Address")} className={FIELD} />
      {withPush && <input type="text" value={form.pushUrl} onChange={set("pushUrl")} placeholder={uiText("Push address, if it differs (optional)")} aria-label={uiText("Push address")} className={FIELD} />}
      {(form.name !== "" || form.url !== "") && problem !== null && <p className="text-[11px] text-warning">{problem}</p>}
      <div className="flex justify-end gap-2">
        <button type="button" onClick={onCancel} className={LINK_BUTTON}>
          {uiText("Cancel")}
        </button>
        <SubmitButton disabled={problem !== null || !changed}>{submit}</SubmitButton>
      </div>
    </form>
  );
}
