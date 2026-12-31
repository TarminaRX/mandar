import { isWebSocketFlow } from "./webSocketMessages";
import type {
  AppResult,
  FlowDetail,
  FlowMessageSnapshot,
  FlowSummary,
  HttpHeader,
  StatusClass,
} from "./types";

export interface RawHttpRequestInput {
  readonly method: string;
  readonly url: string;
  readonly protocol: string;
  readonly headers: readonly HttpHeader[];
  readonly body: string;
}

export interface RawHttpResponseInput {
  readonly protocol: string;
  readonly status: number;
  readonly statusText: string;
  readonly headers: readonly HttpHeader[];
  readonly body: string;
}

export interface ParsedRawHttp {
  readonly kind: "request" | "response";
  readonly startLine: string;
  readonly method: string | null;
  readonly target: string | null;
  readonly protocol: string;
  readonly status: number | null;
  readonly statusText: string | null;
  readonly headers: readonly HttpHeader[];
  readonly body: string;
}

export type DiffLineKind = "equal" | "added" | "removed";

export interface DiffLine {
  readonly kind: DiffLineKind;
  readonly text: string;
  readonly originalLineNumber: number | null;
  readonly modifiedLineNumber: number | null;
}

const REQUEST_START_LINE_PATTERN = /^([A-Z][A-Z0-9_-]*) (\S+) (HTTP\/[\d.]+)$/;
const RESPONSE_START_LINE_PATTERN = /^(HTTP\/[\d.]+) (\d{3})(?: (.*))?$/;
const HEADER_NAME_PATTERN = /^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/;

