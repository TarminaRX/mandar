import {
  useLayoutEffect,
  useRef,
  useState,
  type ButtonHTMLAttributes,
  type ReactElement,
} from "react";
import { GlassLens } from "../glass/GlassLens";
import { useLiquidGlass } from "../glass/LiquidGlassContext";
import { useMotionBlur } from "../motion/useMotionBlur";
import { classNames } from "./classNames";
import "./Toggle.css";

export interface ToggleProps
  extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "onChange" | "role" | "type" | "children"> {
  readonly checked: boolean;
  readonly onCheckedChange: (checked: boolean) => void;
  readonly label: string;
  readonly className?: string;
}

const LENS_WIDTH_PX = 32;
const LENS_HEIGHT_PX = 22;
const LENS_REFRACTION_PX = 6;

export function Toggle({
  checked,
  onCheckedChange,
  label,
  className,
  disabled,
  ...rest
}: ToggleProps): ReactElement {
  const liquidGlass = useLiquidGlass();
  const [lensMoving, setLensMoving] = useState(false);
  const previousCheckedRef = useRef(checked);
  const thumbRef = useRef<HTMLSpanElement | null>(null);
  useMotionBlur(thumbRef, checked, "thumb");

  useLayoutEffect(() => {
    if (previousCheckedRef.current === checked) {
      return;
    }
    previousCheckedRef.current = checked;
    setLensMoving(liquidGlass);
  }, [checked, liquidGlass]);

  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      className={classNames(
        "toggle",
        checked && "is-checked",
        liquidGlass && "toggle--glass",
        lensMoving && "is-moving",
        className,
      )}
      onClick={() => onCheckedChange(!checked)}
      {...rest}
    >
      <span ref={thumbRef} className="toggle__thumb" aria-hidden="true" />
      {lensMoving ? (
        <span className="toggle__lens-carrier" onAnimationEnd={() => setLensMoving(false)}>
          <GlassLens
            className="toggle__lens"
            width={LENS_WIDTH_PX}
            height={LENS_HEIGHT_PX}
            radius={LENS_HEIGHT_PX / 2}
            depth={LENS_HEIGHT_PX / 2}
            refraction={LENS_REFRACTION_PX}
            dispersion={0}
          >
            <span className="toggle__lens-track" />
          </GlassLens>
        </span>
      ) : null}
    </button>
  );
}
