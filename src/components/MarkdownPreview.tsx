import React, { createContext, useContext, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Check, Copy, Download, Play } from "lucide-react";
import Markdown, { defaultUrlTransform, type Components, type ExtraProps, type Options } from "react-markdown";
import rehypeRaw from "rehype-raw";
import rehypeSanitize, { defaultSchema } from "rehype-sanitize";
import remarkBreaks from "remark-breaks";
import remarkGfm from "remark-gfm";
import type { Element, ElementContent } from "hast";
import type { Html } from "mdast";
import type {} from "remark-parse"; // Types the `micromarkExtensions` parser data.
import type { Processor } from "unified";
import { FileRef } from "./FileRef";
import { HighlightedCode } from "./HighlightedCode";
import { isCostlyMarkdown, rehypeNestingLimit, rehypeSizeLimit, remarkTableLimit } from "../lib/renderLimits";
import { rehypeShieldFormatting, rehypeUnshieldFormatting } from "../lib/shieldFormatting";
import { handleExternalLinkClick, isOpenableExternalUrl, isWebUrl } from "../lib/externalLinks";
import { isExactFileName, isKnownFileName } from "../lib/fileIcons";
import { parseCodeSpanFileRef, parseFileLinkTarget } from "../lib/fileRefs";
import { runnableBlockCommand } from "../lib/terminal";
import { parsePullUrl } from "../plugins/github-prs/logic";
import type { PullRef } from "../plugins/github-prs/openPull";

// ── Shared markdown renderer ──────────────────────────────────────────────────
// Parses CommonMark plus GitHub extensions (tables, task lists, strikethrough,
// autolinks) with react-markdown, and styles each element to match the app.

/**
 * Render `content` as markdown.
 *
 * `codeBlockActions` adds Copy and Download buttons to each fenced code
 * block. It is off by default, so other screens keep their plain blocks.
 * `onRunCommand`, with `codeBlockActions`, also adds a Run button to shell
 * blocks, and to unfenced blocks of one command line (see
 * `runnableBlockCommand`). It receives the block's one-line command,
 * cleaned and without `console` prompts (see `shellBlockCommand`), and
 * returns why it refused the command, or null once it ran or the user
 * cancelled. `renderCodeBlock`, with `codeBlockActions`, may draw a fenced
 * block its own way (see {@link CodeBlockRenderer}).
 * `onOpenPullRequest` receives a click on a github.com pull request link,
 * such as `https://github.com/acme/app/pull/135`, in place of opening the
 * browser. Without it, those links open the browser like any other.
 */
export function MarkdownPreview({
  content,
  className,
  codeBlockActions = false,
  onRunCommand,
  renderCodeBlock,
  onOpenPullRequest,
}: {
  content: string;
  className?: string;
  codeBlockActions?: boolean;
  onRunCommand?: (command: string) => Promise<string | null>;
  renderCodeBlock?: CodeBlockRenderer;
  onOpenPullRequest?: (pull: PullRef) => void;
}) {
  return (
    <div className={className ?? "px-6 py-5"}>
      <RunCommandContext.Provider value={onRunCommand ?? null}>
        <CodeBlockRendererContext.Provider value={renderCodeBlock ?? null}>
          <OpenPullContext.Provider value={onOpenPullRequest ?? null}>
            <Markdown
              remarkPlugins={REMARK_PLUGINS}
              remarkRehypeOptions={REMARK_REHYPE_OPTIONS}
              urlTransform={transformUrl}
              components={codeBlockActions ? COMPONENTS_WITH_ACTIONS : COMPONENTS}
            >
              {content}
            </Markdown>
          </OpenPullContext.Provider>
        </CodeBlockRendererContext.Provider>
      </RunCommandContext.Provider>
    </div>
  );
}

/**
 * Render `content`, which someone else may have written, as markdown that
 * keeps every line break. Text whose markup is too deep or too large to
 * render shows as plain text, so it cannot freeze or take down the window.
 * HTML in it shows as text, so nothing in it is hidden.
 *
 * `webLinksOnly` is for text from outside this machine: only http and https
 * links work. A mail link, a file link and a path show as plain text.
 *
 * `maxNodes` lowers the size limit, for a screen that shows many texts at
 * once. It also limits the length, which fenced code adds to without nodes.
 */
