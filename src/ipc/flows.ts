import type { Channel } from "@tauri-apps/api/core";
import type {
  AppResult,
  FlowBatchEvent,
  FlowDetail,
  FlowId,
  FlowQuery,
  FlowSummary,
  WebSocketMessageDetail,
  WebSocketMessageId,
  WebSocketMessagePage,
} from "../domain/types";
import { createEventChannel, invokeCommand } from "./client";

export interface FlowSubscription {
  readonly channel: Channel<FlowBatchEvent>;
}

export function queryFlows(query: FlowQuery): Promise<AppResult<readonly FlowSummary[]>> {
  return invokeCommand<readonly FlowSummary[]>("query_flows", { query });
}

export function getFlowDetail(flowId: FlowId): Promise<AppResult<FlowDetail>> {
  return invokeCommand<FlowDetail>("get_flow_detail", { flowId });
}

export function listWebSocketMessages(
  flowId: FlowId,
  after: WebSocketMessageId | null,
): Promise<AppResult<WebSocketMessagePage>> {
  return invokeCommand<WebSocketMessagePage>("list_websocket_messages", { flowId, after });
}

export function getWebSocketMessage(
  messageId: WebSocketMessageId,
): Promise<AppResult<WebSocketMessageDetail>> {
  return invokeCommand<WebSocketMessageDetail>("get_websocket_message", { messageId });
}

export function deleteFlow(flowId: FlowId): Promise<AppResult<boolean>> {
  return invokeCommand<boolean>("delete_flow", { flowId });
}

export function clearHistory(): Promise<AppResult<void>> {
  return invokeCommand<void>("clear_history");
}

export function exportSession(path: string): Promise<AppResult<void>> {
  return invokeCommand<void>("export_session", { path });
}

export function importSession(path: string): Promise<AppResult<void>> {
  return invokeCommand<void>("import_session", { path });
}

export async function subscribeFlows(
  onBatch: (event: FlowBatchEvent) => void,
): Promise<AppResult<FlowSubscription>> {
  const channel = createEventChannel<FlowBatchEvent>(onBatch);
  const result = await invokeCommand<void>("subscribe_flows", { channel });

  if (!result.ok) {
    return result;
  }

  return { ok: true, value: { channel } };
}
