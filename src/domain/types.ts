export type FlowId = number & { readonly __brand: "FlowId" };
export type RuleId = string & { readonly __brand: "RuleId" };
export type WebSocketMessageId = number & { readonly __brand: "WebSocketMessageId" };
export type RepeaterSendId = string & { readonly __brand: "RepeaterSendId" };

export function asFlowId(value: number): FlowId {
  return value as FlowId;
}

export function asRuleId(value: string): RuleId {
  return value as RuleId;
}

export function asRepeaterSendId(value: string): RepeaterSendId {
  return value as RepeaterSendId;
}

export type Direction = "request" | "response";

export type WorkspaceView = "intercept" | "history" | "repeater" | "rules" | "settings";

export type ThemePreference = "system" | "light" | "dark";

export interface HttpHeader {
  readonly name: string;
  readonly value: string;
}

export interface FlowSummary {
  readonly id: FlowId;
  readonly startedAtMs: number;
  readonly method: string;
  readonly scheme: string;
  readonly host: string;
  readonly port: number;
  readonly path: string;
  readonly query: string | null;
  readonly protocol: string;
  readonly status: number | null;
  readonly mimeType: string | null;
  readonly requestBytes: number;
  readonly responseBytes: number;
  readonly ttfbMs: number | null;
  readonly totalMs: number | null;
  readonly autoModified: boolean;
  readonly manualModified: boolean;
  readonly dropped: boolean;
  readonly error: string | null;
}

export interface FlowMessageSnapshot {
  readonly headers: readonly HttpHeader[];
  readonly bodyText: string | null;
  readonly bodyBase64: string;
  readonly isBinary: boolean;
  readonly sizeBytes: number;
}

/** The first lines before any rule or manual edit. `FlowSummary` holds the final ones. */
export interface OriginalStartLine {
  readonly method: string;
  readonly url: string;
  readonly status: number | null;
}

export interface FlowDetail {
  readonly summary: FlowSummary;
  /** Null for flows captured before Mandar kept it. */
  readonly originalStartLine: OriginalStartLine | null;
  readonly requestOriginal: FlowMessageSnapshot;
  readonly requestModified: FlowMessageSnapshot | null;
  readonly responseOriginal: FlowMessageSnapshot | null;
  readonly responseModified: FlowMessageSnapshot | null;
  readonly matchedRuleIds: readonly RuleId[];
}

export type WebSocketSender = "client" | "server";

export type WebSocketMessageKind = "text" | "binary" | "close";

export interface WebSocketMessageSummary {
  readonly id: WebSocketMessageId;
  readonly sender: WebSocketSender;
  readonly kind: WebSocketMessageKind;
  readonly capturedAtMs: number;
  readonly sizeBytes: number;
  readonly preview: string;
}

export interface WebSocketMessagePage {
  readonly messages: readonly WebSocketMessageSummary[];
  readonly hasMore: boolean;
}

export type WebSocketPayload =
  | { readonly kind: "text"; readonly text: string }
  | { readonly kind: "binary"; readonly base64: string };

export interface WebSocketMessageDetail {
  readonly summary: WebSocketMessageSummary;
  readonly payload: WebSocketPayload;
  readonly isTruncated: boolean;
}

export type RepeaterBody =
  | { readonly kind: "text"; readonly text: string }
  | { readonly kind: "binary"; readonly base64: string };

export interface RepeaterRequest {
  readonly method: string;
  readonly url: string;
  readonly headers: readonly HttpHeader[];
  readonly body: RepeaterBody;
}

export interface RepeaterResponse {
  readonly status: number;
  readonly message: FlowMessageSnapshot;
  readonly bodyTruncated: boolean;
  readonly totalMs: number;
}

export interface PendingIntercept {
  readonly flowId: FlowId;
  readonly direction: Direction;
  readonly startedAtMs: number;
  readonly method: string;
  readonly url: string;
  readonly protocol: string;
  readonly status: number | null;
  readonly headers: readonly HttpHeader[];
  readonly bodyText: string | null;
  readonly bodyBase64: string;
  readonly isBinary: boolean;
  readonly bodyTruncated: boolean;
}

export type InterceptDecision =
  | { readonly kind: "forwardOriginal" }
  | {
      readonly kind: "forwardModified";
      readonly method: string | null;
      readonly url: string | null;
      readonly status: number | null;
      readonly headers: readonly HttpHeader[];
      readonly bodyText: string | null;
      readonly bodyBase64: string | null;
    }
  | {
      readonly kind: "forwardAndInterceptResponse";
      readonly method: string | null;
      readonly url: string | null;
      readonly headers: readonly HttpHeader[];
      readonly bodyText: string | null;
      readonly bodyBase64: string | null;
    }
  | { readonly kind: "drop" };

export type ConditionField =
  | "host"
  | "path"
  | "method"
  | "query"
  | "header"
  | "body"
  | "statusCode"
  | "contentType";

export type MatchMode = "exact" | "contains" | "glob" | "regex";

export interface Condition {
  readonly field: ConditionField;
  readonly headerName: string | null;
  readonly matchMode: MatchMode;
  readonly value: string;
  readonly caseSensitive: boolean;
  readonly negate: boolean;
}

export type RuleActionMode = "include" | "exclude";

export type Combinator = "all" | "any";

