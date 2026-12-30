import {
  useEffect,
  useId,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type ReactElement,
} from "react";
import { createPortal } from "react-dom";
import { isTauriRuntime } from "../../ipc/client";
import { showNativeMenu } from "../../ipc/nativeMenu";
import { useLiquidGlass } from "../glass/LiquidGlassContext";
import { classNames } from "./classNames";
import { Icon } from "./Icon";
import { useAnchoredPosition } from "./useAnchoredPosition";
import { useDismiss } from "./useDismiss";
import "./menuPanel.css";
import "./SelectMenu.css";

export interface SelectMenuOption<T extends string> {
  readonly value: T;
  readonly label: string;
  readonly disabled?: boolean | undefined;
}

export type SelectMenuVariant = "filled" | "plain";

export interface SelectMenuProps<T extends string> {
  readonly options: readonly SelectMenuOption<T>[];
  readonly value: T | null;
  readonly onChange: (value: T) => void;
  readonly placeholder?: string;
  readonly variant?: SelectMenuVariant;
  readonly ariaLabel: string;
  readonly className?: string;
}

function findFirstEnabledIndex<T extends string>(options: readonly SelectMenuOption<T>[]): number {
  for (let index = 0; index < options.length; index += 1) {
    const option = options[index];
    if (option !== undefined && option.disabled !== true) {
      return index;
    }
  }
  return -1;
}

function resolveSelectedIndex<T extends string>(
  options: readonly SelectMenuOption<T>[],
  value: T | null,
): number {
  if (value === null) {
    return -1;
  }
  for (let index = 0; index < options.length; index += 1) {
    const option = options[index];
    if (option !== undefined && option.value === value) {
      return index;
    }
  }
  return -1;
}

const NATIVE_MENU_GAP_PX = 4;

