import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactElement,
  type ReactNode,
} from "react";
import { classNames } from "../primitives/classNames";
import "./SplitPane.css";

export type SplitPaneDirection = "horizontal" | "vertical";

export interface SplitPaneProps {
  readonly direction?: SplitPaneDirection;
  readonly primary: ReactNode;
  readonly secondary: ReactNode;
  readonly initialRatio?: number;
  readonly minRatio?: number;
  readonly maxRatio?: number;
  readonly primaryMinPx?: number;
  readonly secondaryMinPx?: number;
  readonly className?: string;
  readonly primaryClassName?: string;
  readonly secondaryClassName?: string;
}

const HANDLE_SIZE_PX = 8;

export function SplitPane({
  direction = "horizontal",
  primary,
  secondary,
  initialRatio = 0.5,
  minRatio = 0.15,
  maxRatio = 0.85,
  primaryMinPx = 0,
  secondaryMinPx = 0,
  className,
  primaryClassName,
  secondaryClassName,
}: SplitPaneProps): ReactElement {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const dragCleanupRef = useRef<(() => void) | null>(null);
  const [dragging, setDragging] = useState(false);

  const clampRatio = useCallback(
    (candidate: number): number => {
      let lower = minRatio;
      let upper = maxRatio;
      const containerElement = containerRef.current;

      if (containerElement !== null) {
        const totalSize =
          direction === "horizontal"
            ? containerElement.clientWidth
            : containerElement.clientHeight;
        const usableSize = Math.max(1, totalSize - HANDLE_SIZE_PX);

        if (primaryMinPx > 0) {
          lower = Math.max(lower, primaryMinPx / usableSize);
        }
        if (secondaryMinPx > 0) {
          upper = Math.min(upper, 1 - secondaryMinPx / usableSize);
        }
      }

      const safeLower = Math.min(0.95, Math.max(0.05, lower));
      const safeUpper = Math.max(safeLower, Math.min(0.95, upper));
      return Math.min(Math.max(candidate, safeLower), safeUpper);
    },
    [direction, maxRatio, minRatio, primaryMinPx, secondaryMinPx],
  );

  const [ratio, setRatio] = useState<number>(() => {
    const safeInitial = Math.min(Math.max(initialRatio, minRatio), maxRatio);
    return safeInitial;
  });

  useEffect(() => {
    function handleResize(): void {
      setRatio((currentRatio) => clampRatio(currentRatio));
    }

    handleResize();
    window.addEventListener("resize", handleResize);
    return () => {
      window.removeEventListener("resize", handleResize);
    };
  }, [clampRatio]);

  useEffect(() => {
    return () => {
      dragCleanupRef.current?.();
    };
  }, []);

  function handlePointerDown(event: ReactPointerEvent<HTMLDivElement>): void {
    if (event.button !== 0) {
      return;
    }

    const containerElement = containerRef.current;
    if (containerElement === null) {
      return;
    }

    event.preventDefault();
    dragCleanupRef.current?.();
    setDragging(true);

    const containerRect = containerElement.getBoundingClientRect();

    function handlePointerMove(moveEvent: PointerEvent): void {
      const totalSize = direction === "horizontal" ? containerRect.width : containerRect.height;
      if (totalSize <= 0) {
        return;
      }

      const offset =
        direction === "horizontal"
          ? moveEvent.clientX - containerRect.left
          : moveEvent.clientY - containerRect.top;
      setRatio(clampRatio(offset / totalSize));
    }

    function handlePointerUp(): void {
      setDragging(false);
      window.removeEventListener("pointermove", handlePointerMove);
      window.removeEventListener("pointerup", handlePointerUp);
      dragCleanupRef.current = null;
    }

    window.addEventListener("pointermove", handlePointerMove);
    window.addEventListener("pointerup", handlePointerUp);

    dragCleanupRef.current = () => {
      window.removeEventListener("pointermove", handlePointerMove);
      window.removeEventListener("pointerup", handlePointerUp);
    };
  }

  function handleKeyDown(event: KeyboardEvent<HTMLDivElement>): void {
    const step = event.shiftKey ? 0.1 : 0.02;
    let delta = 0;

    if (direction === "horizontal") {
      if (event.key === "ArrowLeft") {
        delta = -step;
      } else if (event.key === "ArrowRight") {
        delta = step;
      }
    } else {
      if (event.key === "ArrowUp") {
        delta = -step;
      } else if (event.key === "ArrowDown") {
        delta = step;
      }
    }

    if (event.key === "Home") {
      event.preventDefault();
      setRatio(clampRatio(minRatio));
      return;
    }

    if (event.key === "End") {
      event.preventDefault();
      setRatio(clampRatio(maxRatio));
      return;
    }

    if (delta !== 0) {
      event.preventDefault();
      setRatio((currentRatio) => clampRatio(currentRatio + delta));
    }
  }

  const trackTemplate = `${ratio}fr ${HANDLE_SIZE_PX}px ${1 - ratio}fr`;
  const gridStyle: CSSProperties =
    direction === "horizontal"
      ? { gridTemplateColumns: trackTemplate }
      : { gridTemplateRows: trackTemplate };

  const separatorOrientation = direction === "horizontal" ? "vertical" : "horizontal";

  return (
    <div
      ref={containerRef}
      className={classNames(
        "split-pane",
        `split-pane--${direction}`,
        dragging && "split-pane--dragging",
        className,
      )}
      style={gridStyle}
    >
      <div className={classNames("split-pane__pane", primaryClassName)}>{primary}</div>
      <div
        role="separator"
        aria-orientation={separatorOrientation}
        aria-label="Resize panes"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(ratio * 100)}
        tabIndex={0}
        className="split-pane__handle"
        onPointerDown={handlePointerDown}
        onKeyDown={handleKeyDown}
      />
      <div className={classNames("split-pane__pane", secondaryClassName)}>{secondary}</div>
    </div>
  );
}
