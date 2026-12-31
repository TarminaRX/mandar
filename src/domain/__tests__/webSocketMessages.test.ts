import { describe, expect, it } from "vitest";
import { asFlowId, type FlowDetail, type FlowSummary } from "../types";
import { formatCurlCommand, formatFlowUrl } from "../httpFormat";
import {
  formatHexDump,
  hasWebSocketMessages,
  isJsonText,
  isWebSocketFlow,
  MAX_HEX_DUMP_BYTES,
} from "../webSocketMessages";

const OPEN_WEBSOCKET: FlowSummary = {
  id: asFlowId(1),
  startedAtMs: 0,
  method: "GET",
  scheme: "wss",
  host: "example.com",
  port: 443,
  path: "/chat",
  query: null,
  protocol: "HTTP/1.1",
  status: 101,
  mimeType: null,
  requestBytes: 0,
  responseBytes: 0,
  ttfbMs: 5,
  totalMs: null,
  autoModified: false,
  manualModified: false,
  dropped: false,
  error: null,
};

describe("WebSocket flows", () => {
  it("only accepted WebSockets have messages", () => {
    expect(hasWebSocketMessages(OPEN_WEBSOCKET)).toBe(true);
    const refused = { ...OPEN_WEBSOCKET, status: 403 };
    expect(isWebSocketFlow(refused)).toBe(true);
    expect(hasWebSocketMessages(refused)).toBe(false);
    expect(isWebSocketFlow({ ...OPEN_WEBSOCKET, scheme: "https" })).toBe(false);
  });

  it("hides the default port and gives curl an address every build understands", () => {
    expect(formatFlowUrl(OPEN_WEBSOCKET)).toBe("wss://example.com/chat");
    const detail: FlowDetail = {
      summary: OPEN_WEBSOCKET,
      requestOriginal: {
        headers: [{ name: "upgrade", value: "websocket" }],
        bodyText: "",
        bodyBase64: "",
        isBinary: false,
        sizeBytes: 0,
      },
      originalStartLine: null,
      requestModified: null,
      responseOriginal: null,
      responseModified: null,
      matchedRuleIds: [],
    };
    expect(formatCurlCommand(detail)).toBe(
      "curl -X GET --http1.1 'https://example.com/chat' -H 'upgrade: websocket'",
    );
  });
});

describe("isJsonText", () => {
  it("accepts objects and arrays only", () => {
    expect(isJsonText(' {"a":1}')).toBe(true);
    expect(isJsonText("[1]")).toBe(true);
    expect(isJsonText("12")).toBe(false);
    expect(isJsonText("{broken")).toBe(false);
  });
});

describe("formatHexDump", () => {
  it("lines up short and full lines", () => {
    const lines = formatHexDump(btoa("0123456789abcdef\u0000\u00ffZ")).split("\n");
    expect(lines).toEqual([
      "00000000  30 31 32 33 34 35 36 37  38 39 61 62 63 64 65 66  0123456789abcdef",
      `00000010  00 ff 5a${" ".repeat(42)}..Z`,
    ]);
  });

  it("stops at the size limit", () => {
    const lines = formatHexDump(btoa("a".repeat(MAX_HEX_DUMP_BYTES + 100))).split("\n");
    expect(lines).toHaveLength(MAX_HEX_DUMP_BYTES / 16);
  });
});
