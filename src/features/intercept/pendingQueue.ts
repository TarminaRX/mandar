import type { Direction, FlowId, InterceptEvent, PendingIntercept } from "../../domain/types";
import { assertNever } from "../../domain/types";

/** A flow can pause twice, so its request and its response are separate entries. */
export type PendingKey = `${number}:${Direction}`;

export function pendingKeyFor(pending: {
  readonly flowId: FlowId;
  readonly direction: Direction;
}): PendingKey {
  return `${pending.flowId}:${pending.direction}`;
}

export function removePending(
  queue: readonly PendingIntercept[],
  removedKey: PendingKey,
): readonly PendingIntercept[] {
  return queue.filter((pending) => pendingKeyFor(pending) !== removedKey);
}

export function applyInterceptEvent(
  queue: readonly PendingIntercept[],
  event: InterceptEvent,
): readonly PendingIntercept[] {
  switch (event.kind) {
    case "snapshot":
      return event.pending;
    case "queued": {
      const others = queue.filter((pending) => pending.flowId !== event.intercept.flowId);
      return [...others, event.intercept].sort((first, second) => first.flowId - second.flowId);
    }
    case "resolved":
    case "timedOut":
      return removePending(queue, pendingKeyFor(event));
    default:
      return assertNever(event);
  }
}
