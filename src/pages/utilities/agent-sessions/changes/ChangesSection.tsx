import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ChevronDown, ChevronRight, Loader2, RefreshCw } from "lucide-react";
import {
  baseLine,
  BEFORE_SESSION_TITLE,
  groupFiles,
  KIND_LABEL,
  KIND_LETTER,
  parseFileDiff,
  parseSessionChanges,
  splitPath,
  type ChangedFile,
  type ChangeKind,
  type DiffLine,
  type FileDiff,
  type SessionChanges,
} from "./changes";

type Loaded<T> = { status: "loading" } | { status: "loaded"; value: T } | { status: "failed"; error: string };

const KIND_CLASS: Record<ChangeKind, string> = {
  added: "text-success",
  untracked: "text-success",
  modified: "text-warning",
  typeChanged: "text-warning",
  deleted: "text-danger",
  conflicted: "text-danger",
};

const LINE_CLASS: Record<DiffLine["kind"], string> = {
  context: "text-text-muted",
  added: "bg-success/10 text-text-base",
  removed: "bg-danger/10 text-text-base",
};

const LINE_SIGN: Record<DiffLine["kind"], string> = { context: " ", added: "+", removed: "-" };

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * The files a session changed, with added and removed line counts, and the
 * diff of one file at a time. Read-only. It reads again when a turn ends,
 * and on Refresh. The heading comes from the panel that shows it, so this
 * renders only the body.
 */
export default function ChangesSection({ sessionId, turnActive }: { sessionId: string; turnActive: boolean }) {
  const [changes, setChanges] = useState<Loaded<SessionChanges>>({ status: "loading" });
  const [refreshing, setRefreshing] = useState(false);
  const [open, setOpen] = useState<string | null>(null);
  // Only the newest read may set the state, so a slow read cannot
  // overwrite a newer one.
  const latest = useRef(0);

  const load = useCallback(() => {
    const request = ++latest.current;
    setRefreshing(true);
    invoke<unknown>("agent_session_changes", { sessionId })
      .then((reply) => {
        if (request !== latest.current) return;
        const parsed = parseSessionChanges(reply);
        setChanges({ status: "loaded", value: parsed });
        setOpen((current) => (current && parsed.files.some((f) => f.path === current) ? current : null));
      })
      .catch((error: unknown) => {
        if (request === latest.current) setChanges({ status: "failed", error: errorText(error) });
      })
      .finally(() => {
        if (request === latest.current) setRefreshing(false);
      });
  }, [sessionId]);

  useEffect(() => {
    setChanges({ status: "loading" });
    setOpen(null);
    load();
  }, [load]);

  // The agent changes files during a turn.
  const wasActive = useRef(turnActive);
  useEffect(() => {
    if (wasActive.current && !turnActive) load();
    wasActive.current = turnActive;
  }, [turnActive, load]);

  const loaded = changes.status === "loaded" ? changes.value : null;

  return (
    <div className="text-[12px]">
      <div className="flex items-center gap-1.5 px-1.5 mb-1.5 text-[11px] text-text-muted">
        {loaded?.available && loaded.files.length > 0 && (
          <span className="font-mono tabular-nums">
            <span className="text-success">+{loaded.insertions}</span>{" "}
            <span className="text-danger">−{loaded.deletions}</span>
          </span>
        )}
        <button
          type="button"
          onClick={load}
          disabled={refreshing}
          aria-label="Refresh changes"
          title="Read the changes again"
          className="ml-auto p-0.5 rounded hover:bg-surface-hover hover:text-text-base disabled:opacity-50"
        >
          <RefreshCw size={11} className={refreshing ? "animate-spin" : undefined} aria-hidden="true" />
        </button>
      </div>
      {changes.status === "loading" && <p className="px-1.5 text-text-muted">Reading the changes</p>}
      {changes.status === "failed" && <p className="px-1.5 text-danger">Could not read the changes: {changes.error}</p>}
      {loaded && !loaded.available && (
        <p className="px-1.5 text-text-muted">This folder is not a git repository, or git is not installed.</p>
      )}
      {loaded?.available && (
        <>
          <p className="px-1.5 mb-1.5 text-[11px] text-text-muted">{baseLine(loaded)}</p>
          {loaded.files.length === 0 ? (
            <p className="px-1.5 text-text-muted">No files changed.</p>
          ) : (
            groupFiles(loaded).map((group) => (
              <section key={group.heading} aria-label={group.heading} className="mt-2 first:mt-0">
                <h3 className="px-1.5 mb-0.5 text-[11px] font-normal text-text-muted">{group.heading}</h3>
                <ul className="space-y-px">
                  {group.files.map((file) => (
                    <li key={file.path}>
                      <FileRow
                        file={file}
                        open={open === file.path}
                        onToggle={() => setOpen(open === file.path ? null : file.path)}
                      />
                      {open === file.path && <FileDiffView sessionId={sessionId} file={file} />}
                    </li>
                  ))}
                </ul>
              </section>
            ))
          )}
          {loaded.truncated && (
            <p className="px-1.5 mt-1.5 text-[11px] text-text-muted">
              Showing the first {loaded.files.length} files. The session changed more.
            </p>
          )}
        </>
      )}
    </div>
  );
}

