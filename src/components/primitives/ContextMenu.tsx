import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type ReactElement,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";
import { isTauriRuntime } from "../../ipc/client";
import { showNativeMenu, type NativeMenuEntry } from "../../ipc/nativeMenu";
import { useLiquidGlass } from "../glass/LiquidGlassContext";
import { classNames } from "./classNames";
import { WINDOW_EDGE_INSET_PX } from "./useAnchoredPosition";
import { useDismiss } from "./useDismiss";
import "./menuPanel.css";

export interface ContextMenuItemEntry {
  readonly kind: "item";
  readonly id: string;
  readonly label: string;
  readonly tone?: "default" | "destructive";
  readonly disabled?: boolean | undefined;
}

export interface ContextMenuSeparatorEntry {
  readonly kind: "separator";
  readonly id: string;
}

export type ContextMenuItem = ContextMenuItemEntry | ContextMenuSeparatorEntry;

export interface ContextMenuProps {
  readonly open: boolean;
  readonly x: number;
  readonly y: number;
  readonly items: readonly ContextMenuItem[];
  readonly onSelect: (id: string) => void;
  readonly onClose: () => void;
  readonly ariaLabel?: string;
  readonly triggerRef?: RefObject<HTMLElement | null>;
}

interface MenuCoordinates {
  readonly top: number;
  readonly left: number;
}

function findFirstEnabledItemIndex(items: readonly ContextMenuItem[]): number {
  for (let index = 0; index < items.length; index += 1) {
    const item = items[index];
    if (item !== undefined && item.kind === "item" && item.disabled !== true) {
      return index;
    }
  }
  return -1;
}

function findNextEnabledItemIndex(
  items: readonly ContextMenuItem[],
  fromIndex: number,
  step: number,
): number {
  const count = items.length;
  if (count === 0) {
    return -1;
  }

  for (let offset = 1; offset <= count; offset += 1) {
    const candidateIndex = (((fromIndex + step * offset) % count) + count) % count;
    const candidate = items[candidateIndex];
    if (candidate !== undefined && candidate.kind === "item" && candidate.disabled !== true) {
      return candidateIndex;
    }
  }
  return -1;
}

function toNativeMenuEntry(item: ContextMenuItem): NativeMenuEntry {
  if (item.kind === "separator") {
    return { kind: "separator" };
  }
  return { kind: "action", id: item.id, label: item.label, disabled: item.disabled === true };
}

export function ContextMenu(props: ContextMenuProps): ReactElement | null {
  const [nativeMenuFailed, setNativeMenuFailed] = useState(false);
  const usesNativeMenu = useLiquidGlass() && isTauriRuntime() && !nativeMenuFailed;

  if (usesNativeMenu) {
    return <NativeContextMenu {...props} onFailure={() => setNativeMenuFailed(true)} />;
  }
  return <WebContextMenu {...props} />;
}

interface NativeContextMenuProps extends ContextMenuProps {
  readonly onFailure: () => void;
}

function NativeContextMenu({
  open,
  x,
  y,
  items,
  onSelect,
  onClose,
  onFailure,
}: NativeContextMenuProps): null {
  const latestRef = useRef({ items, onSelect, onClose, onFailure });
  latestRef.current = { items, onSelect, onClose, onFailure };

  useEffect(() => {
    if (!open) {
      return;
    }

    // Waiting one tick keeps React's development double-run from opening two menus.
    const openTimer = window.setTimeout(() => {
      // The click can arrive after onClose clears the parent's state, so keep the handler from now.
      const opened = latestRef.current;
      void showNativeMenu({
        x,
        y,
        entries: opened.items.map(toNativeMenuEntry),
        onSelect: opened.onSelect,
      }).then((result) => {
        if (result.ok) {
          latestRef.current.onClose();
        } else {
          latestRef.current.onFailure();
        }
      });
    }, 0);
    return () => {
      window.clearTimeout(openTimer);
    };
  }, [open, x, y]);

  return null;
}

