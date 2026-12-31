import { describe, expect, it } from "vitest";
import {
  easeBlurStrength,
  measureVisibleMovement,
  resolveBlurStrength,
  type ScrollPosition,
} from "../scrollMotion";

function position(top: number, contentHeight = 10_000, left = 0): ScrollPosition {
  return { top, left, contentHeight };
}

describe("measureVisibleMovement", () => {
  it("measures scrolling in every direction", () => {
    expect(measureVisibleMovement(position(100), position(160))).toBe(60);
    expect(measureVisibleMovement(position(160), position(100))).toBe(60);
    expect(measureVisibleMovement(position(0, 500, 10), position(0, 500, 45))).toBe(35);
  });

  it("ignores rows added above the ones being read", () => {
    expect(measureVisibleMovement(position(2400, 10_000), position(2520, 10_120))).toBe(0);
  });

  it("does not count an older page added below as movement", () => {
    expect(measureVisibleMovement(position(2400, 10_000), position(2430, 22_000))).toBe(30);
  });
});

describe("resolveBlurStrength", () => {
  it("stays sharp at reading speed and is full during a flick", () => {
    expect(resolveBlurStrength(5, 7)).toBe(0);
    expect(resolveBlurStrength(24.5, 7)).toBeCloseTo(0.5);
    expect(resolveBlurStrength(400, 7)).toBe(1);
    expect(resolveBlurStrength(40, 0)).toBe(0);
  });
});

describe("easeBlurStrength", () => {
  it("settles over the same time at any refresh rate", () => {
    const oneSlowFrame = easeBlurStrength(1, 0, 16);
    const twoFastFrames = easeBlurStrength(easeBlurStrength(1, 0, 8), 0, 8);
    expect(twoFastFrames).toBeCloseTo(oneSlowFrame);
  });
});
