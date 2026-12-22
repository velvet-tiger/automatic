/**
 * UI 2.0 classes shared by the Library and Discover pages. Add one after an
 * element's own classes. Each does nothing until UI 2.0 is on.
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
