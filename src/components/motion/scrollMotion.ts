export interface ScrollPosition {
  readonly top: number;
  readonly left: number;
  readonly contentHeight: number;
}

const SHARP_BELOW_PX_PER_MS = 1;
const FULL_BLUR_AT_PX_PER_MS = 6;
const SETTLE_TIME_MS = 45;

/** How far the content moved on screen, which is less than the scroll offset when rows were added above it. */
export function measureVisibleMovement(previous: ScrollPosition, next: ScrollPosition): number {
  const scrolledDown = next.top - previous.top;
  const contentGrowth = next.contentHeight - previous.contentHeight;
  const verticalMovement = Math.min(
    Math.abs(scrolledDown),
    Math.abs(scrolledDown - contentGrowth),
  );
  return Math.max(verticalMovement, Math.abs(next.left - previous.left));
}

/** Zero at reading speed, one during a fast flick. */
export function resolveBlurStrength(movementPx: number, elapsedMs: number): number {
  if (elapsedMs <= 0) {
    return 0;
  }
  const speed = movementPx / elapsedMs;
  const strength =
    (speed - SHARP_BELOW_PX_PER_MS) / (FULL_BLUR_AT_PX_PER_MS - SHARP_BELOW_PX_PER_MS);
  return Math.min(1, Math.max(0, strength));
}

/** Eases by elapsed time, so the blur feels the same at 60 Hz and 144 Hz. */
export function easeBlurStrength(current: number, target: number, elapsedMs: number): number {
  return current + (target - current) * (1 - Math.exp(-elapsedMs / SETTLE_TIME_MS));
}
