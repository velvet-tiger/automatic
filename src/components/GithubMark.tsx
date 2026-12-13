/**
 * Props of GithubMark. They match the lucide-react icon props that the app's
 * screens pass, so the mark can stand in for lucide's old `Github` icon.
 */
export interface GithubMarkProps {
  /** Width and height of the icon. A number is in pixels. Defaults to 24. */
  size?: number | string;
  /** Extra classes for the `<svg>` element. */
  className?: string;
  /**
   * Accepted so call sites written for a lucide icon still type-check. The
   * mark is a filled shape with no stroke, so the value is not used.
   */
  strokeWidth?: number | string;
}

// The GitHub mark (Invertocat), from GitHub's Primer Octicons
// (icons/mark-github-24.svg, commit ea8e6bb, 2026-03-18). It is a GitHub, Inc.
// trademark and is not covered by the Octicons MIT licence. See "GitHub mark"
// in THIRD_PARTY_NOTICES.md before changing the shape or its colour.
const GITHUB_MARK_PATH =
  "M10.226 17.284c-2.965-.36-5.054-2.493-5.054-5.256 0-1.123.404-2.336 1.078-3.144-.292-.741-.247-2.314.09-2.965.898-.112 2.111.36 2.83 1.01.853-.269 1.752-.404 2.853-.404 1.1 0 1.999.135 2.807.382.696-.629 1.932-1.1 2.83-.988.315.606.36 2.179.067 2.942.72.854 1.101 2 1.101 3.167 0 2.763-2.089 4.852-5.098 5.234.763.494 1.28 1.572 1.28 2.807v2.336c0 .674.561 1.056 1.235.786 4.066-1.55 7.255-5.615 7.255-10.646C23.5 6.188 18.334 1 11.978 1 5.62 1 .5 6.188.5 12.545c0 4.986 3.167 9.12 7.435 10.669.606.225 1.19-.18 1.19-.786V20.63a2.9 2.9 0 0 1-1.078.224c-1.483 0-2.359-.808-2.987-2.313-.247-.607-.517-.966-1.034-1.033-.27-.023-.359-.135-.359-.27 0-.27.45-.471.898-.471.652 0 1.213.404 1.797 1.235.45.651.921.943 1.483.943.561 0 .92-.202 1.437-.719.382-.381.674-.718.944-.943";

// The Octicons mark fills its 24-unit box edge to edge. Lucide icons keep
// about two units of padding on each side, so the view box is widened by a
// fifth around the centre. The mark then has the same visual size as the
// lucide `Github` icon it replaces at the same `size`.
const VIEW_BOX = "-1.8 -1.8 27.6 27.6";

/**
 * The official GitHub mark as an inline SVG, drawn in the current text colour.
 * It replaces lucide-react's `Github` icon, which lucide removed in 1.0 with
 * its other brand icons. Like a lucide icon without an accessible label, it is
 * hidden from screen readers, so the text beside it names the link.
 */
export function GithubMark({ size = 24, className }: GithubMarkProps) {
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={size}
      height={size}
      viewBox={VIEW_BOX}
      fill="currentColor"
      className={className}
      aria-hidden="true"
      focusable="false"
    >
      <path d={GITHUB_MARK_PATH} />
    </svg>
  );
}