/** Reads the text itself, because `URL` would rewrite a path such as /a/../b. */
export function extractRequestTarget(url: string): string {
  const target = /^[a-z][a-z0-9+.-]*:\/\/[^/?#]*([^#]*)/i.exec(url)?.[1];
  if (target === undefined) {
    return url;
  }
  return target.startsWith("/") ? target : `/${target}`;
}

/** The editor only keeps `\n` line breaks. */
export function withEditorLineBreaks(text: string): string {
  return text.replace(/\r\n?/g, "\n");
}

export function restoreLineBreaks(
  editedText: string,
  capturedText: string,
  headers: readonly HttpHeader[],
): string {
  const editorText = withEditorLineBreaks(editedText);
  if (editorText === withEditorLineBreaks(capturedText)) {
    return capturedText;
  }

  // Multipart parts end in \r\n, and servers reject them without it.
  const contentType = findHeaderValue(headers, "content-type")?.toLowerCase() ?? "";
  const usesCrlf = capturedText.includes("\r\n") || contentType.startsWith("multipart/");
  return usesCrlf ? editorText.replace(/\n/g, "\r\n") : editorText;
}

function serializeHeaders(headers: readonly HttpHeader[]): string[] {
  return headers.map((header) => `${header.name}: ${header.value}`);
}

export function formatRawHttpRequest(request: RawHttpRequestInput): string {
  const protocol = request.protocol.trim() === "" ? "HTTP/1.1" : request.protocol;
  const target = extractRequestTarget(request.url);
  const startLine = `${request.method.toUpperCase()} ${target} ${protocol}`;
  const lines = [startLine, ...serializeHeaders(request.headers)];

  if (request.body.length === 0) {
    return `${lines.join("\r\n")}\r\n\r\n`;
  }

  return `${lines.join("\r\n")}\r\n\r\n${request.body}`;
}

export function formatRawHttpResponse(response: RawHttpResponseInput): string {
  const protocol = response.protocol.trim() === "" ? "HTTP/1.1" : response.protocol;
  const statusSuffix = response.statusText.trim() === "" ? "" : ` ${response.statusText.trim()}`;
  const startLine = `${protocol} ${response.status}${statusSuffix}`;
  const lines = [startLine, ...serializeHeaders(response.headers)];

  if (response.body.length === 0) {
    return `${lines.join("\r\n")}\r\n\r\n`;
  }

  return `${lines.join("\r\n")}\r\n\r\n${response.body}`;
}

function findHeaderBodyBoundary(raw: string): { headerBlock: string; body: string } | null {
  const crlfBoundary = raw.indexOf("\r\n\r\n");
  const lfBoundary = raw.indexOf("\n\n");

  if (crlfBoundary === -1 && lfBoundary === -1) {
    return null;
  }

  if (crlfBoundary !== -1 && (lfBoundary === -1 || crlfBoundary < lfBoundary)) {
    return {
      headerBlock: raw.slice(0, crlfBoundary),
      body: raw.slice(crlfBoundary + 4),
    };
  }

  return {
    headerBlock: raw.slice(0, lfBoundary),
    body: raw.slice(lfBoundary + 2),
  };
}

function parseHeaderLines(lines: readonly string[]): AppResult<HttpHeader[], string> {
  const headers: HttpHeader[] = [];

  for (const line of lines) {
    if (line.length === 0) {
      continue;
    }

    const separatorIndex = line.indexOf(":");
    if (separatorIndex <= 0) {
      return {
        ok: false,
        error: `Invalid header line: ${line}`,
      };
    }

    const name = line.slice(0, separatorIndex).trim();
    const value = line.slice(separatorIndex + 1).trim();

    if (!HEADER_NAME_PATTERN.test(name)) {
      return {
        ok: false,
        error: `Invalid header name: ${name}`,
      };
    }

    headers.push({ name, value });
  }

  return { ok: true, value: headers };
}

export function parseRawHttpMessage(raw: string): AppResult<ParsedRawHttp, string> {
  if (raw.trim().length === 0) {
    return { ok: false, error: "Message is empty" };
  }

  const boundary = findHeaderBodyBoundary(raw);
  const headerBlock = boundary === null ? raw : boundary.headerBlock;
  const body = boundary === null ? "" : boundary.body;
  const rawLines = headerBlock.split(/\r?\n/);
  const startLine = rawLines[0];

  if (startLine === undefined || startLine.length === 0) {
    return { ok: false, error: "Message is missing a start line" };
  }

  const headerLines = rawLines.slice(1);
  const parsedHeaders = parseHeaderLines(headerLines);
  if (!parsedHeaders.ok) {
    return parsedHeaders;
  }

  const requestMatch = REQUEST_START_LINE_PATTERN.exec(startLine);
  if (requestMatch !== null) {
    const method = requestMatch[1];
    const target = requestMatch[2];
    const protocol = requestMatch[3];

    if (method === undefined || target === undefined || protocol === undefined) {
      return { ok: false, error: "Malformed request start line" };
    }

    return {
      ok: true,
      value: {
        kind: "request",
        startLine,
        method,
        target,
        protocol,
        status: null,
        statusText: null,
        headers: parsedHeaders.value,
        body,
      },
    };
  }

  const responseMatch = RESPONSE_START_LINE_PATTERN.exec(startLine);
  if (responseMatch !== null) {
    const protocol = responseMatch[1];
    const statusTextValue = responseMatch[2];
    const reasonPhrase = responseMatch[3];

    if (protocol === undefined || statusTextValue === undefined) {
      return { ok: false, error: "Malformed response status line" };
    }

    const status = Number.parseInt(statusTextValue, 10);
    if (!Number.isInteger(status) || status < 100 || status > 599) {
      return { ok: false, error: `Invalid status code: ${statusTextValue}` };
    }

    return {
      ok: true,
      value: {
        kind: "response",
        startLine,
        method: null,
        target: null,
        protocol,
        status,
        statusText: reasonPhrase ?? "",
        headers: parsedHeaders.value,
        body,
      },
    };
  }

  return {
    ok: false,
    error: "Start line must be a valid HTTP request line or status line",
  };
}

function extractMediaType(contentType: string | null): string | null {
  if (contentType === null) {
    return null;
  }

  const primary = contentType.split(";")[0]?.trim().toLowerCase() ?? "";
  if (primary.length === 0) {
    return null;
  }

  return primary;
}

const JSON_WHITESPACE: ReadonlySet<string> = new Set([" ", "\n", "\r", "\t"]);

function findJsonStringEnd(json: string, openingQuote: number): number {
  let index = openingQuote + 1;
  while (index < json.length && json[index] !== '"') {
    index += json[index] === "\\" ? 2 : 1;
  }
  return index + 1;
}

/** Only moves whitespace, because rebuilding parsed values would round large numbers. */
function indentJson(validJson: string): string {
  const pieces: string[] = [];
  let depth = 0;
  let isAfterOpening = false;
  let index = 0;

  function startLine(): void {
    pieces.push("\n", "  ".repeat(depth));
  }

  while (index < validJson.length) {
    const character = validJson[index] ?? "";
    if (JSON_WHITESPACE.has(character)) {
      index += 1;
      continue;
    }

    const isClosing = character === "}" || character === "]";
    if (isClosing) {
      depth -= 1;
    }
    if (isClosing !== isAfterOpening) {
      startLine();
    }
    isAfterOpening = false;

    if (character === '"') {
      const stringEnd = findJsonStringEnd(validJson, index);
      pieces.push(validJson.slice(index, stringEnd));
      index = stringEnd;
      continue;
    }

    pieces.push(character);
    index += 1;
    if (character === "{" || character === "[") {
      depth += 1;
      isAfterOpening = true;
    } else if (character === ",") {
      startLine();
    } else if (character === ":") {
      pieces.push(" ");
    }
  }

  return pieces.join("");
}

function prettyFormatJson(bodyText: string): string {
  try {
    JSON.parse(bodyText);
  } catch {
    return bodyText;
  }
  return indentJson(bodyText);
}

function isJsonMediaType(mediaType: string | null): boolean {
  return (
    mediaType === "application/json" ||
    mediaType === "text/json" ||
    (mediaType !== null && mediaType.endsWith("+json"))
  );
}

/** Other formats change meaning when reformatted, so their pretty version is only for reading. */
export function isSafeToSendPretty(contentType: string | null): boolean {
  return isJsonMediaType(extractMediaType(contentType));
}

const VOID_HTML_TAGS = new Set([
  "area",
  "base",
  "br",
  "col",
  "embed",
  "hr",
  "img",
  "input",
  "link",
  "meta",
  "param",
  "source",
  "track",
  "wbr",
]);

function formatMarkupTokens(bodyText: string): string {
  const trimmed = bodyText.trim();
  if (!trimmed.startsWith("<")) {
    return bodyText;
  }

  const tokens = trimmed.replace(/>\s+</g, "><").split(/(<[^>]+>)/g);
  const lines: string[] = [];
  let depth = 0;

  for (const rawToken of tokens) {
    const token = rawToken.trim();
    if (token.length === 0) {
      continue;
    }

    if (!token.startsWith("<")) {
      const indent = "  ".repeat(depth);
      lines.push(`${indent}${token}`);
      continue;
    }

    const isComment = token.startsWith("<!--");
    const isClosingTag = token.startsWith("</");
    const isDeclaration = token.startsWith("<!") || token.startsWith("<?");
    const isSelfClosing = token.endsWith("/>");
    const tagNameMatch = /^<\/?([A-Za-z][A-Za-z0-9:-]*)/.exec(token);
    const tagName = tagNameMatch?.[1]?.toLowerCase() ?? "";
    const isVoidTag = VOID_HTML_TAGS.has(tagName);

    if (isClosingTag) {
      depth = Math.max(0, depth - 1);
      lines.push(`${"  ".repeat(depth)}${token}`);
      continue;
    }

    const indent = "  ".repeat(depth);
    lines.push(`${indent}${token}`);

    if (!isComment && !isDeclaration && !isSelfClosing && !isVoidTag) {
      depth += 1;
    }
  }

  return lines.join("\n");
}

function prettyFormatFormUrlEncoded(bodyText: string): string {
  const pairs = bodyText.split("&");
  if (pairs.length === 0) {
    return bodyText;
  }

  return pairs.join("\n");
}

export function prettyFormatBody(bodyText: string, contentType: string | null): string {
  if (bodyText.length === 0) {
    return "";
  }

  const mediaType = extractMediaType(contentType);
  const trimmed = bodyText.trim();

  if (isJsonMediaType(mediaType)) {
    return prettyFormatJson(bodyText);
  }

  if (
    (mediaType === "application/xml" ||
      mediaType === "text/xml" ||
      mediaType === "text/html" ||
      mediaType === "application/xhtml+xml") &&
    trimmed.startsWith("<")
  ) {
    return formatMarkupTokens(bodyText);
  }

  if (mediaType === "application/x-www-form-urlencoded") {
    return prettyFormatFormUrlEncoded(bodyText);
  }

  if (mediaType !== null && (mediaType.endsWith("+xml") || mediaType === "image/svg+xml")) {
    return formatMarkupTokens(bodyText);
  }

  return bodyText;
}

export function formatByteSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "0 B";
  }

  if (bytes < 1024) {
    return `${Math.round(bytes)} B`;
  }

  const kilobytes = bytes / 1024;
  if (kilobytes < 1024) {
    return `${formatDecimal(kilobytes)} KB`;
  }

  const megabytes = kilobytes / 1024;
  if (megabytes < 1024) {
    return `${formatDecimal(megabytes)} MB`;
  }

  const gigabytes = megabytes / 1024;
  return `${formatDecimal(gigabytes)} GB`;
}

