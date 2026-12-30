import { describe, expect, it } from "vitest";
import { resolveRowNavigation } from "../rowNavigation";

describe("resolveRowNavigation", () => {
  it("moves within the rows and ignores other keys", () => {
    expect(resolveRowNavigation("ArrowDown", -1, 3)).toBe(0);
    expect(resolveRowNavigation("ArrowDown", 2, 3)).toBe(2);
    expect(resolveRowNavigation("ArrowUp", -1, 3)).toBe(0);
    expect(resolveRowNavigation("Home", 2, 3)).toBe(0);
    expect(resolveRowNavigation("End", 0, 3)).toBe(2);
    expect(resolveRowNavigation("a", 0, 3)).toBeNull();
    expect(resolveRowNavigation("End", -1, 0)).toBeNull();
  });
});
