import type { ButtonHTMLAttributes, ReactElement } from "react";
import { classNames } from "./classNames";
import "./Toggle.css";

export interface ToggleProps
  extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "onChange" | "role" | "type" | "children"> {
  readonly checked: boolean;
  readonly onCheckedChange: (checked: boolean) => void;
  readonly label: string;
  readonly className?: string;
}

export function Toggle({
  checked,
  onCheckedChange,
  label,
  className,
  disabled,
  ...rest
}: ToggleProps): ReactElement {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      className={classNames("toggle", checked && "is-checked", className)}
      onClick={() => onCheckedChange(!checked)}
      {...rest}
    >
      <span className="toggle__thumb" aria-hidden="true" />
    </button>
  );
}