function formatDecimal(value: number): string {
  return value.toFixed(1).replace(/\.0$/, "");
}

export function formatDurationMs(ms: number | null): string {
  if (ms === null || !Number.isFinite(ms) || ms < 0) {
    return "-";
  }

  if (ms < 1000) {
    return `${Math.round(ms)} ms`;
  }

  if (ms < 60_000) {
    const seconds = ms / 1000;
    const formatted = seconds.toFixed(2).replace(/\.?0+$/, "");
    return `${formatted} s`;
  }

  const totalSeconds = Math.round(ms / 1000);
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return `${minutes}m ${seconds}s`;
}

const DEFAULT_SCHEME_PORTS: Readonly<Record<string, number>> = {
  http: 80,
  https: 443,
  ws: 80,
  wss: 443,
};

export function formatFlowUrl(summary: FlowSummary): string {
  const scheme = summary.scheme.trim().length > 0 ? summary.scheme.trim() : "http";
  const defaultPort = DEFAULT_SCHEME_PORTS[scheme.toLowerCase()];
  const portSuffix = defaultPort === summary.port ? "" : `:${summary.port}`;
  const rawPath = summary.path.length > 0 ? summary.path : "/";
  const pathSegment = rawPath.startsWith("/") ? rawPath : `/${rawPath}`;
  const querySegment =
    summary.query !== null && summary.query.length > 0 ? `?${summary.query}` : "";

  return `${scheme}://${summary.host}${portSuffix}${pathSegment}${querySegment}`;
}

