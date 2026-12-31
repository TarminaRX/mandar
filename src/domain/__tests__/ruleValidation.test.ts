import { describe, expect, it } from "vitest";
import {
  validateInterceptRule,
  validateJsonPointerSyntax,
  validatePort,
  validateProxyConfig,
  validateRegexPatternSyntax,
  validateRewriteRule,
} from "../ruleValidation";
import {
  asRuleId,
  type Condition,
  type InterceptRule,
  type ProxyConfig,
  type RewriteAction,
  type RewriteRule,
} from "../types";

function headerCondition(overrides: Partial<Condition> = {}): Condition {
  return {
    field: "header",
    headerName: "Content-Type",
    matchMode: "contains",
    value: "json",
    caseSensitive: false,
    negate: false,
    ...overrides,
  };
}

function buildInterceptRule(overrides: Partial<InterceptRule> = {}): InterceptRule {
  return {
    id: asRuleId("rule-1"),
    name: "API requests",
    enabled: true,
    sortOrder: 0,
    direction: "request",
    action: "include",
    combinator: "all",
    conditions: [headerCondition()],
    ...overrides,
  };
}

function buildRewriteRule(overrides: Partial<RewriteRule> = {}): RewriteRule {
  return {
    id: asRuleId("rw-1"),
    name: "Inject auth header",
    enabled: true,
    sortOrder: 0,
    direction: "request",
    stopOnMatch: false,
    combinator: "all",
    conditions: [
      {
        field: "host",
        headerName: null,
        matchMode: "glob",
        value: "*.example.com",
        caseSensitive: false,
        negate: false,
      },
    ],
    actions: [{ kind: "setHeader", name: "X-Debug", value: "1" }],
    ...overrides,
  };
}

function buildProxyConfig(overrides: Partial<ProxyConfig> = {}): ProxyConfig {
  return {
    listenHost: "127.0.0.1",
    listenPort: 8080,
    maxBodyCaptureBytes: 2_097_152,
    allowInsecureUpstreamTls: false,
    tlsPassthroughHosts: ["*.apple.com", "localhost"],
    interceptEnabled: false,
    impersonation: { enabled: false, browser: { kind: "matchClient" } },
    ...overrides,
  };
}

describe("validateRegexPatternSyntax", () => {
  it("accepts valid patterns and rejects invalid ones", () => {
    expect(validateRegexPatternSyntax("^/api/v[0-9]+/")).toBeNull();
    expect(validateRegexPatternSyntax("([unclosed")).not.toBeNull();
    expect(validateRegexPatternSyntax("(?i)^/api/(?P<version>v[0-9]+)")).toBeNull();
  });
});

describe("validateJsonPointerSyntax", () => {
  it("accepts empty pointer and slash-prefixed pointers", () => {
    expect(validateJsonPointerSyntax("")).toBeNull();
    expect(validateJsonPointerSyntax("/")).toBeNull();
    expect(validateJsonPointerSyntax("/users/0/name")).toBeNull();
    expect(validateJsonPointerSyntax("/a~0b/c~1d")).toBeNull();
  });

  it("rejects pointers missing leading slash or with bad escapes", () => {
    expect(validateJsonPointerSyntax("users/0")).not.toBeNull();
    expect(validateJsonPointerSyntax("/a~2b")).not.toBeNull();
    expect(validateJsonPointerSyntax("/a~")).not.toBeNull();
  });
});

describe("validatePort", () => {
  it("accepts 1..65535 and rejects other values", () => {
    expect(validatePort(1)).toBeNull();
    expect(validatePort(8080)).toBeNull();
    expect(validatePort(65535)).toBeNull();
    expect(validatePort(0)).not.toBeNull();
    expect(validatePort(65536)).not.toBeNull();
    expect(validatePort(80.5)).not.toBeNull();
    expect(validatePort(Number.NaN)).not.toBeNull();
  });
});

