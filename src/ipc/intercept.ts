import type { Channel } from "@tauri-apps/api/core";
import type {
  AppResult,
  FlowId,
  InterceptDecision,
  InterceptEvent,
} from "../domain/types";
import { createEventChannel, invokeCommand } from "./client";

export interface InterceptSubscription {
  readonly channel: Channel<InterceptEvent>;
}

export function resolveIntercept(
  flowId: FlowId,
  decision: InterceptDecision,
): Promise<AppResult<void>> {
  return invokeCommand<void>("resolve_intercept", { flowId, decision });
}

/** The first event is always a snapshot of what is already paused. */
export async function subscribeIntercepts(
  onEvent: (event: InterceptEvent) => void,
): Promise<AppResult<InterceptSubscription>> {
  const channel = createEventChannel<InterceptEvent>(onEvent);
  const result = await invokeCommand<void>("subscribe_intercepts", { channel });

  if (!result.ok) {
    return result;
  }

  return { ok: true, value: { channel } };
}
