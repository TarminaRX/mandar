import { LogicalPosition } from "@tauri-apps/api/dpi";
import {
  Menu,
  type CheckMenuItemOptions,
  type MenuItemOptions,
  type PredefinedMenuItemOptions,
} from "@tauri-apps/api/menu";
import type { AppResult } from "../domain/types";
import { normalizeIpcError } from "./client";

export type NativeMenuEntry =
  | { readonly kind: "separator" }
  | { readonly kind: "action"; readonly id: string; readonly label: string; readonly disabled: boolean }
  | {
      readonly kind: "choice";
      readonly id: string;
      readonly label: string;
      readonly disabled: boolean;
      readonly checked: boolean;
    };

export interface NativeMenuRequest {
  readonly entries: readonly NativeMenuEntry[];
  readonly x: number;
  readonly y: number;
  readonly onSelect: (entryId: string) => void;
}

type NativeMenuItemOptions = MenuItemOptions | CheckMenuItemOptions | PredefinedMenuItemOptions;

let previousMenu: Menu | null = null;

function buildMenuItem(
  entry: NativeMenuEntry,
  onSelect: (entryId: string) => void,
): NativeMenuItemOptions {
  switch (entry.kind) {
    case "separator":
      return { item: "Separator" };
    case "action":
      return { text: entry.label, enabled: !entry.disabled, action: () => onSelect(entry.id) };
    case "choice":
      return {
        text: entry.label,
        enabled: !entry.disabled,
        checked: entry.checked,
        action: () => onSelect(entry.id),
      };
  }
}

/** Resolves once the menu has closed. `onSelect` can arrive slightly later. */
export async function showNativeMenu(request: NativeMenuRequest): Promise<AppResult<null>> {
  try {
    // A menu stays alive until the next one opens, because closing it now could drop its last click.
    await previousMenu?.close();
    previousMenu = null;

    const menu = await Menu.new({
      items: request.entries.map((entry) => buildMenuItem(entry, request.onSelect)),
    });
    previousMenu = menu;
    await menu.popup(new LogicalPosition(request.x, request.y));
    return { ok: true, value: null };
  } catch (error) {
    return { ok: false, error: normalizeIpcError(error) };
  }
}
