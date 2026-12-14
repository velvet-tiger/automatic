import { lineLabel, type FileReference } from "../lib/fileRefs";
import { FileTypeIcon } from "./FileTypeIcon";

/**
 * A file chip: the file-type icon, the file name in the link colour, then
 * ` · L42` when the reference has a line. Hovering shows the full path and
 * line. It only shows the reference; clicking does nothing.
 */
export function FileRef({ fileRef }: { fileRef: FileReference }) {
  const lines = lineLabel(fileRef);
  const title = fileRef.line === undefined
    ? fileRef.path
    : `${fileRef.path}:${fileRef.endLine === undefined ? fileRef.line : `${fileRef.line}-${fileRef.endLine}`}`;
  return (
    <span title={title} className="whitespace-nowrap text-brand">
      <FileTypeIcon fileName={fileRef.name} />
      <span className="ml-1">{lines === null ? fileRef.name : `${fileRef.name} · ${lines}`}</span>
    </span>
  );
}
