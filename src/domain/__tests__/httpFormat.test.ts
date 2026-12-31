import { describe, expect, it } from "vitest";
import {
  classifyStatus,
  computeSimpleLineDiff,
  findHeaderValue,
  formatByteSize,
  formatCurlCommand,
  formatDurationMs,
  formatFlowUrl,
  formatRawHttpRequest,
  formatRawHttpResponse,
  parseRawHttpMessage,
  prettyFormatBody,
  resolveSnapshotBodyText,
} from "../httpFormat";
import {
  asFlowId,
  type FlowDetail,
  type FlowMessageSnapshot,
  type FlowSummary,
  type HttpHeader,
} from "../types";

function textSnapshot(headers: readonly HttpHeader[], bodyText: string): FlowMessageSnapshot {
  return {
    headers,
    bodyText,
    bodyBase64: "",
    isBinary: false,
    sizeBytes: new TextEncoder().encode(bodyText).length,
  };
}

function buildFlowDetail(overrides: Partial<FlowDetail> = {}): FlowDetail {
  const summary: FlowSummary = {
    id: asFlowId(7),
    startedAtMs: 1_700_000_000_000,
    method: "POST",
    scheme: "https",
    host: "api.example.com",
    port: 443,
    path: "/v1/items",
    query: "a=1",
    protocol: "HTTP/2",
    status: 201,
    mimeType: "application/json",
    requestBytes: 64,
    responseBytes: 128,
    ttfbMs: 21,
    totalMs: 44,
    autoModified: false,
    manualModified: false,
    dropped: false,
    error: null,
  };

  return {
    summary,
    originalStartLine: null,
    requestOriginal: textSnapshot(
      [
        { name: "Host", value: "api.example.com" },
        { name: "Content-Length", value: "11" },
        { name: "X-Note", value: "it's fine" },
      ],
      '{"ok":true}',
    ),
    requestModified: null,
    responseOriginal: textSnapshot(
      [{ name: "Content-Type", value: "application/json" }],
      '{"id":1}',
    ),
    responseModified: null,
    matchedRuleIds: [],
    ...overrides,
  };
}

describe("formatRawHttpRequest", () => {
  it("converts a full URL to origin-form target with CRLF line endings", () => {
    const headers: HttpHeader[] = [
      { name: "Host", value: "api.example.com" },
      { name: "Accept", value: "application/json" },
    ];
    const raw = formatRawHttpRequest({
      method: "get",
      url: "https://api.example.com/v1/items?a=1&b=2",
      protocol: "HTTP/1.1",
      headers,
      body: "",
    });

    expect(raw).toBe(
      "GET /v1/items?a=1&b=2 HTTP/1.1\r\nHost: api.example.com\r\nAccept: application/json\r\n\r\n",
    );
  });

  it("keeps path-only urls and includes body after blank line", () => {
    const raw = formatRawHttpRequest({
      method: "POST",
      url: "/login?next=%2Fhome",
      protocol: "HTTP/2",
      headers: [{ name: "Content-Type", value: "application/json" }],
      body: '{"user":"ada"}',
    });

    expect(raw).toBe(
      'POST /login?next=%2Fhome HTTP/2\r\nContent-Type: application/json\r\n\r\n{"user":"ada"}',
    );
  });

  it("shows the path as it was sent", () => {
    const raw = formatRawHttpRequest({
      method: "GET",
      url: "https://api.example.com/a/../b?next=/c",
      protocol: "HTTP/1.1",
      headers: [],
      body: "",
    });
    expect(raw).toBe("GET /a/../b?next=/c HTTP/1.1\r\n\r\n");
  });

  it("falls back to HTTP/1.1 when protocol is blank and handles non-URL strings", () => {
    const raw = formatRawHttpRequest({
      method: "DELETE",
      url: "not a url ://",
      protocol: "   ",
      headers: [],
      body: "",
    });

    expect(raw).toBe("DELETE not a url :// HTTP/1.1\r\n\r\n");
  });
});

