import graphLogo from "../../logos/graph_5.svg";
import { useUi2 } from "../lib/ui2";

/**
 * Automatic's logo. The file is white, so UI 2.0 uses it as a mask filled
 * with the text colour, and it shows on light themes too. The old look draws
 * the file as it is.
 */
export function AutomaticLogo({ size, className = "" }: { size: number; className?: string }) {
  if (useUi2()) {
    return (
      <span
        role="img"
        aria-label="Automatic"
        className="block shrink-0 bg-text-base"
        style={{ width: size, height: size, mask: `url("${graphLogo}") center / contain no-repeat` }}
      />
    );
  }
  return <img src={graphLogo} alt="Automatic" width={size} height={size} className={className} />;
}
