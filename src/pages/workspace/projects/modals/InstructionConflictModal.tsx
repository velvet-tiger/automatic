import { uiText } from "../../../../lib/i18n";
import type { InstructionFileConflict } from "../types";
import { ContentConflictModal } from "./ContentConflictModal";

interface InstructionConflictModalProps {
  conflict: InstructionFileConflict;
  projectKey: string;
  onAdopt: (adoptedContent: string) => void;
  onOverwrite: () => void;
  onClose: () => void;
}

export function InstructionConflictModal({
  conflict,
  projectKey: _projectKey,
  onAdopt,
  onOverwrite,
  onClose,
}: InstructionConflictModalProps) {
  return (
    <ContentConflictModal
      kindLabel={uiText("Instruction File Conflict")}
      subject={conflict.filename}
      diskContent={conflict.disk_content}
      automaticContent={conflict.automatic_content}
      onAdopt={onAdopt}
      onOverwrite={onOverwrite}
      onClose={onClose}
      overwriteDescriptionEmpty="Discard external changes. Only configured rules will remain."
      overwriteDescription="Replace the on-disk file with Automatic's editor content."
    />
  );
}