function FileRow({ file, open, onToggle }: { file: ChangedFile; open: boolean; onToggle: () => void }) {
  const { folder, name } = splitPath(file.path);
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <button
      type="button"
      onClick={onToggle}
      aria-expanded={open}
      title={`${KIND_LABEL[file.kind]}: ${file.path}`}
      className="w-full flex items-center gap-1.5 px-1.5 py-1 rounded-md text-left hover:bg-surface-hover"
    >
      <Chevron size={11} className="shrink-0 text-text-muted" aria-hidden="true" />
      <span className={`w-3 shrink-0 font-mono text-[11px] font-semibold ${KIND_CLASS[file.kind]}`} aria-label={KIND_LABEL[file.kind]}>
        {KIND_LETTER[file.kind]}
      </span>
      {/* The folder truncates first, so the file name stays readable. */}
      <span className="flex-1 min-w-0 flex items-baseline font-mono text-[11px]">
        {folder && <span className="min-w-0 truncate text-text-muted">{folder}</span>}
        <span className={`shrink-0 max-w-full truncate ${file.beforeSession ? "text-text-muted" : "text-text-base"}`}>
          {name}
        </span>
      </span>
      {file.beforeSession && (
        <span
          title={BEFORE_SESSION_TITLE}
          className="shrink-0 px-1 rounded border border-border-strong/40 text-[10px] leading-[14px] text-text-muted"
        >
          before session
        </span>
      )}
      <span className="shrink-0 font-mono text-[11px] tabular-nums">
        {file.insertions === null ? (
          <span className="text-text-muted">bin</span>
        ) : (
          <>
            <span className="text-success">+{file.insertions}</span>{" "}
            <span className="text-danger">−{file.deletions ?? 0}</span>
          </>
        )}
      </span>
    </button>
  );
}

/** The diff of one file, read when it opens. */
function FileDiffView({ sessionId, file }: { sessionId: string; file: ChangedFile }) {
  const [diff, setDiff] = useState<Loaded<FileDiff>>({ status: "loading" });
  const { path, insertions, deletions } = file;

  // Read again when the file's counts change, so an open diff follows the session.
  useEffect(() => {
    let current = true;
    setDiff({ status: "loading" });
    invoke<unknown>("agent_session_file_diff", { sessionId, path })
      .then((reply) => {
        if (current) setDiff({ status: "loaded", value: parseFileDiff(reply) });
      })
      .catch((error: unknown) => {
        if (current) setDiff({ status: "failed", error: errorText(error) });
      });
    return () => {
      current = false;
    };
  }, [sessionId, path, insertions, deletions]);

  if (diff.status === "loading") {
    return (
      <p className="flex items-center gap-1.5 px-1.5 py-1 text-[11px] text-text-muted">
        <Loader2 size={11} className="animate-spin" aria-hidden="true" />
        Reading the diff
      </p>
    );
  }
  if (diff.status === "failed") return <p className="px-1.5 py-1 text-[11px] text-danger">Could not read the diff: {diff.error}</p>;

  const body = diff.value.body;
  if (body.type !== "text") {
    const message = {
      binary: "This is a binary file, so no diff is shown.",
      tooLarge: "This file changed too much to show here.",
      empty: "No line changes. Only the file's mode or type changed.",
    }[body.type];
    return <p className="px-1.5 py-1 text-[11px] text-text-muted">{message}</p>;
  }

  return (
    <div
      role="region"
      aria-label={`Diff of ${path}`}
      className="my-1 max-h-[60vh] overflow-auto custom-scrollbar rounded-md border border-border-strong/40 bg-bg-base font-mono text-[11px] leading-[16px] select-text"
    >
      <table className="min-w-full border-collapse">
        <tbody>
          {body.hunks.map((hunk, h) => (
            <HunkRows key={h} header={hunk.header} lines={hunk.lines} />
          ))}
        </tbody>
      </table>
    </div>
  );
}

function HunkRows({ header, lines }: { header: string; lines: DiffLine[] }) {
  return (
    <>
      <tr>
        <td colSpan={2} className="px-2 py-0.5 text-text-muted bg-bg-sidebar whitespace-pre">
          {header}
        </td>
      </tr>
      {lines.map((line, i) => (
        <tr key={i} className={LINE_CLASS[line.kind]}>
          <td className="w-px pl-2 pr-1.5 text-right text-text-muted/70 tabular-nums select-none align-top">
            {line.kind === "removed" ? line.oldLine : line.newLine}
          </td>
          <td className="pr-2 whitespace-pre">
            <span className="select-none">{LINE_SIGN[line.kind]}</span>
            {line.text}
          </td>
        </tr>
      ))}
    </>
  );
}
