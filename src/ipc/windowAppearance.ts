import { Effect, getCurrentWindow } from "@tauri-apps/api/window";
import type { AppResult, ThemePreference } from "../domain/types";
import { isTauriRuntime, normalizeIpcError } from "./client";

export async function applyWindowTheme(theme: ThemePreference): Promise<AppResult<null>> {
  if (!isTauriRuntime()) {
    return { ok: true, value: null };
  }

  try {
    await getCurrentWindow().setTheme(theme === "system" ? null : theme);
    return { ok: true, value: null };
  } catch (error) {
    return { ok: false, error: normalizeIpcError(error) };
  }
}

export async function applyWindowGlass(enabled: boolean): Promise<AppResult<null>> {
  if (!isTauriRuntime()) {
    return { ok: true, value: null };
  }

  try {
    if (enabled) {
      // Tauri uses the second material on macOS 15 and older, which has no Liquid Glass.
      await getCurrentWindow().setEffects({
        effects: [Effect.LiquidGlassRegular, Effect.UnderWindowBackground],
      });
    } else {
      await getCurrentWindow().clearEffects();
    }
    return { ok: true, value: null };
  } catch (error) {
    return { ok: false, error: normalizeIpcError(error) };
  }
}
