import { useEffect, useRef, type RefObject } from "react";

const openOverlays: symbol[] = [];

function isTopmostOverlay(overlay: symbol): boolean {
  return openOverlays[openOverlays.length - 1] === overlay;
}

export function useDismiss(
  open: boolean,
  onDismiss: () => void,
  ignoreRefs: readonly RefObject<HTMLElement | null>[],
): void {
  const onDismissRef = useRef(onDismiss);
  onDismissRef.current = onDismiss;

  const ignoreRefsRef = useRef(ignoreRefs);
  ignoreRefsRef.current = ignoreRefs;

  useEffect(() => {
    if (!open) {
      return;
    }

    const overlay = Symbol("overlay");
    openOverlays.push(overlay);

    function handlePointerDown(event: PointerEvent): void {
      const target = event.target;
      if (!isTopmostOverlay(overlay) || !(target instanceof Node)) {
        return;
      }

      for (const ignoreRef of ignoreRefsRef.current) {
        const ignoredElement = ignoreRef.current;
        if (ignoredElement !== null && ignoredElement.contains(target)) {
          return;
        }
      }

      onDismissRef.current();
    }

    function handleKeyDown(event: KeyboardEvent): void {
      if (event.key === "Escape" && isTopmostOverlay(overlay)) {
        event.preventDefault();
        event.stopPropagation();
        onDismissRef.current();
      }
    }

    document.addEventListener("pointerdown", handlePointerDown, true);
    document.addEventListener("keydown", handleKeyDown);

    return () => {
      openOverlays.splice(openOverlays.indexOf(overlay), 1);
      document.removeEventListener("pointerdown", handlePointerDown, true);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [open]);
}
