/**
 * UI 2.0 classes shared by the Library, Discover, Tools and Settings pages. Add
 * one after an element's own classes. Each does nothing until UI 2.0 is on.
 */

/** The bar at the top of a page: no band of its own, only space. */
export const UI2_TOOLBAR = "ui2:border-b-0 ui2:bg-transparent";
export const UI2_TOOLBAR_ROW = "ui2:px-5 ui2:py-3.5";
export const UI2_PAGE_TITLE = "ui2:text-[19px] ui2:font-semibold ui2:normal-case ui2:tracking-tight ui2:text-text-base";

export const UI2_SEARCH = "ui2:h-[30px] ui2:rounded-lg ui2:border-line ui2:bg-transparent ui2:hover:border-border-strong";
export const UI2_BUTTON = "ui2:h-[30px] ui2:rounded-lg ui2:border-line ui2:bg-transparent ui2:hover:bg-hovered";
export const UI2_PRIMARY_BUTTON = "ui2:h-[30px] ui2:rounded-lg";

/** A row of plain filter tabs, and its tabs. */
export const UI2_TABS = "ui2:gap-0.5 ui2:border-transparent ui2:bg-transparent ui2:p-0";
export const UI2_TAB = "ui2:rounded-md ui2:text-[12px]";
export const UI2_TAB_ON = "ui2:bg-selected ui2:text-text-base";
export const UI2_TAB_OFF = "ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base";

/** A table row, open in the drawer or not. */
export const UI2_ROW = "ui2:border-line";
export const UI2_ROW_ON = "ui2:bg-selected";
export const UI2_ROW_OFF = "ui2:hover:bg-hovered";
/** The box around a row's generic icon. The icon turns grey, because only brand icons tell rows apart. */
export const UI2_ROW_ICON = "ui2:h-6 ui2:w-6 ui2:bg-transparent ui2:[&>svg]:text-text-subtle";

/** Secondary text in a row or card. */
export const UI2_QUIET = "ui2:text-text-subtle";
/** Turns a coloured pill into plain text. Never use it on a warning or a security badge. */
export const UI2_PLAIN_PILL =
  "ui2:rounded-none ui2:border-transparent ui2:bg-transparent ui2:px-0 ui2:text-[11px] ui2:font-normal ui2:text-text-subtle";
/** The "New" mark of a recently added item, as plain text. The brand colour is too pale to read at this size in some themes. */
export const UI2_NEW_MARK = "ui2:bg-transparent ui2:px-0 ui2:text-[11px] ui2:font-medium ui2:normal-case ui2:tracking-normal ui2:text-text-muted";

// ── Drawers, item pages, tool pages and settings ────────────────────────────

/** A drawer's title row. Its height matches the close button in AssetDrawer. */
export const UI2_DRAWER_HEADER = "ui2:h-14 ui2:pl-6 ui2:pr-14 ui2:gap-4 ui2:border-line ui2:bg-transparent";
export const UI2_DRAWER_TITLE = "ui2:text-[17px] ui2:font-semibold ui2:tracking-tight";

/** A section or field label, in sentence case instead of small capitals. */
export const UI2_HEADING = "ui2:text-[12.5px] ui2:font-medium ui2:normal-case ui2:tracking-normal ui2:text-text-base";
/** The line under a page title. */
export const UI2_PAGE_INTRO = "ui2:text-[13px] ui2:text-text-subtle";

/** A panel that keeps its outline, as a hairline with no fill. */
export const UI2_BOX = "ui2:rounded-[10px] ui2:border-line ui2:bg-transparent";
/** A panel that needs no outline. Its heading and the space around it are enough. */
export const UI2_BARE = "ui2:rounded-none ui2:border-0 ui2:bg-transparent ui2:p-0";

/** A boxed row drawn as one line of a list, with a hairline under all but the last. The row needs a base `border`. */
export const UI2_LIST_ROW =
  "ui2:rounded-none ui2:border-x-0 ui2:border-t-0 ui2:border-line ui2:bg-transparent ui2:px-0 ui2:last:border-b-0";

/** A text field. Leave it off a field that is showing an error, or the red outline is lost. */
export const UI2_FIELD = "ui2:rounded-lg ui2:border-line ui2:bg-transparent";

/** A secondary action drawn as text until it is hovered. */
export const UI2_QUIET_BUTTON =
  "ui2:h-[30px] ui2:rounded-lg ui2:border-transparent ui2:bg-transparent ui2:hover:bg-hovered";