export interface InterceptRule {
  readonly id: RuleId;
  readonly name: string;
  readonly enabled: boolean;
  readonly sortOrder: number;
  readonly direction: Direction;
  readonly action: RuleActionMode;
  readonly combinator: Combinator;
  readonly conditions: readonly Condition[];
}

export type JsonPatchOp = "set" | "remove";

export type RewriteAction =
  | { readonly kind: "setHeader"; readonly name: string; readonly value: string }
  | { readonly kind: "addHeader"; readonly name: string; readonly value: string }
  | { readonly kind: "removeHeader"; readonly name: string }
  | {
      readonly kind: "replaceInHeader";
      readonly name: string;
      readonly pattern: string;
      readonly replacement: string;
      readonly isRegex: boolean;
    }
  | {
      readonly kind: "rewritePath";
      readonly pattern: string;
      readonly replacement: string;
      readonly isRegex: boolean;
    }
  | { readonly kind: "setQueryParam"; readonly key: string; readonly value: string }
  | { readonly kind: "removeQueryParam"; readonly key: string }
  | {
      readonly kind: "replaceBody";
      readonly pattern: string;
      readonly replacement: string;
      readonly isRegex: boolean;
    }
  | {
      readonly kind: "patchJson";
      readonly pointer: string;
      readonly op: JsonPatchOp;
      readonly valueJson: string | null;
    }
  | { readonly kind: "setStatus"; readonly code: number }
  | {
      readonly kind: "mockResponse";
      readonly status: number;
      readonly headers: readonly HttpHeader[];
      readonly body: string;
    };

export interface RewriteRule {
  readonly id: RuleId;
  readonly name: string;
  readonly enabled: boolean;
  readonly sortOrder: number;
  readonly direction: Direction;
  readonly stopOnMatch: boolean;
  readonly combinator: Combinator;
  readonly conditions: readonly Condition[];
  readonly actions: readonly RewriteAction[];
}

export type ImpersonationProfile = string & { readonly __brand: "ImpersonationProfile" };

export type ImpersonatedBrowser =
  | { readonly kind: "matchClient" }
  | { readonly kind: "profile"; readonly profile: ImpersonationProfile };

export interface ImpersonationConfig {
  readonly enabled: boolean;
  readonly browser: ImpersonatedBrowser;
}

export interface ImpersonationProfileInfo {
  readonly profile: ImpersonationProfile;
  readonly label: string;
}

export interface ProxyConfig {
  readonly listenHost: string;
  readonly listenPort: number;
  readonly maxBodyCaptureBytes: number;
  readonly allowInsecureUpstreamTls: boolean;
  readonly tlsPassthroughHosts: readonly string[];
  readonly interceptEnabled: boolean;
  readonly impersonation: ImpersonationConfig;
}

export interface CaInfo {
  readonly commonName: string;
  readonly fingerprintSha256: string;
  readonly validFromMs: number;
  readonly validToMs: number;
}

export type CaTrust = "trusted" | "notTrusted";

export interface ProxyStatus {
  readonly running: boolean;
  readonly listenHost: string;
  readonly listenPort: number;
  readonly pendingIntercepts: number;
  readonly caInfo: CaInfo | null;
}

export type StatusClass = "2xx" | "3xx" | "4xx" | "5xx";

export interface FlowFilter {
  readonly host: string | null;
  readonly method: string | null;
  readonly statusClass: StatusClass | null;
  readonly search: string | null;
  readonly modifiedOnly: boolean;
}

export interface FlowQuery extends FlowFilter {
  readonly limit: number;
  readonly beforeId: FlowId | null;
}

export interface FlowBatchEvent {
  readonly flows: readonly FlowSummary[];
  readonly cleared: boolean;
}

export type InterceptEvent =
  | { readonly kind: "snapshot"; readonly pending: readonly PendingIntercept[] }
  | { readonly kind: "queued"; readonly intercept: PendingIntercept }
  | { readonly kind: "resolved"; readonly flowId: FlowId; readonly direction: Direction }
  | { readonly kind: "timedOut"; readonly flowId: FlowId; readonly direction: Direction };

export interface RuleTestInput {
  readonly direction: Direction;
  readonly method: string;
  readonly url: string;
  readonly status: number | null;
  readonly headers: readonly HttpHeader[];
  readonly bodyText: string | null;
}

export interface MockResponse {
  readonly status: number;
  readonly headers: readonly HttpHeader[];
  readonly body: string;
}

export interface RuleTestMessage {
  readonly method: string;
  readonly url: string;
  readonly status: number | null;
  readonly headers: readonly HttpHeader[];
  readonly bodyText: string | null;
  readonly mockResponse: MockResponse | null;
}

export interface RuleTestResult {
  readonly interceptMatched: boolean;
  readonly matchedInterceptRuleIds: readonly RuleId[];
  readonly matchedRewriteRuleIds: readonly RuleId[];
  readonly modified: boolean;
  readonly output: RuleTestMessage;
}

export type CaExportFormat = "pem" | "der";

export interface IpcError {
  readonly code: string;
  readonly message: string;
  readonly details?: string | null | undefined;
}

export type AppResult<T, E = IpcError> =
  | { readonly ok: true; readonly value: T }
  | { readonly ok: false; readonly error: E };

export function assertNever(value: never): never {
  throw new Error(`Unexpected value: ${String(value)}`);
}
