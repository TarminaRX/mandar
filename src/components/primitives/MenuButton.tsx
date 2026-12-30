import { useRef, useState, type ReactElement } from "react";
import { Button } from "./Button";
import { ContextMenu, type ContextMenuItem } from "./ContextMenu";
import { Icon } from "./Icon";

const MENU_GAP_PX = 6;

export interface MenuButtonProps {
  readonly items: readonly ContextMenuItem[];
  readonly onSelect: (itemId: string) => void;
  readonly ariaLabel: string;
}

interface MenuOrigin {
  readonly x: number;
  readonly y: number;
}

export function MenuButton({ items, onSelect, ariaLabel }: MenuButtonProps): ReactElement {
  const [menuOrigin, setMenuOrigin] = useState<MenuOrigin | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);

  function toggleMenu(): void {
    const triggerElement = triggerRef.current;
    if (menuOrigin !== null || triggerElement === null) {
      setMenuOrigin(null);
      return;
    }
    const triggerRect = triggerElement.getBoundingClientRect();
    setMenuOrigin({ x: triggerRect.left, y: triggerRect.bottom + MENU_GAP_PX });
  }

  return (
    <>
      <Button
        ref={triggerRef}
        aria-label={ariaLabel}
        aria-haspopup="menu"
        aria-expanded={menuOrigin !== null}
        title={ariaLabel}
        leadingIcon={<Icon name="ellipsis" size={18} />}
        onClick={toggleMenu}
      />
      <ContextMenu
        open={menuOrigin !== null}
        x={menuOrigin?.x ?? 0}
        y={menuOrigin?.y ?? 0}
        items={items}
        onSelect={onSelect}
        onClose={() => setMenuOrigin(null)}
        ariaLabel={ariaLabel}
        triggerRef={triggerRef}
      />
    </>
  );
}