describe("formatRawHttpResponse", () => {
  it("formats status line with reason phrase and body", () => {
    const raw = formatRawHttpResponse({
      protocol: "HTTP/2",
      status: 204,
      statusText: "No Content",
      headers: [{ name: "Server", value: "caddy" }],
      body: "",
    });

    expect(raw).toBe("HTTP/2 204 No Content\r\nServer: caddy\r\n\r\n");
  });

  it("omits trailing space when statusText is empty", () => {
    const raw = formatRawHttpResponse({
      protocol: "HTTP/1.1",
      status: 502,
      statusText: "",
      headers: [],
      body: "bad gateway",
    });

    expect(raw).toBe("HTTP/1.1 502\r\n\r\nbad gateway");
  });
});

describe("parseRawHttpMessage", () => {
  it("parses a request with CRLF and body", () => {
    const raw =
      "POST /api/items?page=2 HTTP/1.1\r\nHost: example.com:8080\r\nContent-Type: application/json\r\n\r\n{\"name\":\"x\"}";
    const result = parseRawHttpMessage(raw);

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }

    expect(result.value.kind).toBe("request");
    expect(result.value.method).toBe("POST");
    expect(result.value.target).toBe("/api/items?page=2");
    expect(result.value.protocol).toBe("HTTP/1.1");
    expect(result.value.status).toBeNull();
    expect(result.value.headers).toEqual([
      { name: "Host", value: "example.com:8080" },
      { name: "Content-Type", value: "application/json" },
    ]);
    expect(result.value.body).toBe('{"name":"x"}');
  });

  it("parses a response with LF only and multi-line body preserved", () => {
    const raw = "HTTP/1.1 404 Not Found\nContent-Length: 11\n\nline1\nline2";
    const result = parseRawHttpMessage(raw);

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }

    expect(result.value.kind).toBe("response");
    expect(result.value.status).toBe(404);
    expect(result.value.statusText).toBe("Not Found");
    expect(result.value.body).toBe("line1\nline2");
  });

  it("parses a message with no headers and empty body", () => {
    const result = parseRawHttpMessage("GET / HTTP/1.1\r\n\r\n");

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }

    expect(result.value.headers).toEqual([]);
    expect(result.value.body).toBe("");
    expect(result.value.target).toBe("/");
  });

  it("parses header-only message without blank line", () => {
    const result = parseRawHttpMessage("GET /health HTTP/1.1\r\nHost: localhost");

    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }

    expect(result.value.headers).toEqual([{ name: "Host", value: "localhost" }]);
    expect(result.value.body).toBe("");
  });

  it("round-trips a formatted request", () => {
    const formatted = formatRawHttpRequest({
      method: "PATCH",
      url: "https://example.com/users/42?dry=1",
      protocol: "HTTP/1.1",
      headers: [
        { name: "Host", value: "example.com" },
        { name: "Content-Type", value: "application/json" },
      ],
      body: '{"active":false}',
    });

    const result = parseRawHttpMessage(formatted);
    expect(result.ok).toBe(true);
    if (!result.ok) {
      return;
    }
    expect(result.value.method).toBe("PATCH");
    expect(result.value.target).toBe("/users/42?dry=1");
    expect(result.value.body).toBe('{"active":false}');
  });

  it("rejects empty input", () => {
    const result = parseRawHttpMessage("   \n  ");
    expect(result).toEqual({ ok: false, error: "Message is empty" });
  });

  it("rejects invalid start line", () => {
    const result = parseRawHttpMessage("HELLO WORLD\r\n\r\n");
    expect(result.ok).toBe(false);
  });

  it("rejects out-of-range status codes", () => {
    const tooLow = parseRawHttpMessage("HTTP/1.1 099 Weird\r\n\r\n");
    expect(tooLow.ok).toBe(false);

    const tooHigh = parseRawHttpMessage("HTTP/1.1 600 Weird\r\n\r\n");
    expect(tooHigh.ok).toBe(false);
  });

  it("rejects malformed headers and invalid header names", () => {
    const missingColon = parseRawHttpMessage("GET / HTTP/1.1\r\nBrokenHeader\r\n\r\n");
    expect(missingColon.ok).toBe(false);

    const badName = parseRawHttpMessage("GET / HTTP/1.1\r\nBad Name: value\r\n\r\n");
    expect(badName.ok).toBe(false);
  });
});

