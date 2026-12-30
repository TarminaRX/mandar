import { useLayoutEffect, useState, type CSSProperties, type ReactElement, type ReactNode } from "react";
import { GlassLens } from "./GlassLens";
import { useLiquidGlass } from "./LiquidGlassContext";
import "./MenuLens.css";

export interface MenuLensProps {
  readonly activeItemId: string | undefined;
  /** A copy of every menu row, laid out exactly like the real ones. */
  readonly children: ReactNode;
}

interface ItemFrame {
  readonly top: number;
  readonly left: number;
  readonly width: number;
  readonly height: number;
}

const LENS_RADIUS_PX = 7;
const LENS_DEPTH_PX = 6;
const LENS_REFRACTION_PX = 6;

function measureItemFrame(itemId: string): ItemFrame | null {
  const itemElement = document.getElementById(itemId);
  if (itemElement === null) {
    return null;
  }
  return {
    top: itemElement.offsetTop,
    left: itemElement.offsetLeft,
    width: itemElement.offsetWidth,
    height: itemElement.offsetHeight,
  };
}

export function MenuLens({ activeItemId, children }: MenuLensProps): ReactElement | null {
  const liquidGlass = useLiquidGlass();
  const [itemFrame, setItemFrame] = useState<ItemFrame | null>(null);

  useLayoutEffect(() => {
    if (!liquidGlass || activeItemId === undefined) {
      setItemFrame(null);
      return;
    }
    setItemFrame(measureItemFrame(activeItemId));
  }, [activeItemId, liquidGlass]);

  if (itemFrame === null) {
    return null;
  }

  const lensStyle = {
    "--menu-lens-top": `${itemFrame.top}px`,
    "--menu-lens-left": `${itemFrame.left}px`,
    width: itemFrame.width,
    height: itemFrame.height,
  } as CSSProperties;

  return (
    <GlassLens
      className="menu-lens"
      style={lensStyle}
      width={itemFrame.width}
      height={itemFrame.height}
      radius={LENS_RADIUS_PX}
      depth={LENS_DEPTH_PX}
      refraction={LENS_REFRACTION_PX}
      dispersion={0}
    >
      <span className="menu-lens__rows" style={{ width: itemFrame.width }}>
        {children}
      </span>
    </GlassLens>
  );
}
