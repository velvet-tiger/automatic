import type { DiffBody, DiffLine } from "./changes";

const LINE_CLASS: Record<DiffLine["kind"], string> = {
  context: "text-text-muted",
  added: "bg-success/10 text-text-base",
  removed: "bg-danger/10 text-text-base",
};

const LINE_SIGN: Record<DiffLine["kind"], string> = { context: " ", added: "+", removed: "-" };

const BODY_MESSAGE: Record<Exclude<DiffBody["type"], "text">, string> = {
  binary: "This is a binary file, so no diff is shown.",
  tooLarge: "This file changed too much to show here.",
  empty: "No line changes. Only the file's mode or type changed.",
};

/**
 * One file's diff: its hunks as numbered lines, or a line saying why none
 * show. Shared by the session Changes view and the Git area. `className`
 * sets the box's size, such as a maximum height.
 */
export default function DiffBodyView({ path, body, className = "my-1 max-h-[60vh]" }: { path: string; body: DiffBody; className?: string }) {
  if (body.type !== "text") return <p className="px-1.5 py-1 text-[11px] text-text-muted">{BODY_MESSAGE[body.type]}</p>;
  return (
    <div
      role="region"
      aria-label={`Diff of ${path}`}
      className={`${className} overflow-auto custom-scrollbar rounded-md border border-border-strong/40 bg-bg-base font-mono text-[11px] leading-[16px] select-text`}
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
