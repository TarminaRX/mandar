import {
  findHeaderValue,
  formatFlowUrl,
  formatRawHttpRequest,
  parseRawHttpMessage,
} from "../../domain/httpFormat";
import type {
  AppResult,
  FlowDetail,
  FlowMessageSnapshot,
  HttpHeader,
  RepeaterBody,
  RepeaterRequest,
} from "../../domain/types";

/** The editor only keeps `\n` line breaks and text, so the captured bytes are remembered here. */
export type CapturedBody =
  | { readonly kind: "text"; readonly text: string }
  | { readonly kind: "binary"; readonly base64: string; readonly sizeBytes: number };

export interface RepeaterDraft {
  readonly targetText: string;
  /** The host last taken from the target. A `Host` header that still matches it follows the target. */
  readonly followedHost: string;
  readonly rawText: string;
  readonly capturedBody: CapturedBody | null;
}

export interface PreparedRequest {
  readonly draft: RepeaterDraft;
  readonly request: RepeaterRequest;
}

interface RepeaterTarget {
  readonly origin: string;
  readonly host: string;
  readonly pathAndQuery: string;
}

const TARGET_PATTERN = /^(?:(https?):\/\/)?([^/?#\s@]+)([/?][^\s#]*)?(?:#\S*)?$/i;
const LOCAL_HOST_PATTERN = /^(?:localhost|127\.\d+\.\d+\.\d+|\[::1\])(?::\d+)?$/i;
const PROTOCOL_SUFFIX_PATTERN = /\s+HTTP\/[\d.]+\s*$/;
const REDIRECT_STATUSES: ReadonlySet<number> = new Set([301, 302, 303, 307, 308]);
const BODY_HEADER_NAMES: ReadonlySet<string> = new Set([
  "content-length",
  "content-type",
  "content-encoding",
]);
const CREDENTIAL_HEADER_NAMES: ReadonlySet<string> = new Set(["authorization", "cookie"]);

const BLANK_DRAFT: RepeaterDraft = {
  targetText: "",
  followedHost: "",
  rawText: "GET / HTTP/1.1\nHost: \nUser-Agent: Mandar\nAccept: */*\n\n",
  capturedBody: null,
};

export function createBlankDraft(): RepeaterDraft {
  return BLANK_DRAFT;
}

function withEditorLineBreaks(text: string): string {
  return text.replace(/\r\n?/g, "\n");
}

function parseTarget(targetText: string): RepeaterTarget | null {
  const match = TARGET_PATTERN.exec(targetText.trim());
  const typedHost = match?.[2];
  if (match === null || typedHost === undefined) {
    return null;
  }
  // Other schemes, such as ws://, leave their name here as the host.
  if (typedHost.endsWith(":")) {
    return null;
  }

  const defaultScheme = LOCAL_HOST_PATTERN.test(typedHost) ? "http" : "https";
  const scheme = match[1]?.toLowerCase() ?? defaultScheme;
  // Only the host goes through URL, because URL would rewrite a path such as /a/../b.
  let parsedOrigin: URL;
  try {
    parsedOrigin = new URL(`${scheme}://${typedHost}`);
  } catch {
    return null;
  }

  const typedPath = match[3] ?? "";
  return {
    origin: parsedOrigin.origin,
    host: parsedOrigin.host,
    pathAndQuery: typedPath.startsWith("?") ? `/${typedPath}` : typedPath,
  };
}

function findHeaderBlockEnd(rawText: string): number {
  const boundary = rawText.indexOf("\n\n");
  return boundary === -1 ? rawText.length : boundary;
}

function replaceHeaderValue(rawText: string, name: string, value: string): string {
  const headerBlockEnd = findHeaderBlockEnd(rawText);
  const lines = rawText.slice(0, headerBlockEnd).split("\n");
  const headerPrefix = `${name.toLowerCase()}:`;
  const lineIndex = lines.findIndex(
    (line, index) => index > 0 && line.toLowerCase().startsWith(headerPrefix),
  );
  const line = lines[lineIndex];
  if (line === undefined) {
    return rawText;
  }

  lines[lineIndex] = `${line.slice(0, headerPrefix.length)} ${value}`;
  return lines.join("\n") + rawText.slice(headerBlockEnd);
}

function replaceRequestPath(rawText: string, pathAndQuery: string): string {
  const firstLineEnd = rawText.indexOf("\n");
  const startLineEnd = firstLineEnd === -1 ? rawText.length : firstLineEnd;
  const startLine = rawText.slice(0, startLineEnd);
  const nextStartLine = startLine.replace(
    /^(\S+)\s+\S+/,
    (_match, method: string) => `${method} ${pathAndQuery}`,
  );
  return nextStartLine + rawText.slice(startLineEnd);
}

function readHostHeader(rawText: string): string | null {
  const headerLines = rawText.slice(0, findHeaderBlockEnd(rawText)).split("\n").slice(1);
  const hostLine = headerLines.find((line) => line.toLowerCase().startsWith("host:"));
  return hostLine === undefined ? null : hostLine.slice("host:".length).trim();
}

/** Moves a pasted path into the request line and keeps an untouched `Host` header in step. */
export function commitTarget(draft: RepeaterDraft): RepeaterDraft {
  const target = parseTarget(draft.targetText);
  if (target === null) {
    return draft;
  }

  let rawText = draft.rawText;
  const hostHeader = readHostHeader(rawText);
  if (hostHeader === "" || hostHeader === draft.followedHost) {
    rawText = replaceHeaderValue(rawText, "host", target.host);
  }
  if (target.pathAndQuery !== "") {
    rawText = replaceRequestPath(rawText, target.pathAndQuery);
  }

  if (
    rawText === draft.rawText &&
    draft.targetText === target.origin &&
    draft.followedHost === target.host
  ) {
    return draft;
  }
  return { ...draft, targetText: target.origin, followedHost: target.host, rawText };
}

function resolveBody(
  capturedBody: CapturedBody | null,
  editedBody: string,
  headers: readonly HttpHeader[],
): RepeaterBody {
  if (capturedBody?.kind === "binary" && editedBody === "") {
    return { kind: "binary", base64: capturedBody.base64 };
  }

  const capturedText = capturedBody?.kind === "text" ? capturedBody.text : "";
  if (editedBody === withEditorLineBreaks(capturedText)) {
    return { kind: "text", text: capturedText };
  }

  // Multipart parts end in \r\n, and servers reject them without it.
  const contentType = findHeaderValue(headers, "content-type")?.toLowerCase() ?? "";
  const usesCrlf = capturedText.includes("\r\n") || contentType.startsWith("multipart/");
  return { kind: "text", text: usesCrlf ? editedBody.replace(/\n/g, "\r\n") : editedBody };
}

function measureBody(body: RepeaterBody, capturedBody: CapturedBody | null): number {
  if (body.kind === "text") {
    return new TextEncoder().encode(body.text).length;
  }
  return capturedBody?.kind === "binary" ? capturedBody.sizeBytes : 0;
}

export function prepareRequest(editedDraft: RepeaterDraft): AppResult<PreparedRequest, string> {
  const draft = commitTarget(editedDraft);
  const target = parseTarget(draft.targetText);
  if (target === null) {
    return { ok: false, error: "Enter an address such as https://example.com" };
  }

  const parsedMessage = parseRawHttpMessage(draft.rawText);
  if (!parsedMessage.ok) {
    return parsedMessage;
  }
  const { method, target: path, headers, body: editedBody } = parsedMessage.value;
  if (method === null || path === null) {
    return { ok: false, error: "The first line must be a request, such as GET / HTTP/1.1" };
  }
  if (!path.startsWith("/")) {
    return { ok: false, error: "The path must start with /" };
  }

  const body = resolveBody(draft.capturedBody, editedBody, headers);
  const contentLength = String(measureBody(body, draft.capturedBody));
  return {
    ok: true,
    value: {
      draft: {
        ...draft,
        rawText: replaceHeaderValue(draft.rawText, "content-length", contentLength),
      },
      request: { method, url: `${target.origin}${path}`, headers, body },
    },
  };
}

function captureBody(snapshot: FlowMessageSnapshot): CapturedBody | null {
  if (snapshot.isBinary) {
    return { kind: "binary", base64: snapshot.bodyBase64, sizeBytes: snapshot.sizeBytes };
  }
  if (snapshot.bodyText === null || snapshot.bodyText === "") {
    return null;
  }
  return { kind: "text", text: snapshot.bodyText };
}

function buildCapturedHeaders(
  snapshot: FlowMessageSnapshot,
  capturedBody: CapturedBody | null,
  host: string,
): HttpHeader[] {
  const headers = snapshot.headers.filter((header) => {
    const lowerName = header.name.toLowerCase();
    // The body text is already decompressed, so this header would misdescribe it.
    const isStaleEncoding = lowerName === "content-encoding" && capturedBody?.kind === "text";
    return lowerName !== "proxy-connection" && !isStaleEncoding;
  });
  if (findHeaderValue(headers, "host") === null) {
    headers.unshift({ name: "Host", value: host });
  }
  return headers;
}

/** Starts from the request the server received, after any rule or manual edit. */
export function buildDraftFromFlow(detail: FlowDetail): AppResult<RepeaterDraft, string> {
  const flowUrl = formatFlowUrl(detail.summary);
  const target = parseTarget(flowUrl);
  if (target === null) {
    return { ok: false, error: `Repeater cannot send to ${flowUrl}` };
  }

  const snapshot = detail.requestModified ?? detail.requestOriginal;
  const capturedBody = captureBody(snapshot);
  const rawText = formatRawHttpRequest({
    method: detail.summary.method,
    url: target.pathAndQuery,
    protocol: detail.summary.protocol,
    headers: buildCapturedHeaders(snapshot, capturedBody, target.host),
    body: capturedBody?.kind === "text" ? capturedBody.text : "",
  });

  return {
    ok: true,
    value: {
      targetText: target.origin,
      followedHost: target.host,
      rawText: withEditorLineBreaks(rawText),
      capturedBody,
    },
  };
}

export function readProtocol(draft: RepeaterDraft): string {
  const startLine = draft.rawText.split("\n", 1)[0] ?? "";
  return PROTOCOL_SUFFIX_PATTERN.exec(startLine)?.[0].trim() ?? "HTTP/1.1";
}

function resolveRedirectMethod(status: number, method: string): string {
  const switchesToGet =
    (status === 303 && method !== "HEAD") ||
    ((status === 301 || status === 302) && method === "POST");
  return switchesToGet ? "GET" : method;
}

function resolveRedirectUrl(location: string, requestUrl: string): URL | null {
  try {
    const redirectUrl = new URL(location, requestUrl);
    const isWebAddress = redirectUrl.protocol === "http:" || redirectUrl.protocol === "https:";
    return isWebAddress ? redirectUrl : null;
  } catch {
    return null;
  }
}

/** Null when the response is not a redirect Repeater can follow. */
export function buildRedirectDraft(
  sentDraft: RepeaterDraft,
  status: number,
  responseHeaders: readonly HttpHeader[],
): RepeaterDraft | null {
  const location = findHeaderValue(responseHeaders, "location");
  if (!REDIRECT_STATUSES.has(status) || location === null) {
    return null;
  }

  const sent = prepareRequest(sentDraft);
  if (!sent.ok) {
    return null;
  }
  const { request } = sent.value;
  const redirectUrl = resolveRedirectUrl(location, request.url);
  if (redirectUrl === null) {
    return null;
  }

  const method = resolveRedirectMethod(status, request.method);
  const keepsBody = method === request.method;
  const staysOnOrigin = redirectUrl.origin === new URL(request.url).origin;
  const headers: HttpHeader[] = [];
  for (const header of request.headers) {
    const lowerName = header.name.toLowerCase();
    if (!keepsBody && BODY_HEADER_NAMES.has(lowerName)) {
      continue;
    }
    if (!staysOnOrigin && CREDENTIAL_HEADER_NAMES.has(lowerName)) {
      continue;
    }
    const followsTarget = !staysOnOrigin && lowerName === "host";
    headers.push(followsTarget ? { name: header.name, value: redirectUrl.host } : header);
  }

  const keptText = keepsBody && request.body.kind === "text" ? request.body.text : "";
  const keptBinary =
    keepsBody && request.body.kind === "binary" ? sentDraft.capturedBody : null;
  const rawText = formatRawHttpRequest({
    method,
    url: `${redirectUrl.pathname}${redirectUrl.search}`,
    protocol: readProtocol(sentDraft),
    headers,
    body: keptText,
  });

  return {
    targetText: redirectUrl.origin,
    followedHost: redirectUrl.host,
    rawText: withEditorLineBreaks(rawText),
    capturedBody: keptText === "" ? keptBinary : { kind: "text", text: keptText },
  };
}

export function describeDraft(draft: RepeaterDraft): string {
  if (draft.targetText.trim() === "") {
    return "New Request";
  }
  const startLine = draft.rawText.split("\n", 1)[0] ?? "";
  const label = startLine.replace(PROTOCOL_SUFFIX_PATTERN, "").trim();
  return label === "" ? "Untitled" : label;
}

/** Null unless a captured binary body will be sent, which happens while no text replaces it. */
export function findUnseenBodySize(draft: RepeaterDraft): number | null {
  if (draft.capturedBody?.kind !== "binary") {
    return null;
  }
  const bodyStart = findHeaderBlockEnd(draft.rawText) + 2;
  return draft.rawText.length > bodyStart ? null : draft.capturedBody.sizeBytes;
}
