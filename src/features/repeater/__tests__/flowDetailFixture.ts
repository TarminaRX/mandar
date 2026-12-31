import {
  asFlowId,
  type FlowDetail,
  type FlowMessageSnapshot,
  type FlowSummary,
} from "../../../domain/types";

export function makeSnapshot(overrides: Partial<FlowMessageSnapshot> = {}): FlowMessageSnapshot {
  return {
    headers: [{ name: "Host", value: "api.example.com" }],
    bodyText: "",
    bodyBase64: "",
    isBinary: false,
    sizeBytes: 0,
    ...overrides,
  };
}

export function makeFlowDetail(
  request: Partial<FlowMessageSnapshot> = {},
  summary: Partial<FlowSummary> = {},
): FlowDetail {
  return {
    summary: {
      id: asFlowId(1),
      startedAtMs: 0,
      method: "GET",
      scheme: "https",
      host: "api.example.com",
      port: 443,
      path: "/users",
      query: "page=2",
      protocol: "HTTP/1.1",
      status: 200,
      mimeType: null,
      requestBytes: 0,
      responseBytes: 0,
      ttfbMs: null,
      totalMs: null,
      autoModified: false,
      manualModified: false,
      dropped: false,
      error: null,
      ...summary,
    },
    originalStartLine: null,
    requestOriginal: makeSnapshot(request),
    requestModified: null,
    responseOriginal: null,
    responseModified: null,
    matchedRuleIds: [],
  };
}
