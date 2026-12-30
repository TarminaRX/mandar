import type { ReactElement } from "react";
import { SYMBOL_OUTLINES } from "./symbolOutlines";

interface Glyph {
  readonly canvas: number;
  readonly shape: ReactElement;
}

const SIDEBAR_GLYPHS = {
  sidebar: {
    canvas: 20,
    shape: (
      <g fill="none" stroke="currentColor" strokeWidth={1.5}>
        <rect x="1.75" y="3.75" width="16.5" height="12.5" rx="3.25" />
        <path d="M7.25 3.75v12.5" />
      </g>
    ),
  },
  sidebarSolid: {
    canvas: 20,
    shape: (
      <path
        d="M5 3H15a4 4 0 0 1 4 4V13a4 4 0 0 1-4 4H5a4 4 0 0 1-4-4V7a4 4 0 0 1 4-4ZM8 4.5V15.5H15a2.5 2.5 0 0 0 2.5-2.5V7a2.5 2.5 0 0 0-2.5-2.5Z"
        fillRule="evenodd"
      />
    ),
  },
} as const satisfies Record<string, Glyph>;

type SidebarGlyphName = keyof typeof SIDEBAR_GLYPHS;
type SymbolName = keyof typeof SYMBOL_OUTLINES;

export type IconName = SidebarGlyphName | SymbolName;

function isSidebarGlyphName(name: IconName): name is SidebarGlyphName {
  return name === "sidebar" || name === "sidebarSolid";
}

function resolveGlyph(name: IconName): Glyph {
  if (isSidebarGlyphName(name)) {
    return SIDEBAR_GLYPHS[name];
  }
  const outline = SYMBOL_OUTLINES[name];
  return { canvas: outline.canvas, shape: <path d={outline.pathData} /> };
}

export interface IconProps {
  readonly name: IconName;
  readonly className?: string;
}

export function Icon({ name, className }: IconProps): ReactElement {
  const glyph = resolveGlyph(name);
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={glyph.canvas}
      height={glyph.canvas}
      viewBox={`0 0 ${glyph.canvas} ${glyph.canvas}`}
      fill="currentColor"
      aria-hidden="true"
      focusable="false"
      className={className}
    >
      {glyph.shape}
    </svg>
  );
}
