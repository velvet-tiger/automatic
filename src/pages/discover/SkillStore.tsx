import React, { useState, useEffect, useRef, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useUi2 } from "../../lib/ui2";
import { ItemPageHeader, UI2_ITEM_PAGE } from "./ItemPageHeader";
import { DISCOVER_GRID, DiscoverCard } from "./DiscoverCard";
import { DiscoverHeader, DiscoverSuggestion } from "./DiscoverHeader";
import { trackSkillInstalled, trackSkillUpdated } from "../../lib/analytics";
import { AuthorSection } from "../../components/AuthorPanel";
import { handleExternalLinkClick } from "../../lib/externalLinks";
import {
  Search,
  Download,
  ExternalLink,
  Loader2,
  CheckCircle2,
  Package,
  ArrowRight,
  ArrowLeft,
} from "lucide-react";
import { GithubMark } from "../../components/GithubMark";
import featuredSkillsData from "../../../src-tauri/assets/discover/featured-skills.json";
import { SkillAvatar } from "../../components/SkillAvatar";
import {
  formatAssetScanResult,
  warningFindings,
  type AssetSecurityScanResult,
} from "../../lib/assetSecurity";
import { parseFrontmatter } from "../../lib/frontmatter";
import {
  UI2_BOX,
  UI2_BUTTON,
  UI2_HEADING,
  UI2_PRIMARY_BUTTON,
  UI2_QUIET_BUTTON,
} from "../../lib/ui2Classes";

interface RemoteSkillResult {
  id: string;
  name: string;
  installs: number;
  source: string;
}

function formatInstalls(count: number): string {
  if (count >= 1_000_000) return `${(count / 1_000_000).toFixed(1).replace(/\.0$/, "")}M`;
  if (count >= 1_000) return `${(count / 1_000).toFixed(1).replace(/\.0$/, "")}k`;
  return `${count}`;
}

// ── Markdown renderer ───────────────────────────────────────────────────────
// Lightweight line-by-line renderer — no external dependency needed.

