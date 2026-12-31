import {
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type ReactElement,
} from "react";
import { GlassLens } from "../glass/GlassLens";
import { useLiquidGlass } from "../glass/LiquidGlassContext";
import { useMotionBlur } from "../motion/useMotionBlur";
import { classNames } from "./classNames";
import "./SegmentedControl.css";

export interface SegmentedControlOption<T extends string> {
  readonly value: T;
  readonly label: string;
  readonly disabled?: boolean | undefined;
}

export interface SegmentedControlProps<T extends string> {
  readonly options: readonly SegmentedControlOption<T>[];
  readonly value: T;
  readonly onChange: (value: T) => void;
  readonly ariaLabel: string;
  readonly className?: string;
}

interface SegmentSize {
  readonly width: number;
  readonly height: number;
}

const LENS_RADIUS_PX = 7;
const LENS_DEPTH_PX = 5;
const LENS_REFRACTION_PX = 5;
const LENS_DISPERSION = 0.12;

export function SegmentedControl<T extends string>({
  options,
  value,
  onChange,
  ariaLabel,
  className,
}: SegmentedControlProps<T>): ReactElement {
  const trackRef = useRef<HTMLDivElement | null>(null);
  const thumbRef = useRef<HTMLSpanElement | null>(null);
  useMotionBlur(thumbRef, value, "thumb");
  const liquidGlass = useLiquidGlass();
  const [segmentSize, setSegmentSize] = useState<SegmentSize | null>(null);
  const activeIndex = options.findIndex((option) => option.value === value);
  const safeIndex = activeIndex < 0 ? 0 : activeIndex;
  const optionCount = Math.max(1, options.length);

  const trackStyle = {
    "--segmented-index": String(safeIndex),
    "--segmented-count": String(optionCount),
  } as CSSProperties;

  useLayoutEffect(() => {
    const trackElement = trackRef.current;
    if (!liquidGlass || trackElement === null) {
      setSegmentSize(null);
      return;
    }

    const measuredTrack = trackElement;
    function measureSegment(): void {
      const width = Math.round(measuredTrack.clientWidth / optionCount);
      const height = measuredTrack.clientHeight;
      setSegmentSize((previous) =>
        previous !== null && previous.width === width && previous.height === height
          ? previous
          : { width, height },
      );
    }

    measureSegment();
    const resizeObserver = new ResizeObserver(measureSegment);
    resizeObserver.observe(measuredTrack);
    return () => {
      resizeObserver.disconnect();
    };
  }, [liquidGlass, optionCount]);

  function selectOption(optionIndex: number): void {
    const option = options[optionIndex];
    if (option === undefined || option.disabled === true) {
      return;
    }
    onChange(option.value);
  }

  function moveSelection(fromIndex: number, step: number): void {
    const count = options.length;
    if (count === 0) {
      return;
    }

    for (let offset = 1; offset <= count; offset += 1) {
      const candidateIndex = (((fromIndex + step * offset) % count) + count) % count;
      const candidate = options[candidateIndex];
      if (candidate !== undefined && candidate.disabled !== true) {
        onChange(candidate.value);
        const trackElement = trackRef.current;
        if (trackElement !== null) {
          const buttons = trackElement.querySelectorAll<HTMLButtonElement>('[role="tab"]');
          const targetButton = buttons[candidateIndex];
          targetButton?.focus();
        }
        return;
      }
    }
  }

  function handleKeyDown(event: KeyboardEvent<HTMLDivElement>): void {
    if (event.key === "ArrowRight") {
      event.preventDefault();
      moveSelection(safeIndex, 1);
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      moveSelection(safeIndex, -1);
    } else if (event.key === "Home") {
      event.preventDefault();
      moveSelection(-1, 1);
    } else if (event.key === "End") {
      event.preventDefault();
      moveSelection(options.length, -1);
    }
  }

  return (
    <div
      ref={trackRef}
      role="tablist"
      aria-label={ariaLabel}
      className={classNames(
        "segmented-control",
        segmentSize !== null && "segmented-control--glass",
        className,
      )}
      style={trackStyle}
      onKeyDown={handleKeyDown}
    >
      {options.length > 0 && segmentSize === null ? (
        <span ref={thumbRef} className="segmented-control__thumb" aria-hidden="true" />
      ) : null}
      {options.length > 0 && segmentSize !== null ? (
        <GlassLens
          className="segmented-control__lens"
          width={segmentSize.width}
          height={segmentSize.height}
          radius={LENS_RADIUS_PX}
          depth={LENS_DEPTH_PX}
          refraction={LENS_REFRACTION_PX}
          dispersion={LENS_DISPERSION}
        >
          <span className="segmented-control__lens-labels">
            {options.map((option) => (
              <span key={option.value}>{option.label}</span>
            ))}
          </span>
        </GlassLens>
      ) : null}
      {options.map((option, optionIndex) => {
        const isSelected = option.value === value;
        return (
          <button
            key={option.value}
            type="button"
            role="tab"
            aria-selected={isSelected}
            tabIndex={isSelected ? 0 : -1}
            disabled={option.disabled}
            style={{ "--item-index": String(optionIndex) } as CSSProperties}
            className={classNames("segmented-control__item", isSelected && "is-selected")}
            onClick={() => selectOption(optionIndex)}
          >
            {option.label}
          </button>
        );
      })}
    </div>
  );
}
