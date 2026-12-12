import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Check, Copy, Download } from "lucide-react";
import { HighlightedCode } from "./HighlightedCode";
import { handleExternalLinkClick, isOpenableExternalUrl } from "../lib/externalLinks";

// ── Shared markdown renderer ──────────────────────────────────────────────────
// Renders a markdown string as styled React elements.
// Supports: fenced code blocks, h1/h2/h3, tables, unordered/ordered lists,
// blockquotes, horizontal rules, inline code, bold, italic, links, and paragraphs.

/**
 * Render `content` as markdown.
 *
 * `codeBlockActions` adds Copy and Download buttons to each fenced code
 * block. It is off by default, so other screens keep their plain blocks.
 */
export function MarkdownPreview({
  content,
  className,
  codeBlockActions = false,
}: {
  content: string;
  className?: string;
  codeBlockActions?: boolean;
}) {
  // Inline formatter. The regex takes the leftmost match, so a code span or
  // link that starts first wins over emphasis inside it. A link that starts
  // before an underscore keeps its address whole.
  function inlineFormat(text: string): React.ReactElement {
    const parts: (string | React.ReactElement)[] = [];
    const regex = /(`[^`]+`|\[([^\]]+)\]\(([^)\s]+)\)|\*\*[^*]+\*\*|__[^_]+__|_[^_]+_|\*[^*]+\*)/g;
    let last = 0;
    let key = 0;
    let m: RegExpExecArray | null;
    while ((m = regex.exec(text)) !== null) {
      if (m.index > last) parts.push(text.slice(last, m.index));
      const t = m[0]!;
      if (t.startsWith("`"))
        parts.push(<code key={key++} className="px-1 py-0.5 rounded bg-bg-input text-text-muted font-mono text-[11px]">{t.slice(1, -1)}</code>);
      else if (t.startsWith("[")) {
        // A link with a scheme Automatic does not open shows its label only.
        const label = inlineFormat(m[2]!);
        const url = m[3]!;
        parts.push(
          isOpenableExternalUrl(url) ? (
            <a key={key++} href={url} onClick={handleExternalLinkClick(url)} className="text-brand hover:underline">{label}</a>
          ) : (
            <span key={key++}>{label}</span>
          )
        );
      }
      else if (t.startsWith("**") || t.startsWith("__"))
        parts.push(<strong key={key++} className="font-semibold text-text-base">{t.slice(2, -2)}</strong>);
      else
        parts.push(<em key={key++} className="italic text-text-base">{t.slice(1, -1)}</em>);
      last = m.index + t.length;
    }
    if (last < text.length) parts.push(text.slice(last));
    return <span>{parts}</span>;
  }

  const lines = content.split("\n");
  const elements: React.ReactElement[] = [];
  let i = 0;
  let k = 0;

  while (i < lines.length) {
    const line = lines[i]!;

    if (line.startsWith("```")) {
      const lang = line.slice(3).trim();
      const codeLines: string[] = [];
      i++;
      while (i < lines.length && !lines[i]!.startsWith("```")) { codeLines.push(lines[i]!); i++; }
      elements.push(
        codeBlockActions ? (
          <CodeBlock key={k++} lang={lang} code={codeLines.join("\n")} />
        ) : (
          <pre key={k++} className="mt-2 mb-4 bg-bg-input border border-border-strong/40 rounded-md px-4 py-3 font-mono text-[11px] text-text-base leading-relaxed overflow-x-auto whitespace-pre">
            {lang && <span className="block text-[10px] text-text-muted mb-2 uppercase tracking-wider">{lang}</span>}
            <HighlightedCode code={codeLines.join("\n")} lang={lang} />
          </pre>
        )
      );
      i++; continue;
    }
    if (line.startsWith("# ")) { elements.push(<h1 key={k++} className="text-[18px] font-semibold text-text-base mt-5 mb-2">{inlineFormat(line.slice(2))}</h1>); i++; continue; }
    if (line.startsWith("## ")) { elements.push(<h2 key={k++} className="text-[14px] font-semibold text-text-base mt-5 mb-2 pb-1.5 border-b border-border-strong/40">{inlineFormat(line.slice(3))}</h2>); i++; continue; }
    if (line.startsWith("### ")) { elements.push(<h3 key={k++} className="text-[13px] font-semibold text-text-base mt-4 mb-1.5">{inlineFormat(line.slice(4))}</h3>); i++; continue; }

    if (line.includes("|") && i + 1 < lines.length && /^\|?[\s|:-]+\|/.test(lines[i + 1]!)) {
      const parseRow = (row: string) => row.replace(/^\|/, "").replace(/\|$/, "").split("|").map(c => c.trim());
      const headers = parseRow(line);
      i += 2;
      const rows: string[][] = [];
      while (i < lines.length && lines[i]!.includes("|")) { rows.push(parseRow(lines[i]!)); i++; }
      elements.push(
        <div key={k++} className="my-4 overflow-x-auto">
          <table className="w-full text-[12px] border-collapse">
            <thead><tr>{headers.map((h, hi) => <th key={hi} className="text-left px-3 py-2 text-text-base font-semibold border-b border-border-strong/30 bg-bg-input whitespace-nowrap">{inlineFormat(h)}</th>)}</tr></thead>
            <tbody>{rows.map((cells, ri) => <tr key={ri} className={ri % 2 === 0 ? "bg-bg-base" : "bg-bg-base"}>{cells.map((cell, ci) => <td key={ci} className="px-3 py-2 text-text-base border-b border-border-strong/20 align-top">{inlineFormat(cell)}</td>)}</tr>)}</tbody>
          </table>
        </div>
      );
      continue;
    }

    if (/^[-*] /.test(line)) {
      // Native outside markers sit on the first line's baseline, and wrapped
      // lines hang under the text. A flex-row dot drifts high on the line.
      const items: React.ReactElement[] = [];
      while (i < lines.length && /^[-*] /.test(lines[i]!)) {
        items.push(<li key={k++} className="text-[13px] text-text-base leading-relaxed">{inlineFormat(lines[i]!.replace(/^[-*] /, ""))}</li>);
        i++;
      }
      elements.push(<ul key={k++} className="my-2 space-y-1.5 pl-4 list-disc list-outside marker:text-text-muted">{items}</ul>);
      continue;
    }
    if (/^\d+\. /.test(line)) {
      const items: React.ReactElement[] = [];
      let n = 1;
      while (i < lines.length && /^\d+\. /.test(lines[i]!)) {
        items.push(<li key={k++} className="flex gap-2.5 text-[13px] text-text-base leading-relaxed"><span className="flex-shrink-0 text-[11px] text-text-muted font-mono w-4 text-right mt-0.5">{n}.</span><span>{inlineFormat(lines[i]!.replace(/^\d+\. /, ""))}</span></li>);
        i++; n++;
      }
      elements.push(<ol key={k++} className="my-2 space-y-1.5">{items}</ol>);
      continue;
    }
    if (line.startsWith("> ") || line === ">") {
      const quoteLines: string[] = [];
      while (i < lines.length && (lines[i]!.startsWith("> ") || lines[i] === ">")) {
        quoteLines.push(lines[i]!.replace(/^> ?/, ""));
        i++;
      }
      elements.push(
        <blockquote key={k++} className="my-3 pl-3 border-l-2 border-border-strong/50 text-[13px] text-text-muted leading-relaxed space-y-1">
          {quoteLines.map((ql, qi) => <p key={qi}>{inlineFormat(ql)}</p>)}
        </blockquote>
      );
      continue;
    }
    if (/^---+$/.test(line.trim())) { elements.push(<hr key={k++} className="my-4 border-border-strong/40" />); i++; continue; }
    if (line.trim() === "") { i++; continue; }
    elements.push(<p key={k++} className="text-[13px] text-text-base leading-relaxed my-2">{inlineFormat(line)}</p>);
    i++;
  }

  return <div className={className ?? "px-6 py-5"}>{elements}</div>;
}

