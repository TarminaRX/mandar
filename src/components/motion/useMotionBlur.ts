import { useLayoutEffect, useRef, type RefObject } from "react";
import { prefersReducedMotion } from "./reducedMotion";

/** `page` and `content` settle into focus. `thumb` blurs only while it travels. */
export type MotionBlurKind = "page" | "content" | "thumb";

interface MotionBlurAnimation {
  readonly keyframes: Keyframe[];
  readonly durationMs: number;
  readonly easing: string;
}

const MOTION_BLUR_ANIMATIONS: Record<MotionBlurKind, MotionBlurAnimation> = {
  page: {
    keyframes: [
      { opacity: 0, filter: "blur(5px)", transform: "translateY(6px)" },
      { opacity: 1, filter: "blur(0)", transform: "translateY(0)" },
    ],
    durationMs: 220,
    easing: "cubic-bezier(0.2, 0.8, 0.2, 1)",
  },
  content: {
    keyframes: [
      { opacity: 0.4, filter: "blur(3px)" },
      { opacity: 1, filter: "blur(0)" },
    ],
    durationMs: 160,
    easing: "ease-out",
  },
  thumb: {
    keyframes: [
      { filter: "blur(0)" },
      { filter: "blur(1.5px)", offset: 0.25 },
      { filter: "blur(0)" },
    ],
    durationMs: 200,
    easing: "linear",
  },
};

/** Plays each time `trigger` changes, but not when the element first appears. */
export function useMotionBlur(
  elementRef: RefObject<HTMLElement | null>,
  trigger: unknown,
  kind: MotionBlurKind,
): void {
  const previousTriggerRef = useRef(trigger);

  useLayoutEffect(() => {
    if (Object.is(previousTriggerRef.current, trigger)) {
      return;
    }
    previousTriggerRef.current = trigger;

    const element = elementRef.current;
    if (element === null || prefersReducedMotion()) {
      return;
    }

    const { keyframes, durationMs, easing } = MOTION_BLUR_ANIMATIONS[kind];
    element.animate(keyframes, { duration: durationMs, easing });
  }, [elementRef, trigger, kind]);
}
