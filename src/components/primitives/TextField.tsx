import { forwardRef, type InputHTMLAttributes, type ReactElement, type ReactNode } from "react";
import { classNames } from "./classNames";
import "./TextField.css";

export interface TextFieldProps
  extends Omit<InputHTMLAttributes<HTMLInputElement>, "size" | "prefix"> {
  readonly leadingIcon?: ReactNode;
  readonly trailingSlot?: ReactNode;
  readonly invalid?: boolean;
  readonly mono?: boolean;
}

export const TextField = forwardRef<HTMLInputElement, TextFieldProps>(function TextField(
  {
    leadingIcon,
    trailingSlot,
    invalid = false,
    mono = false,
    className,
    disabled,
    ...rest
  },
  ref,
): ReactElement {
  return (
    <div
      className={classNames(
        "text-field",
        invalid && "is-invalid",
        disabled === true && "is-disabled",
        className,
      )}
    >
      {leadingIcon !== undefined && leadingIcon !== null ? (
        <span className="text-field__leading" aria-hidden="true">
          {leadingIcon}
        </span>
      ) : null}
      <input
        ref={ref}
        className={classNames("text-field__input", mono && "text-field__input--mono")}
        disabled={disabled}
        aria-invalid={invalid}
        spellCheck={false}
        autoComplete="off"
        autoCapitalize="off"
        {...rest}
      />
      {trailingSlot !== undefined && trailingSlot !== null ? (
        <span className="text-field__trailing">{trailingSlot}</span>
      ) : null}
    </div>
  );
});