export function LimitedMarkdown({
  content,
  className,
  webLinksOnly = false,
  maxNodes,
}: {
  content: string;
  className?: string;
  webLinksOnly?: boolean;
  maxNodes?: number;
}) {
  const remarkPlugins = useMemo((): Options["remarkPlugins"] => [remarkGfm, [remarkTableLimit, maxNodes], remarkBreaks], [maxNodes]);
  const rehypePlugins = useMemo((): Options["rehypePlugins"] => [[rehypeSizeLimit, maxNodes], rehypeNestingLimit], [maxNodes]);
  if (maxNodes !== undefined && content.length > maxNodes * CHARACTERS_PER_NODE) {
    return <div className={`whitespace-pre-wrap ${className ?? "px-6 py-5"}`}>{content}</div>;
  }
  return (
    <div className={className ?? "px-6 py-5"}>
      <WebLinksOnlyContext.Provider value={webLinksOnly}>
        <RenderLimit key={`${maxNodes} ${content}`} source={content}>
          <Markdown
            remarkPlugins={remarkPlugins}
            rehypePlugins={rehypePlugins}
            remarkRehypeOptions={REMARK_REHYPE_OPTIONS}
            urlTransform={transformUrl}
            components={COMPONENTS}
          >
            {content}
          </Markdown>
        </RenderLimit>
      </WebLinksOnlyContext.Provider>
    </div>
  );
}

/**
 * Render `content` with bold, italics, code and line breaks only, for a label
 * inside a button. Links, file chips, lists and headings are not valid there,
 * so their markup shows as written, and a label such as `1. Rebase` keeps its
 * number. Paths keep every character: see `PATH_MARKERS`.
 */
export function InlineMarkdown({ content, className }: { content: string; className?: string }) {
  return (
    <span className={className}>
      <RenderLimit key={content} source={content}>
        <Markdown
          remarkPlugins={PATH_MARKERS.test(content) ? INLINE_PATH_REMARK_PLUGINS : INLINE_REMARK_PLUGINS}
          rehypePlugins={LIMITED_REHYPE_PLUGINS}
          remarkRehypeOptions={REMARK_REHYPE_OPTIONS}
          components={INLINE_COMPONENTS}
        >
          {content}
        </Markdown>
      </RenderLimit>
    </span>
  );
}

/**
 * Render text written for GitHub, such as a pull request description, the way
 * GitHub shows it. Comments are hidden, safe HTML is rendered, single line
 * breaks are kept, and file paths stay whole as code. The text comes from
 * anyone who can open a pull request, so tags and attributes outside
 * `GITHUB_SCHEMA` are removed. Images show as links and are never loaded.
 */
export function GitHubMarkdown({ content, className }: { content: string; className?: string }) {
  return (
    <div className={className ?? "px-6 py-5"}>
      {/* Text directly inside an HTML block has no paragraph to size it. */}
      <div className="text-[13px] text-text-base leading-relaxed break-words [font-variant-ligatures:none]">
        <RenderLimit key={content} source={content}>
          <Markdown
            remarkPlugins={GITHUB_REMARK_PLUGINS}
            rehypePlugins={GITHUB_REHYPE_PLUGINS}
            components={GITHUB_COMPONENTS}
          >
            {content}
          </Markdown>
        </RenderLimit>
      </div>
    </div>
  );
}

/**
 * Shows `source` as plain text when its markup is too deep or too large to render.
 * The parsers recurse, so thousands of open tags overflow the call stack.
 * Without this, one hostile description would take down the whole window.
 */
class RenderLimit extends React.Component<{ source: string; children: React.ReactNode }, { error: unknown }> {
  state: { error: unknown } = { error: null };

  static getDerivedStateFromError(error: unknown) {
    return { error };
  }

  render() {
    const { error } = this.state;
    // The limits and a parser's stack overflow are both a RangeError. Any other failure is a bug.
    if (error !== null && !(error instanceof RangeError)) throw error;
    if (error === null && !isCostlyMarkdown(this.props.source)) return this.props.children;
    // A span, since the text may sit inside a button.
    return <span className="block whitespace-pre-wrap">{this.props.source}</span>;
  }
}

