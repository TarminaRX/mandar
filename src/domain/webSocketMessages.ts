import type { FlowSummary, WebSocketMessageKind, WebSocketSender } from "./types";

const SWITCHING_PROTOCOLS = 101;
const HEX_DUMP_BYTES_PER_LINE = 16;
const HEX_DUMP_GROUP_LENGTH = 8;

export const MAX_HEX_DUMP_BYTES = 64 * 1024;

export const WEBSOCKET_SENDER_LABELS: Readonly<Record<WebSocketSender, string>> = {
  client: "Sent",
  server: "Received",
};

export const WEBSOCKET_KIND_LABELS: Readonly<Record<WebSocketMessageKind, string>> = {
  text: "Text",
  binary: "Binary",
  close: "Close",
};

export function isWebSocketFlow(flow: FlowSummary): boolean {
  return flow.scheme === "ws" || flow.scheme === "wss";
}

export function hasWebSocketMessages(flow: FlowSummary): boolean {
  return isWebSocketFlow(flow) && flow.status === SWITCHING_PROTOCOLS;
}

export function formatMessageCount(messageCount: number): string {
  return messageCount === 1 ? "1 message" : `${messageCount} messages`;
}

export function formatClockTime(timestampMs: number): string {
  const time = new Date(timestampMs);
  const hours = String(time.getHours()).padStart(2, "0");
  const minutes = String(time.getMinutes()).padStart(2, "0");
  const seconds = String(time.getSeconds()).padStart(2, "0");
  const milliseconds = String(time.getMilliseconds()).padStart(3, "0");
  return `${hours}:${minutes}:${seconds}.${milliseconds}`;
}

export function isJsonText(text: string): boolean {
  const firstCharacter = text.trimStart().charAt(0);
  if (firstCharacter !== "{" && firstCharacter !== "[") {
    return false;
  }
  try {
    JSON.parse(text);
    return true;
  } catch {
    return false;
  }
}

function formatHexDumpLine(offset: number, lineBytes: Uint8Array): string {
  const hexBytes = Array.from(lineBytes, (byte) => byte.toString(16).padStart(2, "0"));
  const firstGroup = hexBytes.slice(0, HEX_DUMP_GROUP_LENGTH).join(" ");
  const secondGroup = hexBytes.slice(HEX_DUMP_GROUP_LENGTH).join(" ");
  const groupWidth = HEX_DUMP_GROUP_LENGTH * 3 - 1;
  const hexColumns = `${firstGroup.padEnd(groupWidth)}  ${secondGroup.padEnd(groupWidth)}`;

  const printableText = Array.from(lineBytes, (byte) =>
    byte >= 0x20 && byte < 0x7f ? String.fromCharCode(byte) : ".",
  ).join("");
  return `${offset.toString(16).padStart(8, "0")}  ${hexColumns}  ${printableText}`;
}

export function formatHexDump(base64: string): string {
  const base64Limit = Math.ceil(MAX_HEX_DUMP_BYTES / 3) * 4;
  const binaryText = atob(base64.slice(0, base64Limit));
  const bytes = Uint8Array.from(binaryText, (character) => character.charCodeAt(0)).subarray(
    0,
    MAX_HEX_DUMP_BYTES,
  );

  const lines: string[] = [];
  for (let offset = 0; offset < bytes.length; offset += HEX_DUMP_BYTES_PER_LINE) {
    lines.push(formatHexDumpLine(offset, bytes.subarray(offset, offset + HEX_DUMP_BYTES_PER_LINE)));
  }
  return lines.join("\n");
}
