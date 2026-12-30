import { useLayoutEffect, useRef, useState, type ReactElement } from "react";
import { classNames } from "../../components/primitives/classNames";
import "./InterceptTitleSwitch.css";

type ShimmerState = "idle" | "turning-on" | "turning-off";

export interface InterceptTitleSwitchProps {
  readonly checked: boolean;
  readonly onCheckedChange: (checked: boolean) => void;
}

export function InterceptTitleSwitch({
  checked,
  onCheckedChange,
}: InterceptTitleSwitchProps): ReactElement {
  const [shimmer, setShimmer] = useState<ShimmerState>("idle");
  const previousCheckedRef = useRef(checked);

  useLayoutEffect(() => {
    if (previousCheckedRef.current === checked) {
      return;
    }
    previousCheckedRef.current = checked;
    setShimmer(checked ? "turning-on" : "turning-off");
  }, [checked]);

  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      title={`Turn ${checked ? "off" : "on"} (Cmd+I)`}
      className={classNames(
        "intercept-title-switch",
        shimmer !== "idle" && `is-${shimmer}`,
      )}
      onClick={() => onCheckedChange(!checked)}
      onAnimationEnd={() => setShimmer("idle")}
    >
      Intercept
    </button>
  );
}