export function resolveSnapshotBodyText(snapshot: FlowMessageSnapshot): string {
  if (snapshot.isBinary) {
    return "";
  }
  return snapshot.bodyText ?? "";
}

function quoteShellArgument(value: string): string {
  return `'${value.replace(/'/g, "'\\''")}'`;
}

/** Repeats the request the server received, after any rule or manual edit. */
export function formatCurlCommand(detail: FlowDetail): string {
  const summary = detail.summary;
  const requestSnapshot = detail.requestModified ?? detail.requestOriginal;
  const requestBodyText = resolveSnapshotBodyText(requestSnapshot);
  const flowUrl = formatFlowUrl(summary);
  const method = summary.method.toUpperCase();
  // With -X HEAD, curl waits for a body that never comes.
  const commandParts: string[] = method === "HEAD" ? ["curl", "--head"] : ["curl", "-X", method];
  if (isWebSocketFlow(summary)) {
    // Not every curl build knows ws:// addresses, and the upgrade only exists in HTTP/1.1.
    commandParts.push("--http1.1", quoteShellArgument(flowUrl.replace(/^ws/, "http")));
  } else {
    commandParts.push(quoteShellArgument(flowUrl));
  }

  for (const header of requestSnapshot.headers) {
    const lowerName = header.name.toLowerCase();
    if (lowerName === "content-length") {
      continue;
    }
    // The body text is already decompressed, so this header would misdescribe it.
    if (lowerName === "content-encoding" && requestBodyText.length > 0) {
      continue;
    }
    commandParts.push("-H", quoteShellArgument(`${header.name}: ${header.value}`));
  }

  if (requestBodyText.length > 0) {
    commandParts.push("--data-raw", quoteShellArgument(requestBodyText));
  }

  return commandParts.join(" ");
}