describe("validateInterceptRule", () => {
  it("accepts a valid rule", () => {
    expect(validateInterceptRule(buildInterceptRule())).toBeNull();
  });

  it("allows empty condition lists", () => {
    expect(validateInterceptRule(buildInterceptRule({ conditions: [] }))).toBeNull();
  });

  it("rejects empty names", () => {
    expect(validateInterceptRule(buildInterceptRule({ name: "   " }))).toBe(
      "Rule name must not be empty",
    );
  });

  it("requires a header name for header conditions", () => {
    const rule = buildInterceptRule({
      conditions: [headerCondition({ headerName: null })],
    });
    expect(validateInterceptRule(rule)).toBe("Condition 1 requires a header name");
  });

  it("rejects invalid header names", () => {
    const rule = buildInterceptRule({
      conditions: [headerCondition({ headerName: "Bad Header" })],
    });
    expect(validateInterceptRule(rule)).not.toBeNull();
  });

  it("rejects empty condition values", () => {
    const rule = buildInterceptRule({
      conditions: [headerCondition({ field: "host", value: "  ", headerName: null })],
    });
    expect(validateInterceptRule(rule)).toBe("Condition 1 value must not be empty");
  });

  it("validates regex syntax in conditions", () => {
    const invalidRule = buildInterceptRule({
      conditions: [
        headerCondition({ field: "path", matchMode: "regex", value: "^/api/[", headerName: null }),
      ],
    });
    expect(validateInterceptRule(invalidRule)).not.toBeNull();

    const validRule = buildInterceptRule({
      conditions: [
        headerCondition({
          field: "path",
          matchMode: "regex",
          value: "^/api/\\d+$",
          headerName: null,
        }),
      ],
    });
    expect(validateInterceptRule(validRule)).toBeNull();
  });

  it("handles negated conditions and every match mode", () => {
    const rule = buildInterceptRule({
      combinator: "any",
      conditions: [
        headerCondition({ field: "method", matchMode: "exact", value: "POST", headerName: null }),
        headerCondition({ field: "query", matchMode: "glob", value: "*debug=1*", headerName: null }),
        headerCondition({ field: "body", matchMode: "contains", value: "token", headerName: null }),
        headerCondition({
          field: "statusCode",
          matchMode: "exact",
          value: "500",
          headerName: null,
          negate: true,
        }),
        headerCondition({
          field: "contentType",
          matchMode: "contains",
          value: "json",
          headerName: null,
        }),
      ],
    });
    expect(validateInterceptRule(rule)).toBeNull();
  });
});

