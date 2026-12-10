import { beforeEach, describe, expect, it } from "vitest";
import {
  availableThemes,
  getStoredTheme,
  isThemeAvailable,
  onThemeChanged,
  retireOutOfSeasonTheme,
  THEMES,
  type Theme,
} from "./theme";

const DEC_1 = new Date(2026, 11, 1, 0, 0);
const DEC_31_LATE = new Date(2026, 11, 31, 23, 59);
const JAN_1 = new Date(2027, 0, 1, 0, 0);
const NOV_30 = new Date(2026, 10, 30, 23, 59);
const JULY = new Date(2027, 6, 15);

const ids = (date: Date): Theme[] => availableThemes(date).map((t) => t.id);

describe("seasonal themes", () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.removeAttribute("data-theme");
  });

  it("offers the Christmas themes from the first to the last minute of December", () => {
    for (const date of [DEC_1, DEC_31_LATE]) {
      expect(ids(date)).toContain("christmas");
      expect(ids(date)).toContain("christmas-light");
    }
  });

  it("hides the Christmas themes outside December", () => {
    for (const date of [NOV_30, JAN_1, JULY]) {
      expect(ids(date)).not.toContain("christmas");
      expect(ids(date)).not.toContain("christmas-light");
    }
  });

  it("keeps every year-round theme and System available in any month", () => {
    const yearRound = THEMES.filter((t) => t.months === undefined).map((t) => t.id);
    expect(ids(JULY)).toEqual(yearRound);
    expect(isThemeAvailable("system", JULY)).toBe(true);
  });

  it("switches a saved Christmas theme to System once December ends", () => {
    localStorage.setItem("automatic.theme", "christmas");
    const announced: Theme[] = [];
    const unsubscribe = onThemeChanged((t) => announced.push(t));

    expect(retireOutOfSeasonTheme(JAN_1)).toBe(true);
    unsubscribe();

    expect(getStoredTheme()).toBe("system");
    expect(announced).toEqual(["system"]);
    expect(document.documentElement.getAttribute("data-theme")).not.toBe("christmas");
  });

  it("leaves a saved Christmas theme alone during December", () => {
    localStorage.setItem("automatic.theme", "christmas-light");
    expect(retireOutOfSeasonTheme(DEC_31_LATE)).toBe(false);
    expect(getStoredTheme()).toBe("christmas-light");
  });

  it("leaves a year-round theme alone in any month", () => {
    localStorage.setItem("automatic.theme", "coral");
    expect(retireOutOfSeasonTheme(JAN_1)).toBe(false);
    expect(getStoredTheme()).toBe("coral");
  });
});
