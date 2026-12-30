import type {
  Condition,
  FlowSummary,
  HttpHeader,
  InterceptRule,
  RewriteAction,
  RewriteRule,
  RuleId,
} from "../../domain/types";
import { asRuleId } from "../../domain/types";

export type RuleKind = "intercept" | "rewrite";

export interface InterceptRuleDraft {
  readonly kind: "intercept";
  readonly rule: InterceptRule;
}

export interface RewriteRuleDraft {
  readonly kind: "rewrite";
  readonly rule: RewriteRule;
}

export type RuleDraft = InterceptRuleDraft | RewriteRuleDraft;

export interface RuleDraftRequest {
  readonly token: number;
  readonly draft: RuleDraft;
}

export function isRewriteRule(rule: InterceptRule | RewriteRule): rule is RewriteRule {
  return "actions" in rule;
}

export function createRuleId(): RuleId {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return asRuleId(crypto.randomUUID());
  }

  const randomSuffix = Math.random().toString(16).slice(2, 10);
  return asRuleId(`rule-${Date.now()}-${randomSuffix}`);
}

export function createDefaultCondition(): Condition {
  return {
    field: "host",
    headerName: null,
    matchMode: "contains",
    value: "",
    caseSensitive: false,
    negate: false,
  };
}

export function createDefaultRewriteAction(kind: RewriteAction["kind"]): RewriteAction {
  switch (kind) {
    case "setHeader":
      return { kind, name: "", value: "" };
    case "addHeader":
      return { kind, name: "", value: "" };
    case "removeHeader":
      return { kind, name: "" };
    case "replaceInHeader":
      return { kind, name: "", pattern: "", replacement: "", isRegex: false };
    case "rewritePath":
      return { kind, pattern: "", replacement: "", isRegex: false };
    case "setQueryParam":
      return { kind, key: "", value: "" };
    case "removeQueryParam":
      return { kind, key: "" };
    case "replaceBody":
      return { kind, pattern: "", replacement: "", isRegex: false };
    case "patchJson":
      return { kind, pointer: "", op: "set", valueJson: "null" };
    case "setStatus":
      return { kind, code: 200 };
    case "mockResponse":
      return { kind, status: 200, headers: [], body: "" };
  }
}

export function createEmptyInterceptRuleDraft(sortOrder: number): InterceptRuleDraft {
  return {
    kind: "intercept",
    rule: {
      id: createRuleId(),
      name: "",
      enabled: true,
      sortOrder,
      direction: "request",
      action: "include",
      combinator: "all",
      conditions: [createDefaultCondition()],
    },
  };
}

export function createEmptyRewriteRuleDraft(sortOrder: number): RewriteRuleDraft {
  return {
    kind: "rewrite",
    rule: {
      id: createRuleId(),
      name: "",
      enabled: true,
      sortOrder,
      direction: "request",
      stopOnMatch: false,
      combinator: "all",
      conditions: [createDefaultCondition()],
      actions: [createDefaultRewriteAction("setHeader")],
    },
  };
}

function buildFlowUrlLabel(flow: FlowSummary): string {
  const path = flow.path.length > 0 ? flow.path : "/";
  return `${flow.host}${path}`;
}

export function buildInterceptRuleDraftFromFlow(flow: FlowSummary): InterceptRuleDraft {
  const path = flow.path.length > 0 ? flow.path : "/";
  return {
    kind: "intercept",
    rule: {
      id: createRuleId(),
      name: buildFlowUrlLabel(flow),
      enabled: true,
      sortOrder: 0,
      direction: "request",
      action: "include",
      combinator: "all",
      conditions: [
        {
          field: "host",
          headerName: null,
          matchMode: "exact",
          value: flow.host,
          caseSensitive: false,
          negate: false,
        },
        {
          field: "path",
          headerName: null,
          matchMode: "exact",
          value: path,
          caseSensitive: false,
          negate: false,
        },
      ],
    },
  };
}

export function buildRewriteRuleDraftFromFlow(flow: FlowSummary): RewriteRuleDraft {
  const path = flow.path.length > 0 ? flow.path : "/";
  return {
    kind: "rewrite",
    rule: {
      id: createRuleId(),
      name: `Rewrite ${buildFlowUrlLabel(flow)}`,
      enabled: true,
      sortOrder: 0,
      direction: "request",
      stopOnMatch: false,
      combinator: "all",
      conditions: [
        {
          field: "host",
          headerName: null,
          matchMode: "exact",
          value: flow.host,
          caseSensitive: false,
          negate: false,
        },
        {
          field: "path",
          headerName: null,
          matchMode: "exact",
          value: path,
          caseSensitive: false,
          negate: false,
        },
      ],
      actions: [{ kind: "setHeader", name: "", value: "" }],
    },
  };
}

export function createHeaderPair(name = "", value = ""): HttpHeader {
  return { name, value };
}
