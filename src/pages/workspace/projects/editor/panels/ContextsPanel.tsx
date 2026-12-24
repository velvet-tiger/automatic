import { uiText } from "../../../../../lib/i18n";
import { useEffect, useState, type RefObject } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AlertTriangle, BookMarked, Check, Cloud, Layers, Plus, Search, X } from "lucide-react";
import type { Project } from "../../types";
import { profileLockMap } from "../../helpers";
import { InheritedBadge, LockedRemoveButton } from "../../../../../components/ProtectionBadge";
import { providingGroup, summariseContext, type Context, type ContextTarget } from "../../../contexts/types";
import {
  ContextDialog,
  DialogError,
  PRIMARY_BUTTON_CLASS,
  SECONDARY_BUTTON_CLASS,
} from "../../../contexts/ContextDialog";

interface ContextsPanelProps {
  project: Project;
  setProject: (next: Project) => void;
  dirty: boolean;
  setDirty: (v: boolean) => void;
  /** In the create wizard the project is not on disk yet, so attach/detach only edit state. */
  isCreating: boolean;
  /** local_key of the open project; null while creating. */
  selectedKey: string | null;
  reloadProject: (projectKey: string) => Promise<void>;
  /** A click confirmed this slug and the list holding it is not saved yet. */
  onUnsavedAttach?: (slug: string) => void;
  onNavigateToGroup?: (groupName: string) => void;
  /** Opens Library → Contexts, where contexts are created. */
  onNavigateToContexts?: () => void;
}

/** Attaches confirmed at the click, with the list that holds them not saved yet. */
export interface UnsavedAttaches {
  key: string;
  slugs: string[];
}

/** Take back confirmations whose list entry will never be saved. */
export function forgetAttaches(key: string, slugs: string[]) {
  for (const slug of slugs) {
    invoke("decide_project_context", { projectName: key, slug, confirmed: false }).catch((e: unknown) => {
      console.warn(`Could not forget the discarded context '${slug}':`, e);
    });
  }
}

/** Leaving the editor discards what `attaches` still holds. */
export function useForgetAttachesOnUnmount(attaches: RefObject<UnsavedAttaches | null>) {
  useEffect(
    () => () => {
      if (attaches.current) forgetAttaches(attaches.current.key, attaches.current.slugs);
    },
    [attaches],
  );
}

function ContextIcon({ context, size = 15 }: { context: Context | undefined; size?: number }) {
  return context?.location === "cloud" ? (
    <Cloud size={size} className="text-text-muted flex-shrink-0" />
  ) : (
    <BookMarked size={size} className="text-text-muted flex-shrink-0" />
  );
}

/**
 * The contexts this project's agents can read. Contexts a project group or
 * an attached profile provides show which one, and are removed there, not here.
 */