export function SelectMenu<T extends string>({
  options,
  value,
  onChange,
  placeholder = "Select",
  variant = "filled",
  ariaLabel,
  className,
}: SelectMenuProps<T>): ReactElement {
  const [open, setOpen] = useState(false);
  const [activeIndex, setActiveIndex] = useState(-1);
  const [panelWidth, setPanelWidth] = useState(0);

  const [nativeMenuFailed, setNativeMenuFailed] = useState(false);
  const usesNativeMenu = useLiquidGlass() && isTauriRuntime() && !nativeMenuFailed;

  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;

  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const wasOpenRef = useRef(false);
  const menuId = useId();
  const activeOptionId =
    open && activeIndex >= 0 ? `select-option-${menuId}-${activeIndex}` : undefined;

  const selectedIndex = resolveSelectedIndex(options, value);
  const selectedOption = selectedIndex >= 0 ? options[selectedIndex] : undefined;

  const position = useAnchoredPosition({
    open,
    anchorRef: triggerRef,
    panelRef: menuRef,
    width: panelWidth > 0 ? panelWidth : undefined,
    maxHeight: 320,
  });

  useDismiss(
    open,
    () => {
      setOpen(false);
    },
    [triggerRef, menuRef],
  );

  useEffect(() => {
    if (open && !wasOpenRef.current) {
      const initialIndex = selectedIndex >= 0 ? selectedIndex : findFirstEnabledIndex(options);
      setActiveIndex(initialIndex);
    }
    wasOpenRef.current = open;
  }, [open, selectedIndex, options]);

  useEffect(() => {
    if (!open) {
      return;
    }
    menuRef.current?.focus();
  }, [open]);

  function closeMenu(restoreTriggerFocus: boolean): void {
    setOpen(false);
    if (restoreTriggerFocus) {
      triggerRef.current?.focus();
    }
  }

  async function openNativeMenu(triggerRect: DOMRect): Promise<void> {
    const result = await showNativeMenu({
      x: triggerRect.left,
      y: triggerRect.bottom + NATIVE_MENU_GAP_PX,
      entries: options.map((option) => ({
        kind: "choice",
        id: option.value,
        label: option.label,
        disabled: option.disabled === true,
        checked: option.value === value,
      })),
      onSelect: (optionId) => {
        const selected = options.find((option) => option.value === optionId);
        if (selected !== undefined) {
          onChangeRef.current(selected.value);
        }
      },
    });
    if (result.ok) {
      closeMenu(true);
    } else {
      setNativeMenuFailed(true);
    }
  }

  function openMenu(): void {
    const triggerElement = triggerRef.current;
    if (triggerElement !== null) {
      const triggerRect = triggerElement.getBoundingClientRect();
      setPanelWidth(Math.max(triggerRect.width, 160));
      if (usesNativeMenu) {
        void openNativeMenu(triggerRect);
      }
    }
    setOpen(true);
  }

  function selectOption(optionIndex: number): void {
    const option = options[optionIndex];
    if (option === undefined || option.disabled === true) {
      return;
    }
    onChange(option.value);
    closeMenu(true);
  }

  function moveActiveIndex(fromIndex: number, step: number): void {
    const count = options.length;
    if (count === 0) {
      return;
    }

    const startIndex = fromIndex < 0 ? (step > 0 ? -1 : count) : fromIndex;
    for (let offset = 1; offset <= count; offset += 1) {
      const candidateIndex = (((startIndex + step * offset) % count) + count) % count;
      const candidate = options[candidateIndex];
      if (candidate !== undefined && candidate.disabled !== true) {
        setActiveIndex(candidateIndex);
        return;
      }
    }
  }

  function handleMenuKeyDown(event: KeyboardEvent<HTMLDivElement>): void {
    switch (event.key) {
      case "ArrowDown":
        event.preventDefault();
        moveActiveIndex(activeIndex, 1);
        break;
      case "ArrowUp":
        event.preventDefault();
        moveActiveIndex(activeIndex, -1);
        break;
      case "Home":
        event.preventDefault();
        moveActiveIndex(-1, 1);
        break;
      case "End":
        event.preventDefault();
        moveActiveIndex(options.length, -1);
        break;
      case "Enter":
      case " ":
        event.preventDefault();
        selectOption(activeIndex);
        break;
      case "Tab":
        closeMenu(false);
        break;
      default:
        break;
    }
  }

  const positionStyle: CSSProperties | undefined =
    position === null
      ? undefined
      : {
          top: position.top,
          left: position.left,
          minWidth: panelWidth > 0 ? panelWidth : undefined,
          maxHeight: position.maxHeight,
          visibility: "visible",
        };

  return (
    <div className={classNames("select-menu", `select-menu--${variant}`, className)}>
      <button
        ref={triggerRef}
        type="button"
        className={classNames("select-menu__trigger", open && "is-open")}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={ariaLabel}
        onClick={() => {
          if (open) {
            closeMenu(false);
          } else {
            openMenu();
          }
        }}
      >
        <span
          className={classNames(
            "select-menu__value",
            selectedOption === undefined && "is-placeholder",
          )}
        >
          {selectedOption !== undefined ? selectedOption.label : placeholder}
        </span>
        <span className="select-menu__indicator" aria-hidden="true">
          <Icon name="chevronsUpDown" />
        </span>
      </button>

      {open && !usesNativeMenu
        ? createPortal(
            <div
              ref={menuRef}
              role="listbox"
              aria-label={ariaLabel}
              aria-activedescendant={activeOptionId}
              tabIndex={-1}
              className="menu-panel"
              style={positionStyle ?? { visibility: "hidden", top: 0, left: 0 }}
              onKeyDown={handleMenuKeyDown}
            >
              {options.map((option, optionIndex) => {
                const isSelected = optionIndex === selectedIndex;
                const isActive = optionIndex === activeIndex;
                return (
                  <button
                    key={option.value}
                    id={`select-option-${menuId}-${optionIndex}`}
                    type="button"
                    role="option"
                    aria-selected={isSelected}
                    disabled={option.disabled}
                    tabIndex={-1}
                    className={classNames(
                      "menu-panel__item",
                      isActive && "is-active",
                    )}
                    onMouseEnter={() => {
                      if (option.disabled !== true) {
                        setActiveIndex(optionIndex);
                      }
                    }}
                    onClick={() => selectOption(optionIndex)}
                  >
                    <span className="menu-panel__leading" aria-hidden="true">
                      {isSelected ? <Icon name="check" /> : null}
                    </span>
                    <span className="menu-panel__label">{option.label}</span>
                  </button>
                );
              })}
            </div>,
            document.body,
          )
        : null}
    </div>
  );
}