/** A bordered action inside a row, where a full-height button would stretch the row. */
export const UI2_ROW_BUTTON = "ui2:rounded-md ui2:border-line ui2:bg-transparent ui2:hover:bg-hovered";

/** A link. It is underlined, because small brand-coloured text is too pale in some themes. */
export const UI2_LINK =
  "ui2:text-text-base ui2:underline ui2:decoration-text-subtle ui2:underline-offset-2 ui2:hover:text-text-base ui2:hover:decoration-text-base";
/** An action drawn as text, such as "Add from Library". */
export const UI2_TEXT_ACTION = "ui2:text-text-muted ui2:hover:text-text-base";

/** A pill that reports success, as plain words. */
export const UI2_SUCCESS_PILL =
  "ui2:rounded-none ui2:border-transparent ui2:bg-transparent ui2:px-0 ui2:text-[11px] ui2:font-normal ui2:text-success-text";

/** The same for shared pieces that also show outside UI 2.0 screens. */
export const UI2_PANEL_HEADING =
  "ui2-panel:text-[12.5px] ui2-panel:font-medium ui2-panel:normal-case ui2-panel:tracking-normal ui2-panel:text-text-base";
export const UI2_PANEL_BOX = "ui2-panel:rounded-lg ui2-panel:border-line ui2-panel:bg-transparent";
export const UI2_PANEL_FIELD = "ui2-panel:rounded-lg ui2-panel:border-line ui2-panel:bg-transparent";
export const UI2_PANEL_TEXT_ACTION = "ui2-panel:text-text-muted ui2-panel:hover:text-text-base";
export const UI2_PANEL_COUNT =
  "ui2-panel:border-transparent ui2-panel:bg-transparent ui2-panel:px-0 ui2-panel:text-[11px] ui2-panel:text-text-subtle";

/** A tool page: its width, its margins, and the title block at its top. */
export const UI2_TOOL_PAGE = "ui2:mx-auto ui2:w-full ui2:max-w-[800px]";
/** The same column for a page whose sections carry their own 20px side padding. */
export const UI2_TOOL_PAGE_PADDED = "ui2:mx-auto ui2:w-full ui2:max-w-[840px] ui2:px-5";
export const UI2_TOOL_SCROLL = "ui2:px-5 ui2:py-7";
export const UI2_TOOL_TITLE = "ui2:mb-1 ui2:text-[19px] ui2:tracking-tight";
/** The coloured tile beside a page title. UI 2.0 leaves it out. */
export const UI2_TITLE_ICON = "ui2:hidden";

/** One part of a settings page, with a hairline above it. */
export const UI2_SETTING_SECTION = "ui2:mt-0 ui2:mb-0 ui2:border-t ui2:border-line ui2:py-5";
export const UI2_SETTING_HEADING = "ui2:mb-1 ui2:text-[13px]";
export const UI2_SETTING_TEXT = "ui2:mb-3 ui2:text-[12.5px] ui2:text-text-subtle";
/** Puts a section's one button on its right. Give the button UI2_SETTING_SIDE_BUTTON, and anything else UI2_SETTING_WIDE. */
export const UI2_SETTING_SPLIT = "ui2:grid ui2:grid-cols-[minmax(0,1fr)_auto] ui2:items-start ui2:gap-x-8";
export const UI2_SETTING_SIDE_BUTTON = "ui2:col-start-2 ui2:row-start-1 ui2:row-span-2 ui2:self-center";
export const UI2_SETTING_WIDE = "ui2:col-span-2";
/** A setting that is one row with a switch or checkbox. It takes a background only while it is hovered. */
export const UI2_SETTING_ROW =
  "ui2:-mx-3 ui2:w-[calc(100%+1.5rem)] ui2:border-transparent ui2:bg-transparent ui2:px-3 ui2:py-2.5 ui2:hover:border-transparent ui2:hover:bg-hovered";
/** One of several options to choose from. The chosen one keeps its brand outline. */
export const UI2_OPTION = "ui2:rounded-lg ui2:px-3.5 ui2:py-2.5";
export const UI2_OPTION_ON = "ui2:bg-selected";
export const UI2_OPTION_OFF = "ui2:border-line ui2:bg-transparent ui2:hover:border-line ui2:hover:bg-hovered";
/** The off track of a switch, dark enough to see on a bare page. */
export const UI2_SWITCH_OFF = "ui2:bg-text-subtle/50";

/** The icon above an empty list, as a plain quiet icon with no tile. */
export const UI2_EMPTY_ICON =
  "ui2:mb-3 ui2:h-auto ui2:w-auto ui2:border-0 ui2:bg-transparent ui2:[&>svg]:text-text-subtle";
