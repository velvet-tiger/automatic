import { uiText } from "../lib/i18n";
/**
 * SkillLibraryModal — browse the skill library, search it, read each skill,
 * and add skills or whole collections to the current selection.
 *
 * Only skills already in the library can be added. Collection skills that
 * the library does not hold are counted and skipped, never imported.
 *
 * Skill metadata comes from `get_skills`. Collections are skill collections
 * from `get_skill_collections`: the groups in `skill-collections.json`, which
 * a skills.sh import names after its source repository (`owner/repo`). They
 * are not the Discover catalogue collections. Both load once when the modal
 * opens. A failed load shows an error in the modal rather than an empty list.
 */
import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Check, Layers, Plus, Search, X } from "lucide-react";
import { MarkdownPreview } from "./MarkdownPreview";

/** Subset of the Rust `SkillEntry` returned by `get_skills`. */
interface LibrarySkillEntry {
  name: string;
  description?: string;
  collection?: string;
  license?: string;
}

/** Mirrors the Rust `SkillCollection` returned by `get_skill_collections`. */
interface SkillCollection {
  name: string;
  /** Member skill names. May name skills the library no longer holds. */
  skills: string[];
}

type Tab = "skills" | "collections";
type SkillFilter = "all" | "not-added" | "added";

export interface SkillLibraryModalProps {
  /** Skills the library holds. Only these can be added. */
  availableSkills: string[];
  /** Skills already attached to the current project, profile or template. */
  selectedSkills: string[];
  /** Adds several skills in one save. Each name is already in the library. */
  onAddMany: (skills: string[]) => void | Promise<void>;
  /** Reads a skill's raw SKILL.md. When absent, the preview is hidden. */
  onReadSkill?: (skill: string) => Promise<string>;
  onClose: () => void;
}

function stripFrontmatter(raw: string): string {
  const match = raw.match(/^---\r?\n[\s\S]*?\r?\n---\r?\n?([\s\S]*)$/);
  return match ? match[1]!.trimStart() : raw;
}

function byName(a: string, b: string): number {
  return a.localeCompare(b, undefined, { sensitivity: "base" });
}

