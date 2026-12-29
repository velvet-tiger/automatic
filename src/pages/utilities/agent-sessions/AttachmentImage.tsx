import { useEffect, useState } from "react";
import { FileText } from "lucide-react";
import { attachmentPreview } from "../../../lib/agentSessions";

/** The image types the backend can preview. Other files are never read for one. */
const IMAGE_NAME = /\.(png|jpe?g|gif|webp)$/i;

/**
 * A preview of the attached image at `path`, or a file icon when the file is
 * not an image or cannot be read. Give it `key={path}` where the path can change.
 */
export default function AttachmentImage({ name, path, className }: { name: string; path: string; className: string }) {
  const [url, setUrl] = useState<string | null>(null);

  useEffect(() => {
    if (!IMAGE_NAME.test(name)) return;
    let current = true;
    attachmentPreview(path).then(
      (preview) => {
        if (current) setUrl(preview);
      },
      // The file may be gone. The icon and name still show what was attached.
      (e: unknown) => console.warn("[agent-sessions] could not preview an attached file", e),
    );
    return () => {
      current = false;
    };
  }, [name, path]);

  return url ? (
    <img src={url} alt={`Preview of ${name}`} className={className} />
  ) : (
    <FileText size={12} className="shrink-0 text-text-muted" />
  );
}
