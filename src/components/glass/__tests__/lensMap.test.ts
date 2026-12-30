import { describe, expect, it } from "vitest";
import { computeLensOffset, type LensShape } from "../lensMap";

const SHAPE: LensShape = { width: 60, height: 24, radius: 8, depth: 6 };

describe("computeLensOffset", () => {
  it("leaves the flat middle alone", () => {
    expect(computeLensOffset(30, 12, SHAPE)).toEqual({ x: 0, y: 0 });
  });

  it("leaves points outside the rounded corner alone", () => {
    expect(computeLensOffset(0.5, 0.5, SHAPE)).toEqual({ x: 0, y: 0 });
  });

  it("looks toward the center from every side", () => {
    expect(computeLensOffset(0.5, 12, SHAPE).x).toBeGreaterThan(0);
    expect(computeLensOffset(59.5, 12, SHAPE).x).toBeLessThan(0);
    expect(computeLensOffset(30, 0.5, SHAPE).y).toBeGreaterThan(0);
    expect(computeLensOffset(30, 23.5, SHAPE).y).toBeLessThan(0);
  });

  it("bends more the closer a point is to the rim", () => {
    const nearRim = computeLensOffset(1, 12, SHAPE).x;
    const furtherIn = computeLensOffset(4, 12, SHAPE).x;
    expect(nearRim).toBeGreaterThan(furtherIn);
    expect(nearRim).toBeLessThanOrEqual(1);
  });

  it("is mirrored across both axes", () => {
    const topLeft = computeLensOffset(3, 3, SHAPE);
    const bottomRight = computeLensOffset(57, 21, SHAPE);
    expect(topLeft.x).toBeCloseTo(-bottomRight.x);
    expect(topLeft.y).toBeCloseTo(-bottomRight.y);
  });
});
