import { createContext, useContext } from "react";

export const LiquidGlassContext = createContext(false);

export function useLiquidGlass(): boolean {
  return useContext(LiquidGlassContext);
}