/**
 * Draws one fenced block, given its language, its text, and the block
 * the preview would draw otherwise. Return `fallback` to keep that block.
 * It is called while rendering, so it should return an element and keep
 * any hooks inside that element's component.
 */
export type CodeBlockRenderer = (block: { lang: string; code: string }, fallback: React.ReactNode) => React.ReactNode;

/** The custom block renderer for the blocks of one preview. The components are shared, so it travels by context. */
const CodeBlockRendererContext = createContext<CodeBlockRenderer | null>(null);

/** The Run button's handler for the blocks of one preview. The components are shared, so it travels by context. */
const RunCommandContext = createContext<((command: string) => Promise<string | null>) | null>(null);

/** The pull request link handler for the links of one preview. The components are shared, so it travels by context. */
const OpenPullContext = createContext<((pull: PullRef) => void) | null>(null);

/** What the Run button says about a block with more than one line, which it does not run. */
export const MULTILINE_RUN_REFUSAL =
  "This block has more than one line, and Run starts one single-line command only. Copy it and run the lines yourself.";

/** True where only http and https links may work (see `LimitedMarkdown`). The components are shared, so it travels by context. */
const WebLinksOnlyContext = createContext(false);

/** True inside a rendered link, where an image must not add a second, nested link. */
const InsideLinkContext = createContext(false);

const REMARK_PLUGINS = [remarkGfm];

/** How long a text may be for each node `LimitedMarkdown` allows it. Written text has far fewer characters to a node. */
const CHARACTERS_PER_NODE = 20;

const LIMITED_REHYPE_PLUGINS = [rehypeSizeLimit, rehypeNestingLimit];

/** The markdown syntax `InlineMarkdown` leaves as text, by micromark construct name. */
const NON_INLINE_CONSTRUCTS = [
  "autolink",
  "blockQuote",
  "characterEscape",
  "characterReference",
  "codeIndented",
  "definition",
  "headingAtx",
  "htmlFlow",
  "htmlText",
  "labelEnd",
  "labelStartImage",
  "labelStartLink",
  "list",
  "setextUnderline",
  "thematicBreak",
];

/** `*` or `_` as part of a path or glob, such as `src/*` or `__init__.py`, where emphasis would drop characters. */
const PATH_MARKERS = /[\\/][*_]|[*_][\\/]|__\.\w/;

/** Turns off the `disabled` constructs for one parser. */
function remarkDisable(this: Processor, disabled: string[]) {
  const data = this.data();
  data.micromarkExtensions = [...(data.micromarkExtensions ?? []), { disable: { null: disabled } }];
}

const INLINE_REMARK_PLUGINS: Options["remarkPlugins"] = [[remarkDisable, NON_INLINE_CONSTRUCTS], remarkBreaks];
const INLINE_PATH_REMARK_PLUGINS: Options["remarkPlugins"] = [[remarkDisable, [...NON_INLINE_CONSTRUCTS, "attention"]], remarkBreaks];

const GITHUB_REMARK_PLUGINS = [remarkGfm, remarkTableLimit, remarkBreaks];

// The library's default schema follows GitHub's allow-list. `picture` and
// `source` only choose which image to load, and no image is loaded here.
const GITHUB_SCHEMA: typeof defaultSchema = {
  ...defaultSchema,
  tagNames: defaultSchema.tagNames?.filter((tag) => tag !== "picture" && tag !== "source"),
};

// Order matters: the sanitizer must see the parsed HTML, with its real tag names.
const GITHUB_REHYPE_PLUGINS: Options["rehypePlugins"] = [
  rehypeSizeLimit,
  rehypeShieldFormatting,
  rehypeRaw,
  rehypeUnshieldFormatting,
  [rehypeSanitize, GITHUB_SCHEMA],
  rehypeNestingLimit,
];

// Agents write placeholders such as `<path>` in prose, and skills carry tags
// such as `<example>`. Raw HTML is never rendered, so show it as the text it
// is. The default drops it, which would hide those words.
const REMARK_REHYPE_OPTIONS: Options["remarkRehypeOptions"] = {
  handlers: {
    html: (_state, node: Html): ElementContent => ({ type: "text", value: node.value }),
  },
};

