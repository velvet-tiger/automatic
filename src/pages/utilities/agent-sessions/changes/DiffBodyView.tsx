import { uiText } from "../../../../lib/i18n";
import type { DiffBody, DiffLine, Hunk } from "./changes";
import { changedLines, DIFF_LAYOUTS, setDiffLayout, splitRows, useDiffLayout, type DiffLayout } from "./diffLayout";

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

const numberCell = "w-px px-1.5 text-right text-text-muted/70 tabular-nums select-none align-top";
const headerCell = "px-2 py-0.5 text-text-muted bg-bg-sidebar whitespace-pre";

/**
 * One file's diff: its hunks in the chosen layout (unified, side by side or
 * changes only), with a switch above them, or a line saying why none show.
 * Shared by the session Changes view, the Git area and pull requests.
 * `className` sets the outer box's size, such as a maximum height. The
 * layout is one choice for every diff, stored per machine.
 */
export default function DiffBodyView({ path, body, className = "my-1 max-h-[60vh]" }: { path: string; body: DiffBody; className?: string }) {
  const layout = useDiffLayout();
  if (body.type !== "text") return <p className="px-1.5 py-1 text-[11px] text-text-muted">{BODY_MESSAGE[body.type]}</p>;
  return (
    <div className={`${className} flex flex-col gap-1`}>
      <LayoutSwitch layout={layout} />
      <div
        role="region"
        aria-label={uiText("Diff of {0}", path)}
        className="flex-1 min-h-0 overflow-auto custom-scrollbar rounded-md border border-border-strong/40 bg-bg-base font-mono text-[11px] leading-[16px] select-text"
      >
        <table className="min-w-full border-collapse">
          <tbody>
            {body.hunks.map((hunk, h) =>
              layout === "split" ? <SplitHunkRows key={h} hunk={hunk} /> : <UnifiedHunkRows key={h} hunk={hunk} changesOnly={layout === "changes"} />,
            )}
          </tbody>
        </table>
      </div>
    </div>
  );
}

function LayoutSwitch({ layout }: { layout: DiffLayout }) {
  return (
    <div role="group" aria-label={uiText("Diff layout")} className="self-end flex shrink-0 rounded-md border border-border-strong/40 overflow-hidden text-[11px]">
      {DIFF_LAYOUTS.map((option) => (
        <button
          key={option.value}
          type="button"
          title={option.title}
          aria-pressed={layout === option.value}
          onClick={() => setDiffLayout(option.value)}
          className={`px-2 py-0.5 ${
            layout === option.value ? "bg-surface-hover text-text-base" : "text-text-muted hover:bg-surface-hover hover:text-text-base"
          }`}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}

function UnifiedHunkRows({ hunk, changesOnly }: { hunk: Hunk; changesOnly: boolean }) {
  const lines = changesOnly ? changedLines(hunk.lines) : hunk.lines;
  return (
    <>
      <tr>
        <td colSpan={3} className={headerCell}>
          {hunk.header}
        </td>
      </tr>
      {lines.map((line, i) => (
        <tr key={i} className={LINE_CLASS[line.kind]}>
          <td className={`${numberCell} pl-2`}>{line.oldLine}</td>
          <td className={numberCell}>{line.newLine}</td>
          <td className="pr-2 whitespace-pre">
            <span className="select-none">{LINE_SIGN[line.kind]}</span>
            {line.text}
          </td>
        </tr>
      ))}
    </>
  );
}

function SplitHunkRows({ hunk }: { hunk: Hunk }) {
  return (
    <>
      <tr>
        <td colSpan={4} className={headerCell}>
          {hunk.header}
        </td>
      </tr>
      {splitRows(hunk.lines).map((row, i) => (
        <tr key={i}>
          <SplitSide line={row.left} number={row.left?.oldLine ?? null} />
          <SplitSide line={row.right} number={row.right?.newLine ?? null} divider />
        </tr>
      ))}
    </>
  );
}

/** One half of a side-by-side row. A null line is filler beside the other side's extra lines. */
function SplitSide({ line, number, divider = false }: { line: DiffLine | null; number: number | null; divider?: boolean }) {
  const tone = line ? LINE_CLASS[line.kind] : "bg-bg-sidebar/60";
  const edge = divider ? "border-l border-border-strong/40" : "";
  return (
    <>
      <td className={`${numberCell} pl-2 ${tone} ${edge}`}>{number}</td>
      <td className={`w-1/2 pr-2 whitespace-pre ${tone}`}>
        {line && (
          <>
            <span className="select-none">{LINE_SIGN[line.kind]}</span>
            {line.text}
          </>
        )}
      </td>
    </>
  );
}