function WebContextMenu({
  open,
  x,
  y,
  items,
  onSelect,
  onClose,
  ariaLabel = "Context menu",
  triggerRef,
}: ContextMenuProps): ReactElement | null {
  const menuRef = useRef<HTMLDivElement | null>(null);
  const wasOpenRef = useRef(false);
  const menuId = useId();
  const [coordinates, setCoordinates] = useState<MenuCoordinates>({ top: y, left: x });
  const [activeIndex, setActiveIndex] = useState(-1);
  const activeItemId =
    open && activeIndex >= 0 ? `context-menu-item-${menuId}-${activeIndex}` : undefined;

  useEffect(() => {
    if (open && !wasOpenRef.current) {
      setActiveIndex(-1);
    }
    wasOpenRef.current = open;
  }, [open]);

  useDismiss(open, onClose, triggerRef === undefined ? [menuRef] : [menuRef, triggerRef]);

  useLayoutEffect(() => {
    if (!open) {
      return;
    }

    const menuElement = menuRef.current;
    if (menuElement === null) {
      setCoordinates({ top: y, left: x });
      return;
    }

    const menuRect = menuElement.getBoundingClientRect();
    const padding = WINDOW_EDGE_INSET_PX;
    const viewportWidth = window.innerWidth;
    const viewportHeight = window.innerHeight;

    const maxLeft = Math.max(padding, viewportWidth - menuRect.width - padding);
    const maxTop = Math.max(padding, viewportHeight - menuRect.height - padding);

    setCoordinates({
      left: Math.min(Math.max(padding, x), maxLeft),
      top: Math.min(Math.max(padding, y), maxTop),
    });
  }, [open, x, y, items]);

  useEffect(() => {
    if (!open) {
      return;
    }
    menuRef.current?.focus();
  }, [open]);

  if (!open) {
    return null;
  }

  function selectItem(itemIndex: number): void {
    const item = items[itemIndex];
    if (item === undefined || item.kind !== "item" || item.disabled === true) {
      return;
    }
    onSelect(item.id);
    onClose();
  }

  function handleKeyDown(event: KeyboardEvent<HTMLDivElement>): void {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setActiveIndex((current) => findNextEnabledItemIndex(items, current, 1));
      return;
    }

    if (event.key === "ArrowUp") {
      event.preventDefault();
      setActiveIndex((current) =>
        findNextEnabledItemIndex(items, current < 0 ? items.length : current, -1),
      );
      return;
    }

    if (event.key === "Home") {
      event.preventDefault();
      setActiveIndex(findFirstEnabledItemIndex(items));
      return;
    }

    if (event.key === "End") {
      event.preventDefault();
      setActiveIndex(findNextEnabledItemIndex(items, items.length, -1));
      return;
    }

    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      selectItem(activeIndex);
    }
  }

  const style: CSSProperties = {
    top: coordinates.top,
    left: coordinates.left,
  };

  return createPortal(
    <div
      ref={menuRef}
      role="menu"
      aria-label={ariaLabel}
      aria-activedescendant={activeItemId}
      tabIndex={-1}
      className="menu-panel"
      style={style}
      onKeyDown={handleKeyDown}
    >
      {items.map((item, itemIndex) => {
        if (item.kind === "separator") {
          return <div key={item.id} role="separator" className="menu-panel__separator" />;
        }

        const isActive = itemIndex === activeIndex;
        return (
          <button
            key={item.id}
            id={`context-menu-item-${menuId}-${itemIndex}`}
            type="button"
            role="menuitem"
            disabled={item.disabled}
            tabIndex={-1}
            className={classNames(
              "menu-panel__item menu-panel__item--flush",
              isActive && "is-active",
              item.tone === "destructive" && "is-destructive",
            )}
            onMouseEnter={() => {
              if (item.disabled !== true) {
                setActiveIndex(itemIndex);
              }
            }}
            onClick={() => selectItem(itemIndex)}
          >
            <span className="menu-panel__label">{item.label}</span>
          </button>
        );
      })}
    </div>,
    document.body,
  );
}