/**
 * Keep a link target that is a file reference, such as `App.tsx:42` or
 * `C:\work\main.rs`. The default transform reads `App.tsx:` and `C:` as
 * unsafe URL schemes and blanks them. A file reference only ever renders as a
 * chip, never as a link, so keeping it opens nothing. Every other URL goes
 * through the default transform.
 */
function transformUrl(url: string): string {
  return parseFileLinkTarget(url, isKnownFileName) !== null ? url : defaultUrlTransform(url);
}

/** The plain text inside a hast node, for the contents of a code block. */
function textOf(node: ElementContent): string {
  if (node.type === "text") return node.value;
  if (node.type === "element") return node.children.map(textOf).join("");
  return "";
}

/** The language and text of the `<code>` element inside a fenced block. */
function fencedCode(pre: Element | undefined): { lang: string; code: string } {
  const code = pre?.children.find((c): c is Element => c.type === "element" && c.tagName === "code");
  const classes = code?.properties.className;
  const langClass = Array.isArray(classes)
    ? classes.find((c): c is string => typeof c === "string" && c.startsWith("language-"))
    : undefined;
  // The parser keeps the newline before the closing fence. Copy, Download and
  // the rendered block should not.
  const text = code ? code.children.map(textOf).join("").replace(/\n$/, "") : "";
  return { lang: langClass?.slice("language-".length) ?? "", code: text };
}

type PreProps = React.ComponentPropsWithoutRef<"pre"> & ExtraProps;

const PRE_CLASS =
  "mt-2 mb-4 bg-bg-input border border-border-strong/40 rounded-md px-4 py-3 font-mono text-[11px] text-text-base leading-relaxed overflow-x-auto whitespace-pre";

function PlainCodeBlock({ node }: PreProps) {
  const { lang, code } = fencedCode(node);
  return (
    <pre className={PRE_CLASS}>
      {lang && <span className="block text-[10px] text-text-muted mb-2 uppercase tracking-wider">{lang}</span>}
      <HighlightedCode code={code} lang={lang} />
    </pre>
  );
}

/**
 * A block in GitHub text. A fenced block holds one `<code>` of plain text. An
 * HTML `<pre>` can mix text, code, links and images, so it keeps its children.
 */
function GitHubPre(props: PreProps) {
  const only = props.node?.children.length === 1 ? props.node.children[0] : undefined;
  const fenced = only?.type === "element" && only.tagName === "code" && only.children.every((c) => c.type === "text");
  return fenced ? <PlainCodeBlock {...props} /> : <pre className={PRE_CLASS}>{props.children}</pre>;
}

function ActionCodeBlock({ node }: PreProps) {
  const { lang, code } = fencedCode(node);
  const render = useContext(CodeBlockRendererContext);
  const block = <CodeBlock lang={lang} code={code} />;
  return render === null ? block : render({ lang, code }, block);
}

/**
 * A link opens only with a scheme Automatic allows. A github.com pull request
 * link opens the Pull Requests page when the preview has a handler for it. A
 * link to a file shows as a file chip, named by the file rather than the link
 * text. Others show their label.
 */
function Link({ href, children }: React.ComponentPropsWithoutRef<"a"> & ExtraProps) {
  const openPull = useContext(OpenPullContext);
  const webLinksOnly = useContext(WebLinksOnlyContext);
  const pull = openPull !== null && href ? parsePullUrl(href) : null;
  if (openPull !== null && pull !== null) {
    const onClick = (event: React.MouseEvent<HTMLAnchorElement>) => {
      event.preventDefault();
      openPull(pull);
    };
    return (
      <a href={href} onClick={onClick} title="Open in Pull Requests" className="text-brand hover:underline">
        <InsideLinkContext.Provider value={true}>{children}</InsideLinkContext.Provider>
      </a>
    );
  }
  if (webLinksOnly) return href && isWebUrl(href) ? <ExternalLink href={href}>{children}</ExternalLink> : <span>{children}</span>;
  if (href && isOpenableExternalUrl(href)) return <ExternalLink href={href}>{children}</ExternalLink>;
  const fileRef = href ? parseFileLinkTarget(href, isKnownFileName) : null;
  if (fileRef !== null) return <FileRef fileRef={fileRef} />;
  return <span>{children}</span>;
}