export function SkillLibraryModal({
  availableSkills,
  selectedSkills,
  onAddMany,
  onReadSkill,
  onClose,
}: SkillLibraryModalProps) {
  const [tab, setTab] = useState<Tab>("skills");
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<SkillFilter>("all");
  const [entries, setEntries] = useState<Record<string, LibrarySkillEntry>>({});
  const [collections, setCollections] = useState<SkillCollection[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [selectedName, setSelectedName] = useState<string | null>(null);
  const [selectedCollectionName, setSelectedCollectionName] = useState<string | null>(null);
  const [previews, setPreviews] = useState<Record<string, string>>({});
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let cancelled = false;
    async function load(): Promise<void> {
      try {
        const [skillList, skillCollections] = await Promise.all([
          invoke<LibrarySkillEntry[]>("get_skills"),
          invoke<SkillCollection[]>("get_skill_collections"),
        ]);
        if (cancelled) return;
        const byKey: Record<string, LibrarySkillEntry> = {};
        for (const entry of skillList) byKey[entry.name] = entry;
        setEntries(byKey);
        setCollections(skillCollections);
      } catch (err) {
        if (!cancelled) setLoadError(uiText("Could not load the library: {0}", String(err)));
      } finally {
        if (!cancelled) setLoading(false);
      }
    }
    void load();
    return () => {
      cancelled = true;
    };
  }, []);

  const libraryNames = useMemo(
    () => new Set(availableSkills.filter((s) => s !== "automatic")),
    [availableSkills],
  );
  const selectedSet = useMemo(() => new Set(selectedSkills), [selectedSkills]);
  const needle = query.trim().toLowerCase();

  const skillRows = useMemo(() => {
    return [...libraryNames]
      .sort(byName)
      .map((name) => ({ name, entry: entries[name] }))
      .filter(({ name, entry }) => {
        if (filter === "added" && !selectedSet.has(name)) return false;
        if (filter === "not-added" && selectedSet.has(name)) return false;
        if (!needle) return true;
        return (
          name.toLowerCase().includes(needle) ||
          (entry?.description ?? "").toLowerCase().includes(needle) ||
          (entry?.collection ?? "").toLowerCase().includes(needle)
        );
      });
  }, [libraryNames, entries, selectedSet, filter, needle]);

  const collectionRows = useMemo(() => {
    return collections
      .map((collection) => {
        const inLibrary = collection.skills.filter((s) => libraryNames.has(s));
        const toAdd = inLibrary.filter((s) => !selectedSet.has(s));
        return { collection, inLibrary, toAdd, missing: collection.skills.length - inLibrary.length };
      })
      // The registry can still name skills deleted from the library. A
      // collection with none left has nothing to add, so it is hidden.
      .filter(({ inLibrary }) => inLibrary.length > 0)
      .filter(({ collection, inLibrary }) => {
        if (!needle) return true;
        return (
          collection.name.toLowerCase().includes(needle) ||
          inLibrary.some((s) => s.toLowerCase().includes(needle))
        );
      });
  }, [collections, libraryNames, selectedSet, needle]);

  const collectionCount = useMemo(
    () => collections.filter((c) => c.skills.some((s) => libraryNames.has(s))).length,
    [collections, libraryNames],
  );

  const selectedCollection = collectionRows.find((r) => r.collection.name === selectedCollectionName) ?? null;

  useEffect(() => {
    if (!selectedName || !onReadSkill || previews[selectedName] !== undefined) return;
    const name = selectedName;
    let cancelled = false;
    setPreviewError(null);
    onReadSkill(name)
      .then((content) => {
        if (!cancelled) setPreviews((prev) => ({ ...prev, [name]: content }));
      })
      .catch((err: unknown) => {
        if (!cancelled) setPreviewError(uiText("Could not read {0}: {1}", name, String(err)));
      });
    return () => {
      cancelled = true;
    };
  }, [selectedName, onReadSkill, previews]);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  async function addNames(names: string[]): Promise<void> {
    if (names.length === 0) return;
    setBusy(true);
    try {
      await onAddMany(names);
    } finally {
      setBusy(false);
    }
  }

  const activeSkill = selectedName ? entries[selectedName] : undefined;
  const activePreview = selectedName ? previews[selectedName] : undefined;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center"
      style={{ background: "rgba(0,0,0,0.6)" }}
      onClick={onClose}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="skill-library-title"
        className="flex flex-col bg-bg-sidebar border border-border-strong rounded-lg shadow-xl w-[min(960px,92vw)] h-[min(640px,85vh)]"
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div className="flex items-center justify-between px-4 py-3 border-b border-border-strong/40">
          <h2 id="skill-library-title" className="text-[14px] font-semibold text-text-base">
            {uiText("Add skills from library")}
          </h2>
          <button onClick={onClose} aria-label={uiText("Close")} className="text-text-muted hover:text-text-base">
            <X size={16} />
          </button>
        </div>

        {/* Tabs and search */}
        <div className="flex items-center gap-3 px-4 py-2 border-b border-border-strong/40">
          <div className="flex gap-1">
            {(["skills", "collections"] as const).map((t) => (
              <button
                key={t}
                onClick={() => setTab(t)}
                className={`text-[12px] px-2.5 py-1 rounded-md ${tab === t ? "bg-bg-input text-text-base" : "text-text-muted hover:text-text-base"}`}
              >
                {t === "skills" ? uiText("Skills ({0})", libraryNames.size) : uiText("Collections ({0})", collectionCount)}
              </button>
            ))}
          </div>
          <div className="relative flex-1">
            <Search size={13} className="absolute left-2 top-1/2 -translate-y-1/2 text-text-muted" />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={tab === "skills" ? uiText("Search skills by name, description or collection") : uiText("Search collections by name or skill")}
              className="w-full pl-7 pr-2 py-1.5 text-[12px] bg-bg-input border border-border-strong/40 rounded-md text-text-base"
            />
          </div>
          {tab === "skills" && (
            <select
              value={filter}
              onChange={(e) => setFilter(e.target.value as SkillFilter)}
              className="text-[12px] bg-bg-input border border-border-strong/40 rounded-md px-2 py-1.5 text-text-base"
            >
              <option value="all">{uiText("All")}</option>
              <option value="not-added">{uiText("Not added")}</option>
              <option value="added">{uiText("Added")}</option>
            </select>
          )}
        </div>

        {loadError && (
          <div className="px-4 py-2 text-[12px] text-danger">{loadError}</div>
        )}

        {/* Body */}
        <div className="flex flex-1 min-h-0">
          {/* List */}
          <div className="w-[360px] border-r border-border-strong/40 overflow-y-auto">
            {loading && <p className="p-4 text-[12px] text-text-muted">{uiText("Loading library…")}</p>}
            {!loading && tab === "skills" && skillRows.length === 0 && (
              <p className="p-4 text-[12px] text-text-muted">
                {libraryNames.size === 0 ? uiText("No skills in the library yet.") : uiText("No skills match.")}
              </p>
            )}
            {!loading && tab === "skills" &&
              skillRows.map(({ name, entry }) => {
                const added = selectedSet.has(name);
                return (
                  <div
                    key={name}
                    onClick={() => setSelectedName(name)}
                    className={`flex items-start gap-2 px-3 py-2 cursor-pointer border-b border-border-strong/20 ${selectedName === name ? "bg-bg-input" : "hover:bg-bg-input/60"}`}
                  >
                    <div className="flex-1 min-w-0">
                      <div className="text-[12px] font-medium text-text-base truncate">{name}</div>
                      {entry?.description && (
                        <div className="text-[11px] text-text-muted line-clamp-2">{entry.description}</div>
                      )}
                    </div>
                    {added ? (
                      <span className="flex items-center gap-1 text-[11px] text-text-muted shrink-0">
                        <Check size={12} /> {uiText("Added")}
                      </span>
                    ) : (
                      <button
                        disabled={busy}
                        onClick={(e) => { e.stopPropagation(); void addNames([name]); }}
                        aria-label={uiText("Add {0}", name)}
                        className="flex items-center gap-1 text-[11px] text-brand hover:text-brand-hover shrink-0 disabled:opacity-50"
                      >
                        <Plus size={12} /> {uiText("Add")}
                      </button>
                    )}
                  </div>
                );
              })}
            {!loading && tab === "collections" && collectionRows.length === 0 && (
              <p className="p-4 text-[12px] text-text-muted">
                {needle
                  ? uiText("No collections match.")
                  : uiText("No skill collections in your library. Skills imported from a repository are grouped here.")}
              </p>
            )}
            {!loading && tab === "collections" &&
              collectionRows.map(({ collection, inLibrary, toAdd }) => (
                <div
                  key={collection.name}
                  onClick={() => setSelectedCollectionName(collection.name)}
                  className={`px-3 py-2 cursor-pointer border-b border-border-strong/20 ${selectedCollectionName === collection.name ? "bg-bg-input" : "hover:bg-bg-input/60"}`}
                >
                  <div className="flex items-center gap-2">
                    <Layers size={12} className="text-icon-skill" />
                    <span className="text-[12px] font-medium text-text-base truncate">{collection.name}</span>
                  </div>
                  <div className="text-[11px] text-text-muted mt-0.5">
                    {inLibrary.length} {uiText("in library")}
                    {toAdd.length === 0 && inLibrary.length > 0 ? uiText(" · all added") : ""}
                  </div>
                </div>
              ))}
          </div>

          {/* Detail */}
          <div className="flex-1 min-w-0 overflow-y-auto p-4">
            {tab === "skills" && !selectedName && (
              <p className="text-[12px] text-text-muted">{uiText("Select a skill to see its details.")}</p>
            )}
            {tab === "skills" && selectedName && (
              <div className="space-y-3">
                <div className="flex items-center justify-between gap-3">
                  <h3 className="text-[14px] font-semibold text-text-base truncate">{selectedName}</h3>
                  {selectedSet.has(selectedName) ? (
                    <span className="flex items-center gap-1 text-[12px] text-text-muted"><Check size={12} /> {uiText("Added")}</span>
                  ) : (
                    <button
                      disabled={busy}
                      onClick={() => void addNames([selectedName])}
                      className="flex items-center gap-1 text-[12px] text-brand hover:text-brand-hover disabled:opacity-50"
                    >
                      <Plus size={12} /> {uiText("Add to selection")}
                    </button>
                  )}
                </div>
                {activeSkill?.description && (
                  <p className="text-[12px] text-text-base">{activeSkill.description}</p>
                )}
                <dl className="text-[11px] text-text-muted space-y-1">
                  {activeSkill?.collection && (
                    <div><dt className="inline font-medium">{uiText("Collection:")} </dt><dd className="inline">{activeSkill.collection}</dd></div>
                  )}
                  {activeSkill?.license && (
                    <div><dt className="inline font-medium">{uiText("License:")} </dt><dd className="inline">{activeSkill.license}</dd></div>
                  )}
                </dl>
                {previewError && <p className="text-[12px] text-danger">{previewError}</p>}
                {onReadSkill && activePreview !== undefined && (
                  <div className="border-t border-border-strong/40 pt-3">
                    <MarkdownPreview content={stripFrontmatter(activePreview)} />
                  </div>
                )}
              </div>
            )}

            {tab === "collections" && !selectedCollection && (
              <p className="text-[12px] text-text-muted">{uiText("Select a collection to see its skills.")}</p>
            )}
            {tab === "collections" && selectedCollection && (
              <div className="space-y-3">
                <div>
                  <h3 className="text-[14px] font-semibold text-text-base">{selectedCollection.collection.name}</h3>
                </div>
                <div className="flex items-center justify-between gap-3">
                  <span className="text-[12px] text-text-muted">
                    {selectedCollection.inLibrary.length} {uiText("of")} {selectedCollection.collection.skills.length} {uiText("in library")}
                  </span>
                  <button
                    disabled={busy || selectedCollection.toAdd.length === 0}
                    onClick={() => void addNames(selectedCollection.toAdd)}
                    className="flex items-center gap-1 text-[12px] text-brand hover:text-brand-hover disabled:opacity-50"
                  >
                    <Plus size={12} /> {uiText("Add")} {selectedCollection.toAdd.length} {uiText("skill")}{selectedCollection.toAdd.length === 1 ? "" : uiText("s")}
                  </button>
                </div>
                {selectedCollection.missing > 0 && (
                  <p className="text-[11px] text-text-muted">
                    {selectedCollection.missing} {uiText("skill")}{selectedCollection.missing === 1 ? uiText(" is") : uiText("s are")} {uiText("not in your library and will be skipped.")}
                  </p>
                )}
                <ul className="space-y-1">
                  {selectedCollection.collection.skills.map((s) => {
                    const inLibrary = libraryNames.has(s);
                    const added = selectedSet.has(s);
                    const description = entries[s]?.description;
                    return (
                      <li key={s} className="flex items-start gap-2 text-[12px]">
                        <span className="flex-1 min-w-0">
                          <span className={inLibrary ? "text-text-base" : "text-text-muted"}>{s}</span>
                          {description && <span className="block text-[11px] text-text-muted">{description}</span>}
                        </span>
                        <span className="text-[11px] text-text-muted shrink-0">
                          {added ? uiText("Added") : inLibrary ? "" : uiText("Not in library")}
                        </span>
                      </li>
                    );
                  })}
                </ul>
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