export function ContextsPanel({
  project, setProject, dirty, setDirty, isCreating, selectedKey, reloadProject, onUnsavedAttach, onNavigateToGroup, onNavigateToContexts,
}: ContextsPanelProps) {
  const [library, setLibrary] = useState<Context[]>([]);
  const [picking, setPicking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const loadLibrary = async () => {
    try {
      const result: Context[] = await invoke("list_contexts");
      setLibrary([...result].sort((a, b) => (a.display_name || a.slug).localeCompare(b.display_name || b.slug)));
    } catch (err) {
      setError(uiText("Couldn't load contexts: {0}", err));
    }
  };

  useEffect(() => {
    void loadLibrary();
    const handler = () => void loadLibrary();
    window.addEventListener("contexts-updated", handler);
    return () => window.removeEventListener("contexts-updated", handler);
  }, []);

  const attached = project.contexts ?? [];
  const contributions = project.group_context_contributions ?? {};
  const profileContexts = profileLockMap(project).contexts;
  const bySlug = new Map(library.map((c) => [c.slug, c]));

  // A clean, saved project goes through the backend so the change lands at
  // once. With unsaved edits (or in the wizard) only state changes, so a
  // reload cannot throw those edits away; the next save persists it.
  const direct = !isCreating && !!selectedKey && !dirty;

  const pending = project.pending_contexts ?? [];
  const ignored = project.local_ignored_contexts ?? [];

  /** The user's choice, recorded at the click: a save carries a whole list and proves nothing. */
  const decide = async (slug: string, confirmed: boolean) => {
    if (isCreating || !selectedKey) return;
    await invoke("decide_project_context", { projectName: selectedKey, slug, confirmed });
  };

  /** Accept a slug the committed config already lists. */
  const accept = async (slug: string) => {
    setError(null);
    setBusy(true);
    try {
      if (direct) {
        const target: ContextTarget = { type: "project", name: selectedKey! };
        await invoke("attach_context", { target, slug });
        await reloadProject(selectedKey!);
        return;
      }
      await decide(slug, true);
      setProject({
        ...project,
        pending_contexts: pending.filter((c) => c !== slug),
        local_ignored_contexts: ignored.filter((c) => c !== slug),
      });
    } catch (err) {
      setError(uiText("Couldn't attach \"{0}\": {1}", bySlug.get(slug)?.display_name || slug, err));
    } finally {
      setBusy(false);
    }
  };

  const change = async (slug: string, command: "attach_context" | "detach_context") => {
    setError(null);
    if (!direct) {
      await decide(slug, command === "attach_context");
      if (command === "attach_context") onUnsavedAttach?.(slug);
      const next = command === "attach_context" ? [...attached, slug] : attached.filter((c) => c !== slug);
      setProject({ ...project, contexts: next });
      setDirty(true);
      return;
    }
    setBusy(true);
    try {
      const target: ContextTarget = { type: "project", name: selectedKey! };
      await invoke(command, { target, slug });
      await reloadProject(selectedKey!);
    } finally {
      setBusy(false);
    }
  };

  const detach = async (slug: string) => {
    try {
      await change(slug, "detach_context");
    } catch (err) {
      setError(uiText("Couldn't remove \"{0}\": {1}", bySlug.get(slug)?.display_name || slug, err));
    }
  };

  return (
    <section className="max-w-3xl space-y-4">
      <div className="flex items-start justify-between gap-4">
        <div>
          <h3 className="text-[14px] font-medium text-text-base">{uiText("Contexts")}</h3>
          <p className="text-[12px] text-text-muted mt-0.5">
            {uiText("Reference material for this project. Agents can read a context once you attach it here, or a group this project joined or a profile it uses provides it. Nothing is copied into the project.")}
          </p>
        </div>
        <button onClick={() => setPicking(true)} disabled={busy} className={`${PRIMARY_BUTTON_CLASS} flex-shrink-0`}>
          <Plus size={12} /> {uiText("Attach a context")}
        </button>
      </div>

      {error && (
        <div className="flex items-start gap-2 px-3 py-2 bg-danger/10 border border-danger/30 rounded-lg text-[12px] text-danger">
          <AlertTriangle size={13} className="flex-shrink-0 mt-0.5" />
          <span className="flex-1 break-words">{error}</span>
          <button onClick={() => setError(null)} className="text-danger/70 hover:text-danger" aria-label={uiText("Dismiss")}><X size={12} /></button>
        </div>
      )}

      {attached.length === 0 ? (
        <div className="px-4 py-8 bg-bg-input border border-border-strong/40 rounded-lg text-center">
          <BookMarked size={20} className="mx-auto mb-2 text-text-muted" strokeWidth={1.5} />
          <p className="text-[13px] text-text-base mb-1">{uiText("No contexts yet")}</p>
          <p className="text-[12px] text-text-muted mb-4">
            {uiText("Attach coding standards, docs, or anything else agents should know about this project.")}
          </p>
          <div className="flex items-center justify-center gap-2">
            <button onClick={() => setPicking(true)} className={PRIMARY_BUTTON_CLASS}>
              <Plus size={12} /> {uiText("Attach a context")}
            </button>
            {onNavigateToContexts && (
              <button onClick={onNavigateToContexts} className={SECONDARY_BUTTON_CLASS}>
                {uiText("Create one in the Library")}
              </button>
            )}
          </div>
        </div>
      ) : (
        <ul className="border border-border-strong/40 rounded-lg bg-bg-input divide-y divide-border-strong/30">
          {attached.map((slug) => {
            const context = bySlug.get(slug);
            const group = providingGroup(contributions, slug);
            const profile = profileContexts[slug];
            const missing = library.length > 0 && !context;
            const isPending = pending.includes(slug);
            const isIgnored = isPending && ignored.includes(slug);
            return (
              <li key={slug} className="flex items-center gap-3 px-3 py-2.5">
                <ContextIcon context={context} />
                <div className="flex-1 min-w-0">
                  <div className="text-[13px] text-text-base truncate">{context?.display_name || slug}</div>
                  <div className="text-[11px] text-text-muted truncate">
                    {missing
                      ? uiText("This context no longer exists in the Library.")
                      : [context?.description, context ? summariseContext(context) : ""].filter(Boolean).join(" · ")}
                  </div>
                </div>
                {isPending && (
                  <>
                    <span
                      className="text-[11px] text-warning bg-warning/10 border border-warning/30 rounded px-1.5 py-0.5 flex-shrink-0"
                      title={uiText("This project's shared settings include this context. It is not turned on for this computer yet, so agents cannot read it until you attach it.")}
                    >
                      {isIgnored ? uiText("Ignored") : uiText("Pending")}
                    </span>
                    <button
                      onClick={() => void accept(slug)}
                      disabled={busy}
                      className="px-2 py-0.5 text-[11px] font-medium text-brand hover:text-brand-hover hover:bg-brand/10 rounded transition-colors flex-shrink-0 disabled:opacity-50"
                    >
                      {uiText("Attach")}
                    </button>
                  </>
                )}
                {profile && <InheritedBadge profile={profile} />}
                {group ? (
                  <button
                    onClick={() => onNavigateToGroup?.(group)}
                    className="flex items-center gap-1 text-[11px] text-text-muted bg-bg-sidebar border border-border-strong/30 rounded px-1.5 py-0.5 hover:text-brand transition-colors flex-shrink-0"
                    title={uiText("This group provides it. Remove it from the group to take it off this project.")}
                  >
                    <Layers size={10} /> {uiText("From group:")} {group}
                  </button>
                ) : profile ? (
                  <LockedRemoveButton profile={profile} padding="p-1" />
                ) : (
                  <button
                    onClick={() => void detach(slug)}
                    disabled={busy}
                    className="p-1 text-text-muted hover:text-danger transition-colors flex-shrink-0 disabled:opacity-50"
                    aria-label={uiText("Remove {0}", context?.display_name || slug)}
                    title={uiText("Remove from this project")}
                  >
                    <X size={13} />
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      )}

      {picking && (
        <AttachContextDialog
          library={library}
          attached={attached}
          onClose={() => setPicking(false)}
          onCreateNew={onNavigateToContexts}
          onAttach={async (slug) => {
            await change(slug, "attach_context");
            setPicking(false);
          }}
        />
      )}
    </section>
  );
}

function AttachContextDialog({
  library,
  attached,
  onClose,
  onCreateNew,
  onAttach,
}: {
  library: Context[];
  attached: string[];
  onClose: () => void;
  onCreateNew?: () => void;
  onAttach: (slug: string) => Promise<void>;
}) {
  const [filter, setFilter] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const needle = filter.trim().toLowerCase();
  const visible = library.filter(
    (c) => !needle || c.slug.includes(needle) || c.display_name.toLowerCase().includes(needle) || c.description.toLowerCase().includes(needle),
  );

  const attach = async (slug: string | null = selected) => {
    if (!slug) return;
    setBusy(true);
    setError(null);
    try {
      await onAttach(slug);
    } catch (err) {
      setError(String(err));
      setBusy(false);
    }
  };

  return (
    <ContextDialog
      title={uiText("Attach a context")}
      onClose={onClose}
      footer={
        <>
          {onCreateNew && (
            <button onClick={onCreateNew} className={`${SECONDARY_BUTTON_CLASS} mr-auto`}>
              <Plus size={12} /> {uiText("New context")}
            </button>
          )}
          <button onClick={onClose} className={SECONDARY_BUTTON_CLASS}>{uiText("Cancel")}</button>
          <button onClick={() => void attach()} disabled={!selected || busy} className={PRIMARY_BUTTON_CLASS}>{uiText("Attach")}</button>
        </>
      }
    >
      {library.length === 0 ? (
        <p className="text-[13px] text-text-muted">
          {uiText("There are no contexts in the Library yet. Create one first, then attach it here.")}
        </p>
      ) : (
        <>
          <div className="flex items-center gap-2 px-3 py-2 bg-bg-base border border-border-strong/40 rounded-md">
            <Search size={12} className="text-text-muted" />
            <input
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              placeholder={uiText("Filter contexts")}
              aria-label={uiText("Filter contexts")}
              autoFocus
              className="flex-1 bg-transparent outline-none text-[13px] text-text-base placeholder-text-muted/50"
            />
          </div>
          {visible.length === 0 ? (
            <p className="text-[12px] text-text-muted">{uiText("Nothing matches.")}</p>
          ) : (
            <ul className="space-y-0.5">
              {visible.map((c) => {
                const isAttached = attached.includes(c.slug);
                const isSelected = selected === c.slug;
                return (
                  <li key={c.slug}>
                    <button
                      onClick={() => !isAttached && setSelected(c.slug)}
                      onDoubleClick={() => { if (!isAttached) { setSelected(c.slug); void attach(c.slug); } }}
                      disabled={isAttached}
                      className={`w-full flex items-center gap-2.5 px-3 py-2 rounded-md text-left transition-colors ${
                        isSelected ? "bg-brand/15 border border-brand/40" : "border border-transparent hover:bg-bg-sidebar"
                      } disabled:cursor-default disabled:hover:bg-transparent`}
                    >
                      <ContextIcon context={c} size={14} />
                      <div className="flex-1 min-w-0">
                        <div className="text-[13px] text-text-base truncate">{c.display_name || c.slug}</div>
                        <div className="text-[11px] text-text-muted truncate">{c.description || summariseContext(c)}</div>
                      </div>
                      {isAttached && (
                        <span className="flex items-center gap-1 text-[11px] text-text-muted"><Check size={11} /> {uiText("Attached")}</span>
                      )}
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </>
      )}
      <DialogError message={error} />
    </ContextDialog>
  );
}
