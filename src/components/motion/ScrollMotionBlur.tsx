import { useEffect, useRef, type ReactElement } from "react";
import { prefersReducedMotion } from "./reducedMotion";
import {
  easeBlurStrength,
  measureVisibleMovement,
  resolveBlurStrength,
  type ScrollPosition,
} from "./scrollMotion";
import "./ScrollMotionBlur.css";

const INVISIBLE_STRENGTH = 0.01;
// A mouse wheel reports less often than a fast display draws, so frames without movement are normal.
const SCROLL_IDLE_MS = 150;
const FLOATING_PANEL_SELECTOR = ".popover, .menu-panel";
/** Marks a header that stays put inside a scroller, so it is left sharp. */
const FIXED_HEADER_SELECTOR = "[data-scroll-header]";

function readScrollPosition(scroller: Element): ScrollPosition {
  return {
    top: scroller.scrollTop,
    left: scroller.scrollLeft,
    contentHeight: scroller.scrollHeight,
  };
}

function coverScroller(overlay: HTMLElement, scroller: Element): void {
  const bounds = scroller.getBoundingClientRect();
  const headerHeight = scroller.querySelector<HTMLElement>(FIXED_HEADER_SELECTOR)?.offsetHeight ?? 0;
  overlay.style.top = `${bounds.top + headerHeight}px`;
  overlay.style.left = `${bounds.left}px`;
  overlay.style.width = `${scroller.clientWidth}px`;
  overlay.style.height = `${Math.max(0, bounds.height - headerHeight)}px`;
}

/** One pane of blur for the whole app, laid over whichever list is moving fast. */
export function ScrollMotionBlur(): ReactElement {
  const overlayRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    let scroller: Element | null = null;
    let previousPosition: ScrollPosition | null = null;
    let previousTime = 0;
    let lastMovementTime = 0;
    let strength = 0;
    let frameRequest = 0;

    function stop(): void {
      cancelAnimationFrame(frameRequest);
      scroller = null;
      previousPosition = null;
      strength = 0;
      if (overlayRef.current !== null) {
        overlayRef.current.hidden = true;
      }
    }

    function drawFrame(time: number): void {
      const overlay = overlayRef.current;
      if (scroller === null || overlay === null || !scroller.isConnected) {
        stop();
        return;
      }

      const position = readScrollPosition(scroller);
      if (previousPosition !== null) {
        const elapsedMs = time - previousTime;
        const movement = measureVisibleMovement(previousPosition, position);
        const targetStrength = resolveBlurStrength(movement, elapsedMs);
        strength = easeBlurStrength(strength, targetStrength, elapsedMs);

        if (movement > 0) {
          lastMovementTime = time;
        }
        const isVisible = strength > INVISIBLE_STRENGTH;
        if (!isVisible && time - lastMovementTime > SCROLL_IDLE_MS) {
          stop();
          return;
        }
        if (isVisible && overlay.hidden) {
          coverScroller(overlay, scroller);
        }
        overlay.hidden = !isVisible;
        overlay.style.setProperty("--scroll-blur-strength", strength.toFixed(3));
      } else {
        lastMovementTime = time;
      }

      previousPosition = position;
      previousTime = time;
      frameRequest = requestAnimationFrame(drawFrame);
    }

    function handleScroll(event: Event): void {
      const target = event.target;
      if (
        !(target instanceof Element) ||
        target === scroller ||
        target.closest(FLOATING_PANEL_SELECTOR) !== null ||
        prefersReducedMotion()
      ) {
        return;
      }
      stop();
      scroller = target;
      frameRequest = requestAnimationFrame(drawFrame);
    }

    // Scroll events do not bubble, but the capture phase still passes through the document.
    document.addEventListener("scroll", handleScroll, { capture: true, passive: true });
    return () => {
      document.removeEventListener("scroll", handleScroll, { capture: true });
      stop();
    };
  }, []);

  return <div ref={overlayRef} className="scroll-motion-blur" aria-hidden="true" hidden />;
}