describe("validateRewriteRule", () => {
  it("accepts a valid rewrite rule", () => {
    expect(validateRewriteRule(buildRewriteRule())).toBeNull();
  });

  it("rejects empty names, empty actions and invalid combinator", () => {
    expect(validateRewriteRule(buildRewriteRule({ name: "" }))).not.toBeNull();
    expect(validateRewriteRule(buildRewriteRule({ actions: [] }))).toBe(
      "A rewrite rule must include at least one action",
    );
    expect(
      validateRewriteRule(buildRewriteRule({ combinator: "invalid" as "all" })),
    ).not.toBeNull();
  });

  it("validates direction restrictions for status and mock response", () => {
    const setStatusOnRequest = buildRewriteRule({
      direction: "request",
      actions: [{ kind: "setStatus", code: 200 }],
    });
    expect(validateRewriteRule(setStatusOnRequest)).toBe(
      "Action 1: SetStatus applies to responses only",
    );

    const mockOnResponse = buildRewriteRule({
      direction: "response",
      actions: [{ kind: "mockResponse", status: 200, headers: [], body: "{}" }],
    });
    expect(validateRewriteRule(mockOnResponse)).toBe(
      "Action 1: MockResponse applies to requests only",
    );
  });

  it("allows path and query actions on either direction", () => {
    const responseActions: readonly RewriteAction[] = [
      { kind: "rewritePath", pattern: "^/v1", replacement: "/v2", isRegex: true },
      { kind: "setQueryParam", key: "a", value: "1" },
      { kind: "removeQueryParam", key: "b" },
    ];
    expect(
      validateRewriteRule(buildRewriteRule({ direction: "response", actions: responseActions })),
    ).toBeNull();
  });

  it("validates header actions", () => {
    const badName = buildRewriteRule({
      actions: [{ kind: "setHeader", name: "Bad Name", value: "1" }],
    });
    expect(validateRewriteRule(badName)).not.toBeNull();

    const newlineValue = buildRewriteRule({
      actions: [{ kind: "addHeader", name: "X-Test", value: "line1\r\nInjected: yes" }],
    });
    expect(validateRewriteRule(newlineValue)).not.toBeNull();

    const removeOk = buildRewriteRule({
      actions: [{ kind: "removeHeader", name: "X-Old" }],
    });
    expect(validateRewriteRule(removeOk)).toBeNull();

    const badRegex = buildRewriteRule({
      actions: [
        { kind: "replaceInHeader", name: "Cookie", pattern: "(", replacement: "x", isRegex: true },
      ],
    });
    expect(validateRewriteRule(badRegex)).not.toBeNull();

    const newlineReplacement = buildRewriteRule({
      actions: [
        {
          kind: "replaceInHeader",
          name: "Cookie",
          pattern: "a",
          replacement: "b\r\nc",
          isRegex: false,
        },
      ],
    });
    expect(validateRewriteRule(newlineReplacement)).not.toBeNull();
  });

  it("validates body and query actions", () => {
    const emptyPattern = buildRewriteRule({
      actions: [{ kind: "replaceBody", pattern: "", replacement: "x", isRegex: false }],
    });
    expect(validateRewriteRule(emptyPattern)).not.toBeNull();

    const badBodyRegex = buildRewriteRule({
      actions: [{ kind: "replaceBody", pattern: "[", replacement: "x", isRegex: true }],
    });
    expect(validateRewriteRule(badBodyRegex)).not.toBeNull();

    const validBody = buildRewriteRule({
      actions: [{ kind: "replaceBody", pattern: "foo", replacement: "bar", isRegex: false }],
    });
    expect(validateRewriteRule(validBody)).toBeNull();

    const emptyQueryKey = buildRewriteRule({
      actions: [{ kind: "setQueryParam", key: "  ", value: "1" }],
    });
    expect(validateRewriteRule(emptyQueryKey)).not.toBeNull();

    const validQuery = buildRewriteRule({
      actions: [
        { kind: "setQueryParam", key: "env", value: "staging" },
        { kind: "removeQueryParam", key: "debug" },
      ],
    });
    expect(validateRewriteRule(validQuery)).toBeNull();
  });

  it("validates patchJson pointers, operations and JSON values", () => {
    const badPointer = buildRewriteRule({
      actions: [{ kind: "patchJson", pointer: "users/0", op: "remove", valueJson: null }],
    });
    expect(validateRewriteRule(badPointer)).not.toBeNull();

    const badEscape = buildRewriteRule({
      actions: [{ kind: "patchJson", pointer: "/a~9b", op: "remove", valueJson: null }],
    });
    expect(validateRewriteRule(badEscape)).not.toBeNull();

    const validSet = buildRewriteRule({
      actions: [{ kind: "patchJson", pointer: "/meta/flag", op: "set", valueJson: "true" }],
    });
    expect(validateRewriteRule(validSet)).toBeNull();

    const missingValue = buildRewriteRule({
      actions: [{ kind: "patchJson", pointer: "/meta/flag", op: "set", valueJson: null }],
    });
    expect(validateRewriteRule(missingValue)).toBe(
      "Action 1: PatchJson set requires valueJson",
    );

    const invalidJson = buildRewriteRule({
      actions: [{ kind: "patchJson", pointer: "/meta/flag", op: "set", valueJson: "{oops" }],
    });
    expect(validateRewriteRule(invalidJson)).not.toBeNull();

    const validRootRemove = buildRewriteRule({
      actions: [{ kind: "patchJson", pointer: "", op: "remove", valueJson: null }],
    });
    expect(validateRewriteRule(validRootRemove)).toBeNull();
  });

  it("validates status codes and mock response headers", () => {
    const badStatus = buildRewriteRule({
      direction: "response",
      actions: [{ kind: "setStatus", code: 700 }],
    });
    expect(validateRewriteRule(badStatus)).toBe(
      "Action 1 status code must be an integer between 100 and 599",
    );

    const lowMockStatus = buildRewriteRule({
      actions: [{ kind: "mockResponse", status: 99, headers: [], body: "" }],
    });
    expect(validateRewriteRule(lowMockStatus)).not.toBeNull();

    const validMock = buildRewriteRule({
      actions: [
        {
          kind: "mockResponse",
          status: 200,
          headers: [{ name: "Content-Type", value: "application/json" }],
          body: '{"mocked":true}',
        },
      ],
    });
    expect(validateRewriteRule(validMock)).toBeNull();

    const badMockHeader = buildRewriteRule({
      actions: [
        {
          kind: "mockResponse",
          status: 200,
          headers: [{ name: "Bad Header", value: "x" }],
          body: "",
        },
      ],
    });
    expect(validateRewriteRule(badMockHeader)).not.toBeNull();
  });
});