/** A link that opens in the browser. The caller checks `href` with `isOpenableExternalUrl`. */
function ExternalLink({ href, children }: { href: string; children: React.ReactNode }) {
  return (
    <a href={href} onClick={handleExternalLinkClick(href)} className="text-brand hover:underline">
      <InsideLinkContext.Provider value={true}>{children}</InsideLinkContext.Provider>
    </a>
  );
}

/** A link in GitHub text. It keeps its own label, and a relative target, which the app cannot resolve, is plain text. So is a link inside a link. */
function GitHubLink({ href, children }: React.ComponentPropsWithoutRef<"a"> & ExtraProps) {
  const insideLink = useContext(InsideLinkContext);
  if (!insideLink && href && isOpenableExternalUrl(href)) return <ExternalLink href={href}>{children}</ExternalLink>;
  return <span>{children}</span>;
}

/**
 * An inline code span. One that holds only a file path, such as
 * `src/App.tsx:42`, shows as a file chip (see `parseCodeSpanFileRef`). Fenced blocks are drawn by `pre`,
 * which reads the code from the syntax tree, so they never reach here.
 */
function InlineCode({ children }: React.ComponentPropsWithoutRef<"code"> & ExtraProps) {
  const webLinksOnly = useContext(WebLinksOnlyContext);
  const fileRef = typeof children === "string" && !webLinksOnly ? parseCodeSpanFileRef(children, isKnownFileName, isExactFileName) : null;
  if (fileRef !== null) return <FileRef fileRef={fileRef} />;
  return <CodeSpan>{children}</CodeSpan>;
}

/** Inline code as written. */
function CodeSpan({ children }: React.ComponentPropsWithoutRef<"code"> & ExtraProps) {
  return <code className="px-1 py-0.5 rounded bg-bg-input text-text-muted font-mono text-[11px] ui2:bg-selected ui2:text-text-base">{children}</code>;
}

/**
 * Images show as a link to the image, never inline. Loading a remote image
 * would let any reply or catalogue entry make the app fetch a URL. Inside a
 * link, only the label shows, so the outer link keeps its target.
 */
function Image({ src, alt }: React.ComponentPropsWithoutRef<"img"> & ExtraProps) {
  const insideLink = useContext(InsideLinkContext);
  const canOpen = useContext(WebLinksOnlyContext) ? isWebUrl : isOpenableExternalUrl;
  const label = alt || src || "image";
  if (!insideLink && typeof src === "string" && canOpen(src)) {
    return <a href={src} onClick={handleExternalLinkClick(src)} className="text-brand hover:underline">{label}</a>;
  }
  return <span>{label}</span>;
}

const h3Class = "text-[13px] font-semibold text-text-base mt-4 mb-1.5";

