import { memo } from "react";
import { LimitedMarkdown } from "../../components/MarkdownPreview";

/** The nodes a task's description may fill, and the nodes all its comments may fill together. */
const MAX_NODES = 25_000;

/**
 * Text from the tracker, which anyone there may have written. HTML in it
 * shows as text, images show as links and are never loaded, and only http
 * and https links open. Text over its size limit shows as written.
 *
 * It renders again only when the text changes, because Tasks renders on every
 * read, age update and letter typed in the search.
 *
 * @param sharedBy How many texts share the limit, so that many comments
 *   cannot together freeze the window.
 */
export const TaskText = memo(function TaskText({ text, sharedBy = 1 }: { text: string; sharedBy?: number }) {
  return <LimitedMarkdown content={text} className="break-words" webLinksOnly maxNodes={Math.floor(MAX_NODES / sharedBy)} />;
});
