import type { InputHTMLAttributes, ReactElement } from "react";
import { classNames } from "./classNames";
import { Icon } from "./Icon";
import "./TextField.css";
import "./SearchField.css";

export interface SearchFieldProps
  extends Omit<
    InputHTMLAttributes<HTMLInputElement>,
    "size" | "type" | "value" | "defaultValue" | "onChange"
  > {
  readonly value: string;
  readonly onValueChange: (value: string) => void;
  readonly onClear?: () => void;
  readonly wrapperClassName?: string;
}

export function SearchField({
  value,
  onValueChange,
  onClear,
  wrapperClassName,
  placeholder = "Search",
  className,
  disabled,
  ...rest
}: SearchFieldProps): ReactElement {
  const hasValue = value.length > 0;

  function handleClear(): void {
    onValueChange("");
    onClear?.();
  }

  return (
    <div
      className={classNames(
        "search-field",
        disabled === true && "is-disabled",
        wrapperClassName,
      )}
    >
      <span className="search-field__leading" aria-hidden="true">
        <Icon name="search" size={17} strokeWidth={2.1} />
      </span>
      <input
        type="search"
        className={classNames("search-field__input", className)}
        value={value}
        placeholder={placeholder}
        disabled={disabled}
        spellCheck={false}
        autoComplete="off"
        autoCapitalize="off"
        onChange={(event) => onValueChange(event.currentTarget.value)}
        {...rest}
      />
      {hasValue ? (
        <button
          type="button"
          className="search-field__clear"
          aria-label="Clear search"
          disabled={disabled}
          onClick={handleClear}
        >
          <Icon name="close" size={9} strokeWidth={3} />
        </button>
      ) : null}
    </div>
  );
}