const COMPONENTS: Components = {
  h1: ({ children }) => <h1 className="text-[18px] font-semibold text-text-base mt-5 mb-2">{children}</h1>,
  h2: ({ children }) => <h2 className="text-[14px] font-semibold text-text-base mt-5 mb-2 pb-1.5 border-b border-border-strong/40">{children}</h2>,
  h3: ({ children }) => <h3 className={h3Class}>{children}</h3>,
  h4: ({ children }) => <h4 className={h3Class}>{children}</h4>,
  h5: ({ children }) => <h5 className={h3Class}>{children}</h5>,
  h6: ({ children }) => <h6 className={h3Class}>{children}</h6>,
  p: ({ children }) => <p className="text-[13px] text-text-base leading-relaxed my-2">{children}</p>,
  // Native outside markers sit on the first line's baseline, and wrapped
  // lines hang under the text. A flex-row dot drifts high on the line.
  ul: ({ children }) => <ul className="my-2 space-y-1.5 pl-4 list-disc list-outside marker:text-text-muted">{children}</ul>,
  ol: ({ children, start }) => (
    <ol start={start} className="my-2 space-y-1.5 pl-6 list-decimal list-outside marker:text-text-muted marker:font-mono marker:text-[11px]">
      {children}
    </ol>
  ),
  li: ({ children }) => <li className="text-[13px] text-text-base leading-relaxed [&>p]:my-1">{children}</li>,
  blockquote: ({ children }) => (
    <blockquote className="my-3 pl-3 border-l-2 border-border-strong/50 [&_p]:text-text-muted [&_p]:my-1">{children}</blockquote>
  ),
  hr: () => <hr className="my-4 border-border-strong/40" />,
  table: ({ children }) => (
    <div className="my-4 overflow-x-auto">
      <table className="w-full text-[12px] border-collapse">{children}</table>
    </div>
  ),
  th: ({ children, style }) => (
    <th style={style} className="text-left px-3 py-2 text-text-base font-semibold border-b border-border-strong/30 bg-bg-input whitespace-nowrap">{children}</th>
  ),
  td: ({ children, style }) => (
    <td style={style} className="px-3 py-2 text-text-base border-b border-border-strong/20 align-top">{children}</td>
  ),
  strong: ({ children }) => <strong className="font-semibold text-text-base">{children}</strong>,
  em: ({ children }) => <em className="italic text-text-base">{children}</em>,
  code: InlineCode,
  pre: PlainCodeBlock,
  a: Link,
  img: Image,
};

const INLINE_COMPONENTS: Components = {
  p: ({ children }) => <span className="block">{children}</span>,
  strong: ({ children }) => <strong className="font-semibold">{children}</strong>,
  em: ({ children }) => <em className="italic">{children}</em>,
  code: ({ children }) => <code className="font-mono text-[11px]">{children}</code>,
  pre: ({ children }) => <span className="block whitespace-pre-wrap">{children}</span>,
};

const COMPONENTS_WITH_ACTIONS: Components = { ...COMPONENTS, pre: ActionCodeBlock };

const GITHUB_COMPONENTS: Components = {
  ...COMPONENTS,
  a: GitHubLink,
  code: CodeSpan,
  pre: GitHubPre,
  details: ({ children, open }) => <details open={open} className="my-2">{children}</details>,
  summary: ({ children }) => <summary className="cursor-pointer">{children}</summary>,
  kbd: ({ children }) => (
    <kbd className="px-1 py-0.5 rounded border border-border-strong/40 bg-bg-input font-mono text-[11px]">{children}</kbd>
  ),
};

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
  const runCommand = useContext(RunCommandContext);
  const block = runCommand !== null ? runnableBlockCommand(lang, code) : null;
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
          {runCommand !== null && block !== null && block.kind !== "empty" && (
            <button
              type="button"
              onClick={() => {
                if (block.kind !== "line") {
                  show({ kind: "error", message: MULTILINE_RUN_REFUSAL });
                  return;
                }
                void runCommand(block.command).then((refusal) => {
                  // A later success clears an earlier refusal.
                  show(refusal === null ? { kind: "idle" } : { kind: "error", message: refusal });
                });
              }}
              className={buttonClass}
              title={
                block.kind === "line"
                  ? "Show this command in the terminal panel. It runs in a new tab only after you press Run there."
                  : MULTILINE_RUN_REFUSAL
              }
            >
              <Play size={12} />
              Run
            </button>
          )}
          <button type="button" onClick={() => void copy()} className={buttonClass}>
            {copied ? <Check size={12} className="text-success ui2:text-success-text" /> : <Copy size={12} />}
            {copied ? "Copied" : "Copy"}
          </button>
          <button type="button" onClick={() => void download()} className={buttonClass}>
            {saved ? <Check size={12} className="text-success ui2:text-success-text" /> : <Download size={12} />}
            {saved ? "Saved" : "Download"}
          </button>
        </div>
      </div>
      {state.kind === "error" && <p className="px-4 pt-1 text-[11px] text-danger break-words ui2:text-danger-text">{state.message}</p>}
      <pre className="px-4 pt-2 pb-3 font-mono text-[11px] text-text-base leading-relaxed overflow-x-auto whitespace-pre">
        <HighlightedCode code={code} lang={lang} />
      </pre>
    </div>
  );
}