export function classifyStatus(status: number | null): StatusClass | null {
  if (status === null || !Number.isInteger(status)) {
    return null;
  }

  const hundredsDigit = Math.floor(status / 100);
  switch (hundredsDigit) {
    case 2:
      return "2xx";
    case 3:
      return "3xx";
    case 4:
      return "4xx";
    case 5:
      return "5xx";
    default:
      return null;
  }
}

export function findHeaderValue(headers: readonly HttpHeader[], name: string): string | null {
  const lowerName = name.toLowerCase();
  for (const header of headers) {
    if (header.name.toLowerCase() === lowerName) {
      return header.value;
    }
  }
  return null;
}

interface DiffStep {
  readonly kind: DiffLineKind;
  readonly text: string;
  readonly originalIndex: number | null;
  readonly modifiedIndex: number | null;
}

function pushEqualSteps(
  steps: DiffStep[],
  lines: readonly string[],
  start: number,
  end: number,
): void {
  for (let lineIndex = start; lineIndex < end; lineIndex += 1) {
    const text = lines[lineIndex];
    if (text === undefined) {
      continue;
    }
    steps.push({
      kind: "equal",
      text,
      originalIndex: lineIndex,
      modifiedIndex: lineIndex,
    });
  }
}

function computeLcsSteps(
  originalLines: readonly string[],
  modifiedLines: readonly string[],
  originalOffset: number,
  modifiedOffset: number,
): DiffStep[] {
  const originalCount = originalLines.length;
  const modifiedCount = modifiedLines.length;
  const cellCount = (originalCount + 1) * (modifiedCount + 1);

  if (cellCount > 4_000_000) {
    const fallbackSteps: DiffStep[] = [];
    for (let index = 0; index < originalCount; index += 1) {
      fallbackSteps.push({
        kind: "removed",
        text: originalLines[index] ?? "",
        originalIndex: originalOffset + index,
        modifiedIndex: null,
      });
    }
    for (let index = 0; index < modifiedCount; index += 1) {
      fallbackSteps.push({
        kind: "added",
        text: modifiedLines[index] ?? "",
        originalIndex: null,
        modifiedIndex: modifiedOffset + index,
      });
    }
    return fallbackSteps;
  }

  const width = modifiedCount + 1;
  const lengths = new Uint32Array(cellCount);

  for (let originalIndex = originalCount - 1; originalIndex >= 0; originalIndex -= 1) {
    for (let modifiedIndex = modifiedCount - 1; modifiedIndex >= 0; modifiedIndex -= 1) {
      if (originalLines[originalIndex] === modifiedLines[modifiedIndex]) {
        lengths[originalIndex * width + modifiedIndex] =
          (lengths[(originalIndex + 1) * width + (modifiedIndex + 1)] ?? 0) + 1;
      } else {
        const skipOriginal = lengths[(originalIndex + 1) * width + modifiedIndex] ?? 0;
        const skipModified = lengths[originalIndex * width + (modifiedIndex + 1)] ?? 0;
        lengths[originalIndex * width + modifiedIndex] = Math.max(skipOriginal, skipModified);
      }
    }
  }

  const steps: DiffStep[] = [];
  let originalIndex = 0;
  let modifiedIndex = 0;

  while (originalIndex < originalCount && modifiedIndex < modifiedCount) {
    const originalLine = originalLines[originalIndex];
    const modifiedLine = modifiedLines[modifiedIndex];

    if (originalLine === modifiedLine) {
      steps.push({
        kind: "equal",
        text: originalLine ?? "",
        originalIndex: originalOffset + originalIndex,
        modifiedIndex: modifiedOffset + modifiedIndex,
      });
      originalIndex += 1;
      modifiedIndex += 1;
      continue;
    }

    const skipOriginal = lengths[(originalIndex + 1) * width + modifiedIndex] ?? 0;
    const skipModified = lengths[originalIndex * width + (modifiedIndex + 1)] ?? 0;

    if (skipOriginal >= skipModified) {
      steps.push({
        kind: "removed",
        text: originalLine ?? "",
        originalIndex: originalOffset + originalIndex,
        modifiedIndex: null,
      });
      originalIndex += 1;
    } else {
      steps.push({
        kind: "added",
        text: modifiedLine ?? "",
        originalIndex: null,
        modifiedIndex: modifiedOffset + modifiedIndex,
      });
      modifiedIndex += 1;
    }
  }

  while (originalIndex < originalCount) {
    steps.push({
      kind: "removed",
      text: originalLines[originalIndex] ?? "",
      originalIndex: originalOffset + originalIndex,
      modifiedIndex: null,
    });
    originalIndex += 1;
  }

  while (modifiedIndex < modifiedCount) {
    steps.push({
      kind: "added",
      text: modifiedLines[modifiedIndex] ?? "",
      originalIndex: null,
      modifiedIndex: modifiedOffset + modifiedIndex,
    });
    modifiedIndex += 1;
  }

  return steps;
}