describe("prettyFormatBody", () => {
  it("pretty prints JSON with charset parameter", () => {
    const result = prettyFormatBody('{"a":1,"b":[2,3]}', "application/json; charset=utf-8");
    expect(result).toBe('{\n  "a": 1,\n  "b": [\n    2,\n    3\n  ]\n}');
  });

  it("pretty prints vendor +json media types", () => {
    const result = prettyFormatBody('{"ok":true}', "application/vnd.api+json");
    expect(result).toBe('{\n  "ok": true\n}');
  });

  it("indents JSON like JSON.stringify", () => {
    const value = {
      text: 'quote " slash \\ brace { comma , colon :',
      empty: { list: [], record: {} },
      nested: [1, -2.5, true, null, [{ deep: "yes" }]],
    };
    const expected = JSON.stringify(value, null, 2);
    for (const source of [JSON.stringify(value), JSON.stringify(value, null, "\t"), expected]) {
      expect(prettyFormatBody(source, "application/json")).toBe(expected);
    }
  });

  it("keeps large numbers, repeated keys and escapes exactly as sent", () => {
    expect(
      prettyFormatBody(
        '{"id":12345678901234567890,"price":1.10,"a":"\\u00e9","a":2}',
        "application/json",
      ),
    ).toBe('{\n  "id": 12345678901234567890,\n  "price": 1.10,\n  "a": "\\u00e9",\n  "a": 2\n}');
  });

  it("returns original JSON when parsing fails", () => {
    expect(prettyFormatBody("{broken", "application/json")).toBe("{broken");
  });

  it("indents XML", () => {
    const result = prettyFormatBody("<root><item>1</item></root>", "application/xml");
    expect(result).toBe("<root>\n  <item>\n    1\n  </item>\n</root>");
  });

  it("does not indent after void HTML tags and self-closing tags", () => {
    const result = prettyFormatBody(
      "<div><img src='a.png'><span>ok</span><br/></div>",
      "text/html; charset=utf-8",
    );
    expect(result).toBe(
      "<div>\n  <img src='a.png'>\n  <span>\n    ok\n  </span>\n  <br/>\n</div>",
    );
  });

  it("splits form url encoded pairs onto separate lines", () => {
    expect(prettyFormatBody("a=1&b=two&c=3", "application/x-www-form-urlencoded")).toBe(
      "a=1\nb=two\nc=3",
    );
  });

  it("leaves plain text and empty bodies untouched", () => {
    expect(prettyFormatBody("hello", "text/plain")).toBe("hello");
    expect(prettyFormatBody("", "application/json")).toBe("");
    expect(prettyFormatBody("a=1", null)).toBe("a=1");
  });
});

describe("formatByteSize", () => {
  it("formats bytes, kilobytes, megabytes and gigabytes", () => {
    expect(formatByteSize(-5)).toBe("0 B");
    expect(formatByteSize(Number.NaN)).toBe("0 B");
    expect(formatByteSize(0)).toBe("0 B");
    expect(formatByteSize(512)).toBe("512 B");
    expect(formatByteSize(1024)).toBe("1 KB");
    expect(formatByteSize(1536)).toBe("1.5 KB");
    expect(formatByteSize(1024 * 1024)).toBe("1 MB");
    expect(formatByteSize(1536 * 1024)).toBe("1.5 MB");
    expect(formatByteSize(1024 ** 3)).toBe("1 GB");
  });
});

describe("formatDurationMs", () => {
  it("returns dash for null or invalid values", () => {
    expect(formatDurationMs(null)).toBe("-");
    expect(formatDurationMs(-1)).toBe("-");
    expect(formatDurationMs(Number.POSITIVE_INFINITY)).toBe("-");
  });

  it("formats milliseconds, seconds and minutes", () => {
    expect(formatDurationMs(0)).toBe("0 ms");
    expect(formatDurationMs(42.4)).toBe("42 ms");
    expect(formatDurationMs(999)).toBe("999 ms");
    expect(formatDurationMs(1500)).toBe("1.5 s");
    expect(formatDurationMs(2000)).toBe("2 s");
    expect(formatDurationMs(12_500)).toBe("12.5 s");
    expect(formatDurationMs(60_000)).toBe("1m 0s");
    expect(formatDurationMs(65_000)).toBe("1m 5s");
  });
});

