import { useLayoutEffect, useState, type RefObject } from "react";

export const WINDOW_EDGE_INSET_PX = 10;

export interface AnchoredPosition {
  readonly top: number;
  readonly left: number;
  readonly maxWidth: number;
  readonly maxHeight: number;
}

export interface UseAnchoredPositionOptions {
  readonly open: boolean;
  readonly anchorRef: RefObject<HTMLElement | null>;
  readonly panelRef: RefObject<HTMLElement | null>;
  readonly align?: "start" | "end";
  readonly width?: number | undefined;
  readonly gap?: number;
  readonly padding?: number;
  readonly maxHeight?: number;
}

function isSamePosition(previous: AnchoredPosition | null, next: AnchoredPosition): boolean {
  if (previous === null) {
    return false;
  }
  return (
    previous.top === next.top &&
    previous.left === next.left &&
    previous.maxWidth === next.maxWidth &&
    previous.maxHeight === next.maxHeight
  );
}

export function useAnchoredPosition(options: UseAnchoredPositionOptions): AnchoredPosition | null {
  const {
    open,
    anchorRef,
    panelRef,
    align = "start",
    width,
    gap = 6,
    padding = WINDOW_EDGE_INSET_PX,
    maxHeight: maxHeightOption = 360,
  } = options;

  const [position, setPosition] = useState<AnchoredPosition | null>(null);

  useLayoutEffect(() => {
    if (!open) {
      setPosition(null);
      return;
    }

    function updatePosition(): void {
      const anchorElement = anchorRef.current;
      if (anchorElement === null) {
        return;
      }

      const anchorRect = anchorElement.getBoundingClientRect();
      const panelElement = panelRef.current;
      const measuredWidth = panelElement?.offsetWidth ?? anchorRect.width;
      const measuredHeight = panelElement?.offsetHeight ?? 0;
      const panelWidth = width ?? measuredWidth;

      const viewportWidth = window.innerWidth;
      const viewportHeight = window.innerHeight;
      const spaceBelow = viewportHeight - anchorRect.bottom - gap - padding;
      const spaceAbove = anchorRect.top - gap - padding;
      const placement =
        spaceBelow >= measuredHeight || spaceBelow >= spaceAbove ? "bottom" : "top";

      const availableHeight = placement === "bottom" ? spaceBelow : spaceAbove;
      const resolvedMaxHeight = Math.max(80, Math.min(maxHeightOption, availableHeight));

      let top =
        placement === "bottom"
          ? anchorRect.bottom + gap
          : anchorRect.top - gap - Math.min(measuredHeight, resolvedMaxHeight);
      top = Math.max(padding, Math.min(top, viewportHeight - padding - Math.min(measuredHeight, resolvedMaxHeight)));

      let left = align === "end" ? anchorRect.right - panelWidth : anchorRect.left;
      left = Math.max(padding, Math.min(left, viewportWidth - panelWidth - padding));

      const nextPosition: AnchoredPosition = {
        top,
        left,
        maxWidth: Math.max(120, viewportWidth - padding * 2),
        maxHeight: resolvedMaxHeight,
      };

      setPosition((previous) => (isSamePosition(previous, nextPosition) ? previous : nextPosition));
    }

    updatePosition();
    window.addEventListener("resize", updatePosition);
    window.addEventListener("scroll", updatePosition, true);

    return () => {
      window.removeEventListener("resize", updatePosition);
      window.removeEventListener("scroll", updatePosition, true);
    };
  }, [open, anchorRef, panelRef, align, width, gap, padding, maxHeightOption]);

  return position;
}