describe("validateProxyConfig", () => {
  it("accepts a valid config", () => {
    expect(validateProxyConfig(buildProxyConfig())).toBeNull();
  });

  it("allows empty passthrough list and IPv6 listen host", () => {
    expect(
      validateProxyConfig(
        buildProxyConfig({ listenHost: "::1", tlsPassthroughHosts: [] }),
      ),
    ).toBeNull();
  });

  it("rejects empty or invalid listen hosts", () => {
    expect(validateProxyConfig(buildProxyConfig({ listenHost: "   " }))).not.toBeNull();
    expect(validateProxyConfig(buildProxyConfig({ listenHost: "127.0.0.1 evil" }))).not.toBeNull();
  });

  it("rejects invalid ports", () => {
    expect(validateProxyConfig(buildProxyConfig({ listenPort: 0 }))).not.toBeNull();
    expect(validateProxyConfig(buildProxyConfig({ listenPort: 65536 }))).not.toBeNull();
    expect(validateProxyConfig(buildProxyConfig({ listenPort: 80.5 }))).not.toBeNull();
  });

  it("rejects invalid capture sizes", () => {
    expect(validateProxyConfig(buildProxyConfig({ maxBodyCaptureBytes: -1 }))).not.toBeNull();
    expect(validateProxyConfig(buildProxyConfig({ maxBodyCaptureBytes: 0 }))).not.toBeNull();
    expect(validateProxyConfig(buildProxyConfig({ maxBodyCaptureBytes: 1.5 }))).not.toBeNull();
    expect(validateProxyConfig(buildProxyConfig({ maxBodyCaptureBytes: Number.NaN }))).not.toBeNull();
  });

  it("validates passthrough host patterns", () => {
    expect(
      validateProxyConfig(
        buildProxyConfig({ tlsPassthroughHosts: ["https://apple.com"] }),
      ),
    ).not.toBeNull();
    expect(
      validateProxyConfig(buildProxyConfig({ tlsPassthroughHosts: ["*foo.com"] })),
    ).not.toBeNull();
    expect(
      validateProxyConfig(buildProxyConfig({ tlsPassthroughHosts: ["*."] })),
    ).not.toBeNull();
    expect(
      validateProxyConfig(buildProxyConfig({ tlsPassthroughHosts: ["*.apple.com", "api.local"] })),
    ).toBeNull();
    expect(
      validateProxyConfig(buildProxyConfig({ tlsPassthroughHosts: ["  "] })),
    ).not.toBeNull();
  });
});