export function computeSimpleLineDiff(original: string, modified: string): DiffLine[] {
  if (original === modified) {
    if (original.length === 0) {
      return [];
    }
    const lines = original.split(/\r?\n/);
    return lines.map((text, index) => ({
      kind: "equal",
      text,
      originalLineNumber: index + 1,
      modifiedLineNumber: index + 1,
    }));
  }

  const originalLines = original.split(/\r?\n/);
  const modifiedLines = modified.split(/\r?\n/);

  let prefixCount = 0;
  while (
    prefixCount < originalLines.length &&
    prefixCount < modifiedLines.length &&
    originalLines[prefixCount] === modifiedLines[prefixCount]
  ) {
    prefixCount += 1;
  }

  let suffixCount = 0;
  const maxSuffix = Math.min(originalLines.length - prefixCount, modifiedLines.length - prefixCount);
  while (
    suffixCount < maxSuffix &&
    originalLines[originalLines.length - 1 - suffixCount] ===
      modifiedLines[modifiedLines.length - 1 - suffixCount]
  ) {
    suffixCount += 1;
  }

  const steps: DiffStep[] = [];
  pushEqualSteps(steps, originalLines, 0, prefixCount);

  const originalMiddle = originalLines.slice(prefixCount, originalLines.length - suffixCount);
  const modifiedMiddle = modifiedLines.slice(prefixCount, modifiedLines.length - suffixCount);
  steps.push(...computeLcsSteps(originalMiddle, modifiedMiddle, prefixCount, prefixCount));

  const originalSuffixStart = originalLines.length - suffixCount;
  const modifiedSuffixStart = modifiedLines.length - suffixCount;
  for (let offset = 0; offset < suffixCount; offset += 1) {
    const originalLineNumber = originalSuffixStart + offset;
    const modifiedLineNumber = modifiedSuffixStart + offset;
    steps.push({
      kind: "equal",
      text: originalLines[originalLineNumber] ?? "",
      originalIndex: originalLineNumber,
      modifiedIndex: modifiedLineNumber,
    });
  }

  return steps.map((step) => ({
    kind: step.kind,
    text: step.text,
    originalLineNumber: step.originalIndex === null ? null : step.originalIndex + 1,
    modifiedLineNumber: step.modifiedIndex === null ? null : step.modifiedIndex + 1,
  }));
}
