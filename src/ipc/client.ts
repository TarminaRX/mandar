import { Channel, invoke } from "@tauri-apps/api/core";
import type { AppResult, IpcError } from "../domain/types";

export interface TauriRuntimeWindow extends Window {
  readonly __TAURI_INTERNALS__?: unknown;
  readonly __TAURI__?: unknown;
}

export function isTauriRuntime(): boolean {
  if (typeof window === "undefined") {
    return false;
  }

  const runtimeWindow = window as TauriRuntimeWindow;
  return runtimeWindow.__TAURI_INTERNALS__ !== undefined || runtimeWindow.__TAURI__ !== undefined;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

export function normalizeIpcError(error: unknown): IpcError {
  if (isRecord(error)) {
    const code = error["code"];
    const message = error["message"];
    const details = error["details"];

    if (typeof code === "string" && typeof message === "string") {
      if (typeof details === "string") {
        return { code, message, details };
      }
      return { code, message };
    }
  }

  if (error instanceof Error) {
    return {
      code: "ipc_error",
      message: error.message,
    };
  }

  if (typeof error === "string") {
    return {
      code: "ipc_error",
      message: error,
    };
  }

  return {
    code: "ipc_error",
    message: "An unknown IPC error occurred",
  };
}

export function createIpcError(code: string, message: string, details?: string): IpcError {
  if (details !== undefined) {
    return { code, message, details };
  }
  return { code, message };
}

export async function invokeCommand<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<AppResult<T>> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      error: createIpcError(
        "runtime_unavailable",
        "Tauri runtime is unavailable. Run brpsuite inside the desktop shell.",
      ),
    };
  }

  try {
    const value = args === undefined ? await invoke<T>(command) : await invoke<T>(command, args);
    return { ok: true, value };
  } catch (error) {
    return { ok: false, error: normalizeIpcError(error) };
  }
}

export function createEventChannel<T>(onMessage: (message: T) => void): Channel<T> {
  const channel = new Channel<T>();
  channel.onmessage = onMessage;
  return channel;
}
