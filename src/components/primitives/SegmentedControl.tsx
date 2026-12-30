import { useRef, type CSSProperties, type KeyboardEvent, type ReactElement } from "react";
import { classNames } from "./classNames";
import "./SegmentedControl.css";

export interface SegmentedControlOption<T extends string> {
  readonly value: T;
  readonly label: string;
  readonly disabled?: boolean | undefined;
}

export type SegmentedControlAccent = "blue" | "neutral";

export interface SegmentedControlProps<T extends string> {
  readonly options: readonly SegmentedControlOption<T>[];
  readonly value: T;
  readonly onChange: (value: T) => void;
  readonly accent?: SegmentedControlAccent;
  readonly ariaLabel: string;
  readonly className?: string;
}

export function SegmentedControl<T extends string>({
  options,
  value,
  onChange,
  accent = "neutral",
  ariaLabel,
  className,
}: SegmentedControlProps<T>): ReactElement {
  const trackRef = useRef<HTMLDivElement | null>(null);
  const activeIndex = options.findIndex((option) => option.value === value);
  const safeIndex = activeIndex < 0 ? 0 : activeIndex;
  const optionCount = Math.max(1, options.length);

  const trackStyle = {
    "--segmented-index": String(safeIndex),
    "--segmented-count": String(optionCount),
  } as CSSProperties;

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
        `segmented-control--accent-${accent}`,
        className,
      )}
      style={trackStyle}
      onKeyDown={handleKeyDown}
    >
      {options.length > 0 ? <span className="segmented-control__thumb" aria-hidden="true" /> : null}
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