// ── Code block with Copy and Download ─────────────────────────────────────────

/** File extensions for the languages agents usually fence. Others save as .txt. */
const EXTENSIONS: Record<string, string> = {
  markdown: "md",
  md: "md",
  json: "json",
  yaml: "yaml",
  yml: "yaml",
  toml: "toml",
  html: "html",
  css: "css",
  js: "js",
  javascript: "js",
  jsx: "jsx",
  ts: "ts",
  typescript: "ts",
  tsx: "tsx",
  py: "py",
  python: "py",
  rs: "rs",
  rust: "rs",
  sh: "sh",
  bash: "sh",
  shell: "sh",
  zsh: "sh",
  sql: "sql",
  csv: "csv",
  xml: "xml",
};

/** The file name the Save dialog suggests for a block fenced as `lang`. */
export function downloadFileName(lang: string): string {
  return `snippet.${EXTENSIONS[lang.toLowerCase()] ?? "txt"}`;
}

type ActionState = { kind: "idle" } | { kind: "done"; action: "copy" | "save" } | { kind: "error"; message: string };

/** A fenced block with a header row: the language, then Copy and Download. */
function CodeBlock({ lang, code }: { lang: string; code: string }) {
  const [state, setState] = useState<ActionState>({ kind: "idle" });
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => () => {
    if (timer.current) clearTimeout(timer.current);
  }, []);

  const show = (next: ActionState) => {
    if (timer.current) clearTimeout(timer.current);
    setState(next);
    if (next.kind === "done") timer.current = setTimeout(() => setState({ kind: "idle" }), 1500);
  };

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(code);
      show({ kind: "done", action: "copy" });
    } catch (e) {
      show({ kind: "error", message: `Could not copy: ${String(e)}` });
    }
  };

  const download = async () => {
    try {
      const path = await invoke<string | null>("save_text_file", {
        content: code,
        defaultName: downloadFileName(lang),
      });
      // A null path means the user cancelled the dialog.
      if (path) show({ kind: "done", action: "save" });
    } catch (e) {
      show({ kind: "error", message: String(e) });
    }
  };

  const copied = state.kind === "done" && state.action === "copy";
  const saved = state.kind === "done" && state.action === "save";
  const buttonClass =
    "flex items-center gap-1 px-1.5 py-0.5 rounded text-[11px] normal-case tracking-normal text-text-muted hover:text-text-base hover:bg-surface-hover transition-colors";

  return (
    <div className="mt-2 mb-4 bg-bg-input border border-border-strong/40 rounded-md">
      <div className="flex items-center gap-1 pl-4 pr-2 pt-2 select-none">
        <span className="text-[10px] text-text-muted uppercase tracking-wider">{lang}</span>
        <div className="ml-auto flex items-center gap-1">
          <button type="button" onClick={() => void copy()} className={buttonClass}>
            {copied ? <Check size={12} className="text-success" /> : <Copy size={12} />}
            {copied ? "Copied" : "Copy"}
          </button>
          <button type="button" onClick={() => void download()} className={buttonClass}>
            {saved ? <Check size={12} className="text-success" /> : <Download size={12} />}
            {saved ? "Saved" : "Download"}
          </button>
        </div>
      </div>
      {state.kind === "error" && <p className="px-4 pt-1 text-[11px] text-danger break-words">{state.message}</p>}
      <pre className="px-4 pt-2 pb-3 font-mono text-[11px] text-text-base leading-relaxed overflow-x-auto whitespace-pre">
        <HighlightedCode code={code} lang={lang} />
      </pre>
    </div>
  );
}