describe("formatFlowUrl", () => {
  it("omits default ports and appends query", () => {
    const summary = buildFlowDetail().summary;
    expect(formatFlowUrl(summary)).toBe("https://api.example.com/v1/items?a=1");
  });

  it("includes non-default ports and handles null or empty query", () => {
    const detail = buildFlowDetail();
    expect(
      formatFlowUrl({
        ...detail.summary,
        scheme: "http",
        port: 8080,
        path: "health",
        query: null,
      }),
    ).toBe("http://api.example.com:8080/health");

    expect(
      formatFlowUrl({
        ...detail.summary,
        scheme: "https",
        port: 8443,
        path: "",
        query: "",
      }),
    ).toBe("https://api.example.com:8443/");
  });
});

describe("resolveSnapshotBodyText", () => {
  it("returns empty string for binary snapshots and text for text snapshots", () => {
    const binarySnapshot: FlowMessageSnapshot = {
      headers: [],
      bodyText: null,
      bodyBase64: "AAEC",
      isBinary: true,
      sizeBytes: 3,
    };
    expect(resolveSnapshotBodyText(binarySnapshot)).toBe("");

    const text = textSnapshot([], "hello");
    expect(resolveSnapshotBodyText(text)).toBe("hello");
  });
});

describe("formatCurlCommand", () => {
  it("builds a curl command with headers, escaped body and skips content-length", () => {
    const command = formatCurlCommand(buildFlowDetail());

    expect(command).toBe(
      "curl -X POST 'https://api.example.com/v1/items?a=1' -H 'Host: api.example.com' -H 'X-Note: it'\\''s fine' --data-raw '{\"ok\":true}'",
    );
  });

  it("repeats the request that was sent after edits", () => {
    const detail = buildFlowDetail({
      requestModified: textSnapshot([{ name: "X-Edited", value: "yes" }], "changed"),
    });
    expect(formatCurlCommand(detail)).toBe(
      "curl -X POST 'https://api.example.com/v1/items?a=1' -H 'X-Edited: yes' --data-raw 'changed'",
    );
  });

  it("does not leave curl waiting for the body of a HEAD response", () => {
    const detail = buildFlowDetail({ requestOriginal: textSnapshot([], "") });
    const headDetail = { ...detail, summary: { ...detail.summary, method: "HEAD" } };
    expect(formatCurlCommand(headDetail)).toBe(
      "curl --head 'https://api.example.com/v1/items?a=1'",
    );
  });

  it("drops content-encoding because the body is sent decompressed", () => {
    const command = formatCurlCommand(
      buildFlowDetail({
        requestOriginal: textSnapshot(
          [
            { name: "Content-Type", value: "application/json" },
            { name: "Content-Encoding", value: "gzip" },
          ],
          '{"ok":true}',
        ),
      }),
    );

    expect(command).toBe(
      "curl -X POST 'https://api.example.com/v1/items?a=1' -H 'Content-Type: application/json' --data-raw '{\"ok\":true}'",
    );
  });

  it("omits data flag when request body is empty or binary", () => {
    const detail = buildFlowDetail();
    const withoutBody: FlowDetail = {
      ...detail,
      requestOriginal: {
        ...detail.requestOriginal,
        headers: [{ name: "Accept", value: "*/*" }],
        bodyText: "",
        sizeBytes: 0,
      },
    };

    expect(formatCurlCommand(withoutBody)).toBe(
      "curl -X POST 'https://api.example.com/v1/items?a=1' -H 'Accept: */*'",
    );

    const binary: FlowDetail = {
      ...detail,
      requestOriginal: {
        headers: [{ name: "Accept", value: "application/octet-stream" }],
        bodyText: null,
        bodyBase64: "AAEC",
        isBinary: true,
        sizeBytes: 3,
      },
    };
    expect(formatCurlCommand(binary)).toBe(
      "curl -X POST 'https://api.example.com/v1/items?a=1' -H 'Accept: application/octet-stream'",
    );
  });
});

