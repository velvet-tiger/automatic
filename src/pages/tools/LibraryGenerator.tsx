import { Sparkles } from "lucide-react";
import LibraryGeneratorPanel from "../../components/LibraryGeneratorPanel";
import {
  UI2_QUIET,
  UI2_TITLE_ICON,
  UI2_TOOL_PAGE,
  UI2_TOOL_SCROLL,
  UI2_TOOL_TITLE,
} from "../../lib/ui2Classes";

export default function LibraryGenerator() {
  return (
    <div className={`flex-1 h-full overflow-y-auto p-8 custom-scrollbar bg-bg-base ${UI2_TOOL_SCROLL}`}>
      <div className={`max-w-3xl mx-auto space-y-8 ${UI2_TOOL_PAGE} ui2:space-y-6`}>
        <div className="flex items-start gap-4">
          <div className={`p-3 rounded-xl bg-brand/10 border border-brand/20 shrink-0 ${UI2_TITLE_ICON}`}>
            <Sparkles size={20} className="text-brand" />
          </div>
          <div>
            <h1 className={`text-2xl font-semibold text-text-base mb-2 ${UI2_TOOL_TITLE}`}>Library Generator</h1>
            <p className={`text-text-muted text-[13px] leading-relaxed max-w-2xl ${UI2_QUIET}`}>
              Generate a new skill, command, rule, or sub-agent from a short description.
              Review the result, request changes, and save it to your library when ready.
            </p>
          </div>
        </div>

        <LibraryGeneratorPanel />
      </div>
    </div>
  );
}
