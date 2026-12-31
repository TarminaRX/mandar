import type {
  AppResult,
  RepeaterRequest,
  RepeaterResponse,
  RepeaterSendId,
} from "../domain/types";
import { invokeCommand } from "./client";

export function sendRepeaterRequest(
  sendId: RepeaterSendId,
  request: RepeaterRequest,
): Promise<AppResult<RepeaterResponse>> {
  return invokeCommand<RepeaterResponse>("send_repeater_request", { sendId, request });
}

export function cancelRepeaterRequest(sendId: RepeaterSendId): Promise<AppResult<void>> {
  return invokeCommand<void>("cancel_repeater_request", { sendId });
}