function renderMarkdown(md: string): React.ReactElement {
  const lines = md.split("\n");
  const elements: React.ReactElement[] = [];
  let i = 0;
  let key = 0;

  const nextKey = () => key++;

  // Inline formatting: **bold**, `code`, _italic_
  function inlineFormat(text: string): React.ReactElement {
    const parts: (string | React.ReactElement)[] = [];
    const regex = /(`[^`]+`|\*\*[^*]+\*\*|__[^_]+__|_[^_]+_|\*[^*]+\*)/g;
    let last = 0;
    let m: RegExpExecArray | null;

    while ((m = regex.exec(text)) !== null) {
      if (m.index > last) parts.push(text.slice(last, m.index));
      const token = m[0];
      if (token.startsWith("`")) {
        parts.push(
          <code
            key={nextKey()}
            className="px-1 py-0.5 rounded bg-bg-input text-icon-skill font-mono text-[11px] ui2:text-text-muted"
          >
            {token.slice(1, -1)}
          </code>
        );
      } else if (token.startsWith("**") || token.startsWith("__")) {
        parts.push(
          <strong key={nextKey()} className="font-semibold text-text-base">
            {token.slice(2, -2)}
          </strong>
        );
      } else {
        parts.push(
          <em key={nextKey()} className="italic text-text-base">
            {token.slice(1, -1)}
          </em>
        );
      }
      last = m.index + token.length;
    }
    if (last < text.length) parts.push(text.slice(last));
    return <span>{parts}</span>;
  }

  while (i < lines.length) {
    const line = lines[i]!;

    // Fenced code block
    if (line.startsWith("```")) {
      const lang = line.slice(3).trim();
      const codeLines: string[] = [];
      i++;
      while (i < lines.length && !lines[i]!.startsWith("```")) {
        codeLines.push(lines[i]!);
        i++;
      }
      elements.push(
        <pre
          key={nextKey()}
          className={`mt-2 mb-4 bg-bg-input border border-border-strong/40 rounded-md px-4 py-3 font-mono text-[11px] text-text-base leading-relaxed overflow-x-auto whitespace-pre ${UI2_BOX}`}
        >
          {lang && (
            <span className={`block text-[10px] text-text-muted mb-2 uppercase tracking-wider ${UI2_HEADING}`}>
              {lang}
            </span>
          )}
          {codeLines.join("\n")}
        </pre>
      );
      i++;
      continue;
    }

    // H1
    if (line.startsWith("# ")) {
      elements.push(
        <h1 key={nextKey()} className="text-[18px] font-semibold text-text-base mt-5 mb-2">
          {inlineFormat(line.slice(2))}
        </h1>
      );
      i++;
      continue;
    }

    // H2
    if (line.startsWith("## ")) {
      elements.push(
        <h2
          key={nextKey()}
          className="text-[14px] font-semibold text-text-base mt-5 mb-2 pb-1.5 border-b border-border-strong/40 ui2:border-line"
        >
          {inlineFormat(line.slice(3))}
        </h2>
      );
      i++;
      continue;
    }

    // H3
    if (line.startsWith("### ")) {
      elements.push(
        <h3 key={nextKey()} className="text-[13px] font-semibold text-text-base mt-4 mb-1.5">
          {inlineFormat(line.slice(4))}
        </h3>
      );
      i++;
      continue;
    }

    // Unordered list item. Native outside markers sit on the first line, as in
    // MarkdownPreview; a flex-row dot drifts high (VEL-500).
    if (/^[-*] /.test(line)) {
      const items: React.ReactElement[] = [];
      while (i < lines.length && /^[-*] /.test(lines[i]!)) {
        items.push(
          <li key={nextKey()} className="text-[13px] text-text-base leading-relaxed">
            {inlineFormat(lines[i]!.replace(/^[-*] /, ""))}
          </li>
        );
        i++;
      }
      elements.push(
        <ul key={nextKey()} className="my-2 space-y-1.5 pl-4 list-disc list-outside marker:text-text-muted">
          {items}
        </ul>
      );
      continue;
    }

    // Ordered list item
    if (/^\d+\. /.test(line)) {
      const items: React.ReactElement[] = [];
      let n = 1;
      while (i < lines.length && /^\d+\. /.test(lines[i]!)) {
        items.push(
          <li key={nextKey()} className="flex gap-2.5 text-[13px] text-text-base leading-relaxed">
            <span className="flex-shrink-0 text-[11px] text-text-muted font-mono w-4 text-right mt-0.5">
              {n}.
            </span>
            <span>{inlineFormat(lines[i]!.replace(/^\d+\. /, ""))}</span>
          </li>
        );
        i++;
        n++;
      }
      elements.push(
        <ol key={nextKey()} className="my-2 space-y-1.5">
          {items}
        </ol>
      );
      continue;
    }

    // Markdown table — detected by pipe-delimited line followed by separator row
    if (line.includes("|") && i + 1 < lines.length && /^\|?[\s|:-]+\|/.test(lines[i + 1]!)) {
      const parseRow = (row: string) =>
        row
          .replace(/^\|/, "")
          .replace(/\|$/, "")
          .split("|")
          .map((cell) => cell.trim());

      const headers = parseRow(line);
      i += 2; // skip header + separator

      const rows: string[][] = [];
      while (i < lines.length && lines[i]!.includes("|")) {
        rows.push(parseRow(lines[i]!));
        i++;
      }

      elements.push(
        <div key={nextKey()} className="my-4 overflow-x-auto">
          <table className="w-full text-[12px] border-collapse">
            <thead>
              <tr>
                {headers.map((h, hi) => (
                  <th
                    key={hi}
                    className="text-left px-3 py-2 text-text-base font-semibold border-b border-border-strong/30 bg-bg-input whitespace-nowrap ui2:border-line"
                  >
                    {inlineFormat(h)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows.map((cells, ri) => (
                <tr key={ri} className="bg-bg-base">
                  {cells.map((cell, ci) => (
                    <td
                      key={ci}
                      className="px-3 py-2 text-text-base border-b border-border-strong/20 align-top ui2:border-line"
                    >
                      {inlineFormat(cell)}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      );
      continue;
    }

    // Horizontal rule
    if (/^---+$/.test(line.trim())) {
      elements.push(<hr key={nextKey()} className="my-4 border-border-strong/40 ui2:border-line" />);
      i++;
      continue;
    }

    // Blank line
    if (line.trim() === "") {
      i++;
      continue;
    }

    // Paragraph
    elements.push(
      <p key={nextKey()} className="text-[13px] text-text-base leading-relaxed my-2">
        {inlineFormat(line)}
      </p>
    );
    i++;
  }

  return <>{elements}</>;
}

// ── Registry types (mirrors Rust SkillSource) ────────────────────────────────

interface SkillSource {
  source: string; // "owner/repo"
  id: string;     // "owner/repo/skill-name"
}

// ── Component ───────────────────────────────────────────────────────────────

export default function SkillStore({ resetKey, initialSkillId, onInitialSkillIdConsumed, initialQuery, onInitialQueryConsumed, initialSkillResult, onInitialSkillResultConsumed }: { resetKey?: number; initialSkillId?: string | null; onInitialSkillIdConsumed?: () => void; initialQuery?: string | null; onInitialQueryConsumed?: () => void; initialSkillResult?: RemoteSkillResult | null; onInitialSkillResultConsumed?: () => void }) {
  const ui2 = useUi2();
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<RemoteSkillResult[]>([]);
  const [selected, setSelected] = useState<RemoteSkillResult | null>(null);
  const [rawContent, setRawContent] = useState<string>("");
  const [searching, setSearching] = useState(false);
  const [loadingPreview, setLoadingPreview] = useState(false);
  // registry: skill name → SkillSource, loaded from ~/.automatic/skills.json
  const [registry, setRegistry] = useState<Record<string, SkillSource>>({});
  const [importing, setImporting] = useState(false);
  const [updating, setUpdating] = useState(false);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [previewNotice, setPreviewNotice] = useState<string | null>(null);
  const [showDuplicates, setShowDuplicates] = useState(false);
  const debounceRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  // Return to landing when the nav item is clicked again
  useEffect(() => {
    if (resetKey !== undefined) {
      setSelected(null);
      setRawContent("");
      setQuery("");
      setResults([]);
      setPreviewError(null);
      setActionError(null);
      setPreviewNotice(null);
      setSearchError(null);
    }
  }, [resetKey]);

  // ── Load registry on mount ───────────────────────────────────────────────

  const loadRegistry = useCallback(async () => {
    try {
      const raw: string = await invoke("get_skill_sources");
      setRegistry(JSON.parse(raw));
    } catch {
      // Non-fatal — just means no skills have been imported yet
    }
  }, []);

  useEffect(() => { loadRegistry(); }, [loadRegistry]);

  // ── Search ──────────────────────────────────────────────────────────────

  const doSearch = useCallback(async (q: string) => {
    if (q.trim().length < 2) {
      setResults([]);
      setSearchError(null);
      return;
    }
    setSearching(true);
    setSearchError(null);
    try {
      const res: RemoteSkillResult[] = await invoke("search_remote_skills", { query: q });
      setResults(res);
      setShowDuplicates(false);
    } catch (err: any) {
      setSearchError(`Search failed: ${err}`);
      setResults([]);
    } finally {
      setSearching(false);
    }
  }, []);

  useEffect(() => {
    if (debounceRef.current) clearTimeout(debounceRef.current);
    debounceRef.current = setTimeout(() => doSearch(query), 300);
    return () => {
      if (debounceRef.current) clearTimeout(debounceRef.current);
    };
  }, [query, doSearch]);

  // ── Select / deselect ───────────────────────────────────────────────────

  const handleSelect = useCallback(
    async (skill: RemoteSkillResult) => {
      if (selected?.id === skill.id) {
        setSelected(null);
        setRawContent("");
        setPreviewError(null);
        setActionError(null);
        setPreviewNotice(null);
        return;
      }

      setSelected(skill);
      setRawContent("");
      setPreviewError(null);
      setActionError(null);
      setPreviewNotice(null);
      setLoadingPreview(true);
      try {
        const content: string = await invoke("fetch_remote_skill_content", {
          source: skill.source,
          name: skill.name,
        });
        setRawContent(content);
      } catch (err: any) {
        setPreviewError(`Could not load preview: ${err}`);
      } finally {
        setLoadingPreview(false);
      }
    },
    [selected]
  );

  // ── Auto-select from deep-link ───────────────────────────────────────────
  // Uses featured-skills data (synchronously available) to open an item on mount.
  useEffect(() => {
    if (!initialSkillId) return;
    const skill = featuredSkillsData.find((s) => s.id === initialSkillId);
    if (skill) {
      handleSelect({ id: skill.id, name: skill.name, source: skill.source, installs: skill.installs });
    }
    onInitialSkillIdConsumed?.();
  }, [initialSkillId, handleSelect, onInitialSkillIdConsumed]);

  // ── Auto-select from AI suggestion result ────────────────────────────────
  // When the caller has a full RemoteSkillResult (from AI suggestion metadata),
  // select it directly — bypassing the featured-skills lookup.
  useEffect(() => {
    if (!initialSkillResult) return;
    handleSelect(initialSkillResult);
    onInitialSkillResultConsumed?.();
  }, [initialSkillResult, handleSelect, onInitialSkillResultConsumed]);

  // ── Pre-populate search from deep-link query ─────────────────────────────
  useEffect(() => {
    if (!initialQuery) return;
    setQuery(initialQuery);
    onInitialQueryConsumed?.();
  }, [initialQuery, onInitialQueryConsumed]);

  // ── Import ──────────────────────────────────────────────────────────────

  const importSkill = useCallback(async () => {
    if (!selected || !rawContent) return;
    setImporting(true);
    setActionError(null);
    setPreviewNotice(null);
    try {
      // The engine fetches the whole skill folder and scans every file. A
      // blocked result means nothing was written. `previewed` makes the
      // engine refuse a SKILL.md other than the one shown here.
      const scan = await invoke<AssetSecurityScanResult>("import_remote_skill", {
        source: selected.source,
        id: selected.id,
        name: selected.name,
        previewed: rawContent,
      });
      if (scan.blocked) {
        setActionError(formatAssetScanResult(scan, "skill"));
        return;
      }
      const warnings = warningFindings(scan);
      trackSkillInstalled(selected.name, selected.source);
      // Update local registry mirror
      setRegistry((prev) => ({
        ...prev,
        [selected.name]: { source: selected.source, id: selected.id },
      }));
      setPreviewNotice(
        warnings.length > 0 ? formatAssetScanResult(scan, "skill") : null,
      );
    } catch (err: any) {
      setActionError(`Import failed: ${err}`);
    } finally {
      setImporting(false);
    }
  }, [selected, rawContent]);

  // ── Update ───────────────────────────────────────────────────────────────
  // Re-fetches the remote skill folder and replaces the local copy.

  const updateSkill = useCallback(async () => {
    if (!selected || !rawContent) return;
    setUpdating(true);
    setActionError(null);
    setPreviewNotice(null);
    try {
      const scan = await invoke<AssetSecurityScanResult>("import_remote_skill", {
        source: selected.source,
        id: selected.id,
        name: selected.name,
        previewed: rawContent,
      });
      if (scan.blocked) {
        setActionError(formatAssetScanResult(scan, "skill"));
        return;
      }
      const warnings = warningFindings(scan);
      trackSkillUpdated(selected.name);
      // Refresh the preview. The update is already installed, so a failure
      // here only affects the preview.
      try {
        const fresh: string = await invoke("fetch_remote_skill_content", {
          source: selected.source,
          name: selected.name,
        });
        setRawContent(fresh);
      } catch (err: any) {
        setPreviewError(`Could not load preview: ${err}`);
      }
      setPreviewNotice(
        warnings.length > 0 ? formatAssetScanResult(scan, "skill") : null,
      );
    } catch (err: any) {
      setActionError(`Update failed: ${err}`);
    } finally {
      setUpdating(false);
    }
  }, [selected, rawContent]);

  // ── Derived state ───────────────────────────────────────────────────────

  // A skill is "imported" if it appears in the registry with matching id
  const isImported = selected
    ? Object.values(registry).some((s) => s.id === selected.id)
    : false;

  const { meta, body } = rawContent ? parseFrontmatter(rawContent) : { meta: {}, body: "" };
  const displayName = meta.name || selected?.name || "";
  const description = meta.description || "";

  // Resolve the license to display in the sidebar.
  // 1. Use meta.license only if it looks like a concise SPDX identifier (no spaces,
  //    or short tokens like "Apache-2.0"), not freeform prose like "See LICENSE file...".
  // 2. Fall back to the license declared in featured-skills.json for the selected skill.
  const featuredEntry = selected
    ? featuredSkillsData.find((f) => f.id === selected.id)
    : null;
  const metaLicenseIsClean = meta.license
    ? meta.license.length <= 30 && !/\s{2,}|see |complete terms/i.test(meta.license)
    : false;
  const resolvedLicense: string | null =
    (metaLicenseIsClean ? meta.license : null) ??
    ("license" in (featuredEntry ?? {}) ? (featuredEntry as { license?: string }).license ?? null : null);

  const searchInputRef = useRef<HTMLInputElement>(null);

  const SAMPLE_SEARCHES = [
    "laravel",
    "react best practices",
    "github workflow",
    "code review",
    "tailwind",
    "pair programming",
  ];

  const closePreview = () => {
    setSelected(null);
    setRawContent("");
    setPreviewError(null);
    setActionError(null);
    setPreviewNotice(null);
  };

  // UI 2.0 draws this in the page header, the old look next to the command.
  const installButton = isImported ? (
    <button
      onClick={updateSkill}
      disabled={updating || !rawContent}
      className={`flex items-center gap-1.5 px-3 py-2 rounded-md text-[12px] font-medium transition-colors flex-shrink-0 bg-bg-sidebar border border-border-strong/40 hover:border-success text-text-base disabled:opacity-50 disabled:cursor-not-allowed ${UI2_BUTTON}`}
    >
      {updating ? (
        <>
          <Loader2 size={12} className="animate-spin" />
          Updating…
        </>
      ) : (
        <>
          <CheckCircle2 size={12} className="text-icon-skill" />
          Update
        </>
      )}
    </button>
  ) : (
    <button
      onClick={importSkill}
      disabled={importing || !rawContent}
      className={`flex items-center gap-1.5 px-3 py-2 rounded-md text-[12px] font-medium transition-colors flex-shrink-0 bg-brand hover:bg-brand-light text-white disabled:opacity-50 disabled:cursor-not-allowed ${UI2_PRIMARY_BUTTON}`}
    >
      {importing ? (
        <>
          <Loader2 size={12} className="animate-spin" />
          Importing…
        </>
      ) : (
        <>
          <Download size={12} />
          Import
        </>
      )}
    </button>
  );

  // ── Render ──────────────────────────────────────────────────────────────

  // Landing page shown when there is no active query and no skill selected
  if (!query.trim() && !selected) {
    return (
      <div className="flex h-full flex-col overflow-y-auto custom-scrollbar bg-bg-base">
        <div className="flex flex-col px-6 pt-10 pb-10 w-full ui2:px-5 ui2:pt-0 ui2:pb-5">
          <div className="w-full max-w-[1400px] mx-auto ui2:max-w-none">
            {ui2 && (
              <>
                <DiscoverHeader
                  title="Skills"
                  total={null}
                  query={query}
                  onQuery={setQuery}
                  placeholder="Search skills.sh"
                  inputRef={searchInputRef}
                />
                <div className="mb-3.5 -ml-1.5 flex flex-wrap items-center gap-0.5">
                  <span className="px-1.5 text-[12px] text-text-subtle">Try</span>
                  {SAMPLE_SEARCHES.map((s) => (
                    <DiscoverSuggestion key={s} onClick={() => setQuery(s)}>
                      {s}
                    </DiscoverSuggestion>
                  ))}
                  <span className="ml-auto text-[12px] text-text-subtle">
                    From{" "}
                    <a
                      href="https://skills.sh"
                      target="_blank"
                      rel="noopener noreferrer"
                      onClick={handleExternalLinkClick("https://skills.sh")}
                      className="text-text-base underline decoration-line underline-offset-2 hover:decoration-current"
                    >
                      skills.sh
                    </a>
                  </span>
                </div>
              </>
            )}
            {/* Icon + heading */}
            {!ui2 && (
              <div className="text-center mb-6 max-w-lg mx-auto">
                <div className="w-12 h-12 mx-auto mb-4 rounded-2xl bg-icon-skill/10 border border-success/20 flex items-center justify-center">
                  <Download size={20} className="text-icon-skill" strokeWidth={1.5} />
                </div>
                <h2 className="text-[18px] font-semibold text-text-base mb-1.5">Skill Store</h2>
                <p className="text-[13px] text-text-muted leading-relaxed">
                  Browse and install agent skills from{" "}
                  <a
                    href="https://skills.sh"
                    target="_blank"
                    rel="noopener noreferrer"
                    onClick={handleExternalLinkClick("https://skills.sh")}
                    className="text-icon-skill hover:text-icon-skill-light transition-colors ui2:text-text-muted ui2:hover:text-text-base"
                  >
                    skills.sh
                  </a>
                  . Skills are reusable instruction sets that extend what your AI agents can do.
                </p>
              </div>
            )}

            {/* Search + sample chips */}
            {!ui2 && (
              <div className="max-w-2xl mx-auto w-full mb-6">
                <div className="relative mb-3">
                  <Search size={16} className="absolute left-4 top-1/2 -translate-y-1/2 text-text-muted pointer-events-none" />
                  <input
                    ref={searchInputRef}
                    type="text"
                    value={query}
                    onChange={(e) => setQuery(e.target.value)}
                    placeholder="Search for skills…"
                    autoFocus
                    className="w-full bg-bg-input border border-border-strong/40 hover:border-border-strong focus:border-icon-skill rounded-xl pl-11 pr-4 py-3 text-[14px] text-text-base placeholder-text-muted/60 outline-none transition-colors shadow-sm"
                  />
                </div>

                {/* Sample searches */}
                <div className="flex flex-wrap gap-2 justify-center">
                  {SAMPLE_SEARCHES.map((s) => (
                    <button
                      key={s}
                      onClick={() => setQuery(s)}
                      className="px-3 py-1.5 rounded-full bg-bg-sidebar border border-border-strong/40 text-[12px] text-text-muted hover:text-text-base hover:border-border-strong transition-colors"
                    >
                      {s}
                    </button>
                  ))}
                </div>
              </div>
            )}

            {/* Featured skills */}
            <div>
              <h3 className="text-[11px] font-semibold text-text-muted tracking-wider uppercase mb-3 ui2:mb-2 ui2:font-medium ui2:normal-case ui2:tracking-normal ui2:text-text-subtle">
                Featured
              </h3>
              <div className={ui2 ? DISCOVER_GRID : "grid grid-cols-3 2xl:grid-cols-4 gap-4"}>
                {featuredSkillsData.map((skill) => {
                  const alreadyImported = Object.values(registry).some((s) => s.id === skill.id);
                  if (ui2) {
                    return (
                      <DiscoverCard
                        key={skill.id}
                        icon={<SkillAvatar name={skill.displayName || skill.name} source={skill.source} size={28} />}
                        title={skill.displayName || skill.name}
                        subtitle={skill.source}
                        status={alreadyImported ? "Installed" : null}
                        description={skill.description}
                        details={[
                          `${formatInstalls(skill.installs)} installs`,
                          ...("license" in skill && skill.license ? [(skill as { license: string }).license] : []),
                        ]}
                        onClick={() => handleSelect({ id: skill.id, name: skill.name, source: skill.source, installs: skill.installs })}
                      />
                    );
                  }
                  return (
                    <button
                      key={skill.id}
                      onClick={() => handleSelect({ id: skill.id, name: skill.name, source: skill.source, installs: skill.installs })}
                      className="group w-full h-full text-left p-5 rounded-xl bg-bg-input border border-border-strong/40 hover:border-border-strong hover:bg-surface-hover transition-all flex flex-col"
                    >
                      {/* Header */}
                      <div className="flex items-start justify-between gap-3 mb-4 min-h-[52px]">
                        <div className="flex items-center gap-2.5 min-w-0">
                          <SkillAvatar
                            name={skill.displayName || skill.name}
                            source={skill.source}
                            size={36}
                          />
                          <div className="min-w-0">
                            <div className="text-[14px] font-semibold text-text-base leading-snug truncate">
                              {skill.displayName || skill.name}
                            </div>
                            <span className="text-[10px] font-medium text-icon-skill truncate block">
                              {skill.source}
                            </span>
                          </div>
                        </div>
                        <div className="flex items-center gap-1.5 flex-shrink-0 mt-0.5">
                          {alreadyImported && (
                            <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-icon-skill/10 border border-icon-skill/20 text-[10px] font-medium text-icon-skill">
                              <CheckCircle2 size={10} />
                              Installed
                            </span>
                          )}
                          <ArrowRight size={13} className="text-surface group-hover:text-text-muted transition-colors" />
                        </div>
                      </div>

                      {/* Description */}
                      <div className="flex-1 min-h-0">
                        <p className="text-[12px] text-text-muted leading-relaxed line-clamp-3">
                          {skill.description}
                        </p>
                      </div>

                      {/* Pills */}
                      <div className="flex flex-wrap gap-1.5 mt-3">
                        <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-bg-sidebar border border-border-strong/40 text-[10px] text-text-muted">
                          <Download size={10} />
                          {formatInstalls(skill.installs)} installs
                        </span>
                        {"license" in skill && skill.license && (
                          <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-bg-sidebar border border-border-strong/40 text-[10px] text-text-muted">
                            <svg width="9" height="9" viewBox="0 0 16 16" fill="currentColor">
                              <path d="M8.75.75V2h.985c.304 0 .603.08.867.231l1.29.736c.038.022.08.033.124.033h2.234a.75.75 0 0 1 0 1.5h-.427l2.111 4.692a.75.75 0 0 1-.154.838l-.53-.53.529.531-.001.002-.002.002-.006.006-.006.005-.01.01-.045.04c-.21.176-.441.327-.686.45C14.556 10.78 13.88 11 13 11a4.498 4.498 0 0 1-2.023-.454 3.544 3.544 0 0 1-.686-.45l-.045-.04-.016-.015-.006-.006-.004-.004v-.001a.75.75 0 0 1-.154-.838L12.178 4.5h-.162c-.305 0-.604-.079-.868-.231l-1.29-.736a.245.245 0 0 0-.124-.033H8.75V13h2.5a.75.75 0 0 1 0 1.5h-6.5a.75.75 0 0 1 0-1.5h2.5V3.5h-.984a.245.245 0 0 0-.124.033l-1.29.736c-.264.152-.563.231-.868.231h-.162l2.112 4.692a.75.75 0 0 1-.154.838l-.53-.53.529.531-.001.002-.002.002-.006.006-.016.015-.045.04c-.21.176-.441.327-.686.45C4.556 10.78 3.88 11 3 11a4.498 4.498 0 0 1-2.023-.454 3.544 3.544 0 0 1-.686-.45l-.045-.04-.016-.015-.006-.006-.004-.004v-.001a.75.75 0 0 1-.154-.838L2.178 4.5H1.75a.75.75 0 0 1 0-1.5h2.234a.249.249 0 0 0 .125-.033l1.29-.736c.263-.152.562-.231.866-.231H7.25V.75a.75.75 0 0 1 1.5 0Z"/>
                            </svg>
                            {(skill as { license: string }).license}
                          </span>
                        )}
                      </div>

                      {/* Footer */}
                      <div className="flex items-center gap-2 mt-2.5 pt-2.5 border-t border-border-strong/40">
                        <span className="text-[10px] text-text-muted truncate">{skill.source}</span>
                      </div>
                    </button>
                  );
                })}
              </div>
            </div>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="flex h-full">
      {/* Left pane — search + results */}
      <div className="w-[320px] flex-shrink-0 border-r border-border-strong/40 flex flex-col ui2:border-line">
        {/* Back + search box */}
        <div className="p-3 border-b border-border-strong/40 ui2:border-b-0">
           <button
             onClick={() => { setQuery(""); setSelected(null); setRawContent(""); setPreviewError(null); setResults([]); }}
             className="flex items-center gap-1 text-[11px] text-text-muted hover:text-text-base transition-colors mb-2"
           >
             <ArrowLeft size={11} />
             Discover Skills
           </button>
          <div className="relative">
            <Search
              size={13}
              className="absolute left-2.5 top-1/2 -translate-y-1/2 text-text-muted pointer-events-none"
            />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search skills.sh…"
              className="w-full bg-bg-sidebar border border-border-strong/40 rounded-md pl-8 pr-8 py-1.5 text-[13px] text-text-base placeholder-text-muted focus:outline-none focus:border-brand transition-colors ui2:rounded-lg ui2:border-line ui2:bg-transparent"
              autoFocus
            />
            {searching && (
              <Loader2
                size={13}
                className="absolute right-2.5 top-1/2 -translate-y-1/2 text-text-muted animate-spin"
              />
            )}
          </div>
          {searchError && <p className="mt-2 text-[11px] text-red-400 ui2:text-danger-text">{searchError}</p>}
        </div>

        {/* Results list */}
        <div className="flex-1 overflow-y-auto custom-scrollbar">

          {results.length === 0 && !searching && query.trim().length >= 2 && !searchError && (
            <div className="p-4 text-center text-[13px] text-text-muted">No skills found</div>
          )}
          {(() => {
            // Tag each result as duplicate or not (first occurrence of a name wins)
            const seenNames = new Set<string>();
            const tagged = results.map((skill) => {
              const isDuplicate = seenNames.has(skill.name);
              seenNames.add(skill.name);
              return { skill, isDuplicate };
            });
            const duplicateCount = tagged.filter((t) => t.isDuplicate).length;
            const visible = tagged.filter((t) => !t.isDuplicate || showDuplicates);

            return (
              <>
                {visible.map(({ skill, isDuplicate }) => {
                  const isActive = selected?.id === skill.id;
                  const alreadyImported = Object.values(registry).some((s) => s.id === skill.id);
                  return (
                    <button
                       key={skill.id}
                       onClick={() => handleSelect(skill)}
                       className={`w-full text-left px-3 py-2.5 transition-colors ${
                         isActive ? "bg-bg-sidebar ui2:bg-selected" : "hover:bg-bg-sidebar/50 ui2:hover:bg-hovered"
                       } ${isDuplicate ? "opacity-50" : ""}`}
                    >
                      <div className="flex items-start justify-between gap-2">
                        <span className={`text-[13px] font-medium leading-snug break-all ${isDuplicate ? "text-text-muted" : "text-text-base"}`}>
                          {skill.name}
                        </span>
                        <div className="flex items-center gap-1 flex-shrink-0 mt-0.5">
                          {isDuplicate && (
                            <span className="text-[9px] text-text-muted bg-surface rounded px-1 py-[1px] leading-none">
                              duplicate
                            </span>
                          )}
                          {alreadyImported && (
                            <CheckCircle2 size={12} className="text-icon-skill" />
                          )}
                        </div>
                      </div>
                      <div className="flex items-center gap-1.5 mt-0.5">
                        <span className="text-[11px] text-text-muted truncate">{skill.source}</span>
                        <span className="text-[10px] text-text-muted">·</span>
                        <span className="text-[11px] text-icon-skill flex-shrink-0 ui2:text-text-subtle">
                          {formatInstalls(skill.installs)}
                        </span>
                      </div>
                    </button>
                  );
                })}
                {duplicateCount > 0 && (
                  <button
                     onClick={() => setShowDuplicates((v) => !v)}
                     className="w-full text-center px-3 py-2 text-[11px] text-text-muted hover:text-text-muted transition-colors"
                   >
                    {showDuplicates
                      ? "Hide duplicates"
                      : `${duplicateCount} likely duplicate${duplicateCount === 1 ? "" : "s"} hidden`}
                    <span className="ml-1.5 text-[10px] text-text-muted">
                      {showDuplicates ? "▲" : "▼"}
                    </span>
                  </button>
                )}
              </>
            );
          })()}
        </div>
      </div>

      {/* Right pane — preview */}
      <div className="flex-1 flex flex-col min-w-0 overflow-hidden">
        {!selected ? (
          <div className="flex-1 flex items-center justify-center">
            <div className="text-center">
              <div className="w-12 h-12 rounded-full border-2 border-dashed border-border-strong/40 flex items-center justify-center mx-auto mb-4">
                <Download size={18} className="text-text-muted" />
              </div>
              <h3 className="text-[14px] font-medium text-text-base mb-1">
                Select a skill to preview
              </h3>
              <p className="text-[13px] text-text-muted">
                Search above and click a result
              </p>
            </div>
          </div>
        ) : (
          <div className="flex-1 overflow-y-auto custom-scrollbar">
            {loadingPreview ? (
              <div className="flex items-center gap-2 p-6 text-[13px] text-text-muted">
                <Loader2 size={14} className="animate-spin" />
                Loading SKILL.md…
              </div>
            ) : previewError ? (
              <div className="p-8 max-w-lg">
                {/* Back button */}
                <button
                  onClick={closePreview}
                  className="flex items-center gap-1 text-[11px] text-text-muted hover:text-text-base transition-colors mb-6"
                >
                  <ArrowLeft size={11} />
                  Back
                </button>

                <h3 className="text-[15px] font-medium text-text-base mb-2">
                  Skill not found in repository
                </h3>
                <p className="text-[13px] text-text-muted leading-relaxed mb-5">
                  This skill does not conform to any known skill directory structure.
                  It may have been removed from the repository, or stored in an
                  unsupported layout.
                </p>

                {selected && (
                  <div className={`rounded-lg border border-border-strong/40 bg-bg-sidebar/50 p-4 mb-5 ${UI2_BOX}`}>
                    <div className="grid gap-2.5 text-[12px]">
                      <div className="flex items-baseline gap-2">
                        <span className="text-text-muted w-16 flex-shrink-0">Skill</span>
                        <span className="text-text-base font-medium break-all">{selected.name}</span>
                      </div>
                      <div className="flex items-baseline gap-2">
                        <span className="text-text-muted w-16 flex-shrink-0">Source</span>
                        <span className="text-text-muted break-all">{selected.source}</span>
                      </div>
                      <div className="flex items-baseline gap-2">
                        <span className="text-text-muted w-16 flex-shrink-0">ID</span>
                        <span className="text-text-muted break-all font-mono text-[11px]">{selected.id}</span>
                      </div>
                    </div>
                  </div>
                )}

                {selected && (
                  <div className="flex flex-wrap gap-2">
                    <a
                      href={`https://skills.sh/${selected.id}`}
                      target="_blank"
                      rel="noopener noreferrer"
                      onClick={handleExternalLinkClick(`https://skills.sh/${selected.id}`)}
                      className={`inline-flex items-center gap-1.5 text-[12px] text-text-muted hover:text-text-base bg-surface hover:bg-surface-active rounded-md px-3 py-1.5 transition-colors ${UI2_QUIET_BUTTON}`}
                    >
                      <ExternalLink size={11} />
                      View on skills.sh
                    </a>
                    <a
                      href={`https://github.com/${selected.source}`}
                      target="_blank"
                      rel="noopener noreferrer"
                      onClick={handleExternalLinkClick(`https://github.com/${selected.source}`)}
                      className={`inline-flex items-center gap-1.5 text-[12px] text-text-muted hover:text-text-base bg-surface hover:bg-surface-active rounded-md px-3 py-1.5 transition-colors ${UI2_QUIET_BUTTON}`}
                    >
                      <GithubMark size={11} />
                      Browse repository
                    </a>
                  </div>
                )}
              </div>
            ) : (
              <div className={`contents ui2:block ${UI2_ITEM_PAGE}`}>
              {ui2 && (
                <ItemPageHeader
                  backLabel="Skills"
                  onBack={closePreview}
                  title={displayName}
                  facts={[
                    selected.source,
                    `${formatInstalls(selected.installs)} weekly installs`,
                    ...(resolvedLicense ? [resolvedLicense] : []),
                  ]}
                  status={isImported ? "In your Library" : null}
                  description={description || undefined}
                  actions={installButton}
                />
              )}
              <div className="flex min-h-full ui2:min-h-0">
                {/* Main content column */}
                <div className="flex-1 min-w-0 px-8 py-6 ui2:p-0 ui2:pr-8">
                  {/* Breadcrumb */}
                  {!ui2 && (
                  <div className="flex items-center gap-1.5 text-[11px] text-text-muted mb-4">
                    <button
                      onClick={closePreview}
                      className="flex items-center gap-1 hover:text-text-base transition-colors"
                    >
                      <ArrowLeft size={11} />
                      Back
                    </button>
                    <span>/</span>
                    <a
                      href="https://skills.sh"
                      target="_blank"
                      rel="noopener noreferrer"
                      onClick={handleExternalLinkClick("https://skills.sh")}
                      className="hover:text-text-base transition-colors"
                    >
                      skills
                    </a>
                    <span>/</span>
                    <a
                      href={`https://github.com/${selected.source}`}
                      target="_blank"
                      rel="noopener noreferrer"
                      onClick={handleExternalLinkClick(`https://github.com/${selected.source}`)}
                      className="hover:text-text-base transition-colors"
                    >
                      {selected.source}
                    </a>
                    <span>/</span>
                    <span className="text-text-base">{selected.name}</span>
                  </div>
                  )}

                  {/* Title + install command */}
                  <h1 className="text-[22px] font-semibold text-text-base mb-1.5 leading-tight ui2:hidden">
                    {displayName}
                  </h1>
                  <div className="mb-5 pb-5 border-b border-border-strong/40 ui2:border-line">
                    <AuthorSection descriptor={{ type: "github", repo: selected.source }} />
                  </div>

                  {actionError && (
                    <div className="mb-5 rounded-lg border border-red-300/80 bg-red-50 p-3 text-[12px] text-red-950 whitespace-pre-wrap">
                      {actionError}
                    </div>
                  )}
                  {previewNotice && (
                    <div className="mb-5 rounded-lg border border-amber-400/70 bg-amber-100 p-3 text-[12px] text-amber-950 whitespace-pre-wrap">
                      {previewNotice}
                    </div>
                  )}

                  <div className="flex items-center gap-2 mb-5">
                    <code className={`flex-1 bg-bg-input border border-border-strong/40 rounded-md px-3 py-2 font-mono text-[11px] text-text-muted truncate ${UI2_BOX}`}>
                      $ npx skills add {selected.source} --skill {selected.name}
                    </code>
                    {!ui2 && installButton}
                  </div>

                  {/* Description from frontmatter */}
                  {!ui2 && description && (
                    <p className="text-[13px] text-text-muted leading-relaxed mb-6 pb-6 border-b border-border-strong/40">
                      {description}
                    </p>
                  )}

                  {/* Rendered body */}
                  <div>{body && renderMarkdown(body)}</div>
                </div>

                {/* Sidebar — meta. UI 2.0 lists the installs and the license in the header instead. */}
                <div className="w-[180px] flex-shrink-0 border-l border-border-strong/40 px-5 py-6 space-y-6 ui2:border-line ui2:space-y-5 ui2:py-0 ui2:pr-0">

                  {/* Installs */}
                  <div className="ui2:hidden">
                    <div className="text-[10px] font-semibold text-text-muted uppercase tracking-wider mb-1">
                      Weekly Installs
                    </div>
                    <div className="text-[20px] font-semibold text-text-base">
                      {formatInstalls(selected.installs)}
                    </div>
                  </div>

                  {/* Repository */}
                  <div>
                    <div className={`text-[10px] font-semibold text-text-muted uppercase tracking-wider mb-1.5 ${UI2_HEADING}`}>
                      Repository
                    </div>
                    <a
                      href={`https://github.com/${selected.source}`}
                      target="_blank"
                      rel="noopener noreferrer"
                      onClick={handleExternalLinkClick(`https://github.com/${selected.source}`)}
                      className="flex items-center gap-1.5 text-[12px] text-icon-skill hover:text-icon-skill-light transition-colors ui2:text-text-muted ui2:hover:text-text-base"
                    >
                      <GithubMark size={12} className="flex-shrink-0" />
                      <span className="truncate">{selected.source}</span>
                    </a>
                  </div>

                  {/* skills.sh page */}
                  <div>
                    <div className={`text-[10px] font-semibold text-text-muted uppercase tracking-wider mb-1.5 ${UI2_HEADING}`}>
                      skills.sh
                    </div>
                    <a
                      href={`https://skills.sh/${selected.id}`}
                      target="_blank"
                      rel="noopener noreferrer"
                      onClick={handleExternalLinkClick(`https://skills.sh/${selected.id}`)}
                      className="flex items-center gap-1.5 text-[12px] text-icon-skill hover:text-icon-skill-light transition-colors ui2:text-text-muted ui2:hover:text-text-base"
                    >
                      <ExternalLink size={12} className="flex-shrink-0" />
                      <span className="truncate">View page</span>
                    </a>
                  </div>

                  {/* Skill name from frontmatter if different */}
                  {meta.name && meta.name !== selected.name && (
                    <div>
                      <div className={`text-[10px] font-semibold text-text-muted uppercase tracking-wider mb-1 ${UI2_HEADING}`}>
                        Skill ID
                      </div>
                      <div className="flex items-center gap-1.5 text-[12px] text-text-base">
                        <Package size={12} className="flex-shrink-0 text-text-muted" />
                        <span className="truncate">{selected.name}</span>
                      </div>
                    </div>
                  )}

                  {/* License */}
                  {!ui2 && resolvedLicense && (
                    <div>
                      <div className="text-[10px] font-semibold text-text-muted uppercase tracking-wider mb-1.5">
                        License
                      </div>
                      <div className="flex items-center gap-1.5 text-[12px] text-text-base">
                        <svg width="12" height="12" viewBox="0 0 16 16" fill="currentColor" className="flex-shrink-0 text-text-muted">
                          <path d="M8.75.75V2h.985c.304 0 .603.08.867.231l1.29.736c.038.022.08.033.124.033h2.234a.75.75 0 0 1 0 1.5h-.427l2.111 4.692a.75.75 0 0 1-.154.838l-.53-.53.529.531-.001.002-.002.002-.006.006-.006.005-.01.01-.045.04c-.21.176-.441.327-.686.45C14.556 10.78 13.88 11 13 11a4.498 4.498 0 0 1-2.023-.454 3.544 3.544 0 0 1-.686-.45l-.045-.04-.016-.015-.006-.006-.004-.004v-.001a.75.75 0 0 1-.154-.838L12.178 4.5h-.162c-.305 0-.604-.079-.868-.231l-1.29-.736a.245.245 0 0 0-.124-.033H8.75V13h2.5a.75.75 0 0 1 0 1.5h-6.5a.75.75 0 0 1 0-1.5h2.5V3.5h-.984a.245.245 0 0 0-.124.033l-1.29.736c-.264.152-.563.231-.868.231h-.162l2.112 4.692a.75.75 0 0 1-.154.838l-.53-.53.529.531-.001.002-.002.002-.006.006-.016.015-.045.04c-.21.176-.441.327-.686.45C4.556 10.78 3.88 11 3 11a4.498 4.498 0 0 1-2.023-.454 3.544 3.544 0 0 1-.686-.45l-.045-.04-.016-.015-.006-.006-.004-.004v-.001a.75.75 0 0 1-.154-.838L2.178 4.5H1.75a.75.75 0 0 1 0-1.5h2.234a.249.249 0 0 0 .125-.033l1.29-.736c.263-.152.562-.231.866-.231H7.25V.75a.75.75 0 0 1 1.5 0Z"/>
                        </svg>
                        <span className="truncate">{resolvedLicense}</span>
                      </div>
                    </div>
                  )}
                </div>
              </div>
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
