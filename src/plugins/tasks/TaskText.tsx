import { LimitedMarkdown } from "../../components/MarkdownPreview";

/**
 * Text from the tracker, which anyone there may have written. HTML in it
 * shows as text, images show as links and are never loaded, and only http
 * and https links open.
 */
export function TaskText({ text }: { text: string }) {
  return <LimitedMarkdown content={text} className="break-words" webLinksOnly />;
}
