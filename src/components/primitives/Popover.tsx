import {
  useRef,
  type CSSProperties,
  type ReactElement,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";
import { classNames } from "./classNames";
import { useAnchoredPosition } from "./useAnchoredPosition";
import { useDismiss } from "./useDismiss";
import "./Popover.css";

export interface PopoverProps {
  readonly open: boolean;
  readonly onOpenChange: (open: boolean) => void;
  readonly anchorRef: RefObject<HTMLElement | null>;
  readonly align?: "start" | "end";
  readonly width?: number | undefined;
  readonly ariaLabel?: string;
  readonly className?: string;
  readonly children: ReactNode;
}

export function Popover({
  open,
  onOpenChange,
  anchorRef,
  align = "start",
  width,
  ariaLabel,
  className,
  children,
}: PopoverProps): ReactElement | null {
  const panelRef = useRef<HTMLDivElement | null>(null);

  const position = useAnchoredPosition({
    open,
    anchorRef,
    panelRef,
    align,
    width,
    maxHeight: 420,
  });

  useDismiss(
    open,
    () => {
      onOpenChange(false);
    },
    [anchorRef, panelRef],
  );

  if (!open) {
    return null;
  }

  const positionStyle: CSSProperties = {
    top: position?.top ?? 0,
    left: position?.left ?? 0,
    width,
    maxWidth: position?.maxWidth,
    maxHeight: position?.maxHeight,
    visibility: position === null ? "hidden" : "visible",
  };

  return createPortal(
    <div
      ref={panelRef}
      role="dialog"
      aria-modal="false"
      aria-label={ariaLabel}
      className={classNames("popover", className)}
      style={positionStyle}
    >
      {children}
    </div>,
    document.body,
  );
}
