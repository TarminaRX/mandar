import { forwardRef, type ButtonHTMLAttributes, type ReactElement, type ReactNode } from "react";
import { classNames } from "./classNames";
import "./Button.css";

export type ButtonVariant = "prominent" | "bordered" | "borderless" | "destructive";

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  readonly variant?: ButtonVariant;
  readonly leadingIcon?: ReactNode;
  readonly trailingIcon?: ReactNode;
  readonly children?: ReactNode;
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  {
    variant = "bordered",
    leadingIcon,
    trailingIcon,
    children,
    className,
    type = "button",
    ...rest
  },
  ref,
): ReactElement {
  const hasLabel = children !== undefined && children !== null && children !== false;
  const composedClassName = classNames(
    "button",
    `button--${variant}`,
    !hasLabel ? "button--icon-only" : undefined,
    className,
  );

  return (
    <button ref={ref} type={type} className={composedClassName} {...rest}>
      {leadingIcon !== undefined && leadingIcon !== null ? (
        <span className="button__icon" aria-hidden="true">
          {leadingIcon}
        </span>
      ) : null}
      {hasLabel ? <span className="button__label">{children}</span> : null}
      {trailingIcon !== undefined && trailingIcon !== null ? (
        <span className="button__icon" aria-hidden="true">
          {trailingIcon}
        </span>
      ) : null}
    </button>
  );
});