describe("classifyStatus and findHeaderValue", () => {
  it("classifies 2xx through 5xx and returns null otherwise", () => {
    expect(classifyStatus(200)).toBe("2xx");
    expect(classifyStatus(204)).toBe("2xx");
    expect(classifyStatus(304)).toBe("3xx");
    expect(classifyStatus(404)).toBe("4xx");
    expect(classifyStatus(503)).toBe("5xx");
    expect(classifyStatus(100)).toBeNull();
    expect(classifyStatus(null)).toBeNull();
    expect(classifyStatus(99)).toBeNull();
    expect(classifyStatus(600)).toBeNull();
    expect(classifyStatus(200.5)).toBeNull();
  });

  it("finds headers case-insensitively", () => {
    const headers: HttpHeader[] = [
      { name: "Content-Type", value: "application/json" },
      { name: "X-Trace", value: "abc" },
    ];

    expect(findHeaderValue(headers, "content-type")).toBe("application/json");
    expect(findHeaderValue(headers, "Missing")).toBeNull();
  });
});

describe("computeSimpleLineDiff", () => {
  it("returns empty array for identical empty strings", () => {
    expect(computeSimpleLineDiff("", "")).toEqual([]);
  });

  it("returns all equal lines when inputs match", () => {
    expect(computeSimpleLineDiff("a\nb", "a\nb")).toEqual([
      { kind: "equal", text: "a", originalLineNumber: 1, modifiedLineNumber: 1 },
      { kind: "equal", text: "b", originalLineNumber: 2, modifiedLineNumber: 2 },
    ]);
  });

  it("marks replaced lines as removed then added", () => {
    const diff = computeSimpleLineDiff("a\nold\nc", "a\nnew\nc");

    expect(diff).toEqual([
      { kind: "equal", text: "a", originalLineNumber: 1, modifiedLineNumber: 1 },
      { kind: "removed", text: "old", originalLineNumber: 2, modifiedLineNumber: null },
      { kind: "added", text: "new", originalLineNumber: null, modifiedLineNumber: 2 },
      { kind: "equal", text: "c", originalLineNumber: 3, modifiedLineNumber: 3 },
    ]);
  });

  it("handles pure insertion", () => {
    const diff = computeSimpleLineDiff("a\nc", "a\nb\nc");

    expect(diff).toEqual([
      { kind: "equal", text: "a", originalLineNumber: 1, modifiedLineNumber: 1 },
      { kind: "added", text: "b", originalLineNumber: null, modifiedLineNumber: 2 },
      { kind: "equal", text: "c", originalLineNumber: 2, modifiedLineNumber: 3 },
    ]);
  });

  it("handles pure removal", () => {
    const diff = computeSimpleLineDiff("a\nb\nc", "a\nc");

    expect(diff).toEqual([
      { kind: "equal", text: "a", originalLineNumber: 1, modifiedLineNumber: 1 },
      { kind: "removed", text: "b", originalLineNumber: 2, modifiedLineNumber: null },
      { kind: "equal", text: "c", originalLineNumber: 3, modifiedLineNumber: 2 },
    ]);
  });

  it("normalizes CRLF line endings when comparing", () => {
    const diff = computeSimpleLineDiff("a\r\nb", "a\nb");

    expect(diff).toEqual([
      { kind: "equal", text: "a", originalLineNumber: 1, modifiedLineNumber: 1 },
      { kind: "equal", text: "b", originalLineNumber: 2, modifiedLineNumber: 2 },
    ]);
  });

  it("tracks line numbers when deleting from the start", () => {
    const diff = computeSimpleLineDiff("x\na\nb", "a\nb");

    expect(diff).toEqual([
      { kind: "removed", text: "x", originalLineNumber: 1, modifiedLineNumber: null },
      { kind: "equal", text: "a", originalLineNumber: 2, modifiedLineNumber: 1 },
      { kind: "equal", text: "b", originalLineNumber: 3, modifiedLineNumber: 2 },
    ]);
  });
});
