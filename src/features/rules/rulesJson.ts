import { validateInterceptRule, validateRewriteRule } from "../../domain/ruleValidation";
import type {
  AppResult,
  Combinator,
  Condition,
  ConditionField,
  Direction,
  HttpHeader,
  InterceptRule,
  JsonPatchOp,
  MatchMode,
  RewriteAction,
  RewriteRule,
  RuleActionMode,
} from "../../domain/types";
import { asRuleId } from "../../domain/types";

const CONDITION_FIELD_VALUES: ReadonlySet<string> = new Set<ConditionField>([
  "host",
  "path",
  "method",
  "query",
  "header",
  "body",
  "statusCode",
  "contentType",
]);

const MATCH_MODE_VALUES: ReadonlySet<string> = new Set<MatchMode>([
  "exact",
  "contains",
  "glob",
  "regex",
]);

const DIRECTION_VALUES: ReadonlySet<string> = new Set<Direction>(["request", "response"]);
const RULE_ACTION_MODE_VALUES: ReadonlySet<string> = new Set<RuleActionMode>(["include", "exclude"]);
const COMBINATOR_VALUES: ReadonlySet<string> = new Set<Combinator>(["all", "any"]);
const JSON_PATCH_OP_VALUES: ReadonlySet<string> = new Set<JsonPatchOp>(["set", "remove"]);

const REWRITE_ACTION_KINDS: ReadonlySet<string> = new Set<RewriteAction["kind"]>([
  "setHeader",
  "addHeader",
  "removeHeader",
  "replaceInHeader",
  "rewritePath",
  "setQueryParam",
  "removeQueryParam",
  "replaceBody",
  "patchJson",
  "setStatus",
  "mockResponse",
]);

export interface RulesImportPayload {
  readonly interceptRules: readonly InterceptRule[];
  readonly rewriteRules: readonly RewriteRule[];
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function readString(record: Record<string, unknown>, key: string): string | null {
  const value = record[key];
  return typeof value === "string" ? value : null;
}

function readBoolean(record: Record<string, unknown>, key: string): boolean | null {
  const value = record[key];
  return typeof value === "boolean" ? value : null;
}

function readNumber(record: Record<string, unknown>, key: string): number | null {
  const value = record[key];
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function readNullableString(record: Record<string, unknown>, key: string): string | null | undefined {
  const value = record[key];
  if (value === null || value === undefined) {
    return null;
  }
  return typeof value === "string" ? value : undefined;
}

function readConditionField(value: unknown): ConditionField | null {
  return typeof value === "string" && CONDITION_FIELD_VALUES.has(value)
    ? (value as ConditionField)
    : null;
}

function readMatchMode(value: unknown): MatchMode | null {
  return typeof value === "string" && MATCH_MODE_VALUES.has(value)
    ? (value as MatchMode)
    : null;
}

function readDirection(value: unknown): Direction | null {
  return typeof value === "string" && DIRECTION_VALUES.has(value)
    ? (value as Direction)
    : null;
}

function readRuleActionMode(value: unknown): RuleActionMode | null {
  return typeof value === "string" && RULE_ACTION_MODE_VALUES.has(value)
    ? (value as RuleActionMode)
    : null;
}

function readCombinator(value: unknown): Combinator | null {
  return typeof value === "string" && COMBINATOR_VALUES.has(value)
    ? (value as Combinator)
    : null;
}

function readJsonPatchOp(value: unknown): JsonPatchOp | null {
  return typeof value === "string" && JSON_PATCH_OP_VALUES.has(value)
    ? (value as JsonPatchOp)
    : null;
}

function decodeHttpHeaders(value: unknown): HttpHeader[] | null {
  if (!Array.isArray(value)) {
    return null;
  }

  const headers: HttpHeader[] = [];
  for (const entry of value) {
    if (!isRecord(entry)) {
      return null;
    }
    const name = readString(entry, "name");
    const headerValue = readString(entry, "value");
    if (name === null || headerValue === null) {
      return null;
    }
    headers.push({ name, value: headerValue });
  }
  return headers;
}

function decodeCondition(value: unknown): Condition | null {
  if (!isRecord(value)) {
    return null;
  }

  const field = readConditionField(value["field"]);
  const matchMode = readMatchMode(value["matchMode"]);
  const conditionValue = readString(value, "value");
  const caseSensitive = readBoolean(value, "caseSensitive");
  const negate = readBoolean(value, "negate");
  const headerName = readNullableString(value, "headerName");

  if (
    field === null ||
    matchMode === null ||
    conditionValue === null ||
    caseSensitive === null ||
    negate === null ||
    headerName === undefined
  ) {
    return null;
  }

  return {
    field,
    headerName,
    matchMode,
    value: conditionValue,
    caseSensitive,
    negate,
  };
}

function decodeConditionList(value: unknown): Condition[] | null {
  if (!Array.isArray(value)) {
    return null;
  }

  const conditions: Condition[] = [];
  for (const entry of value) {
    const condition = decodeCondition(entry);
    if (condition === null) {
      return null;
    }
    conditions.push(condition);
  }
  return conditions;
}

function decodeRewriteAction(value: unknown): RewriteAction | null {
  if (!isRecord(value)) {
    return null;
  }

  const rawKind = value["kind"];
  if (typeof rawKind !== "string" || !REWRITE_ACTION_KINDS.has(rawKind)) {
    return null;
  }
  const kind = rawKind as RewriteAction["kind"];

  switch (kind) {
    case "setHeader":
    case "addHeader": {
      const name = readString(value, "name");
      const headerValue = readString(value, "value");
      if (name === null || headerValue === null) {
        return null;
      }
      return { kind, name, value: headerValue };
    }

    case "removeHeader": {
      const name = readString(value, "name");
      return name === null ? null : { kind, name };
    }

    case "replaceInHeader": {
      const name = readString(value, "name");
      const pattern = readString(value, "pattern");
      const replacement = readString(value, "replacement");
      const isRegex = readBoolean(value, "isRegex");
      if (name === null || pattern === null || replacement === null || isRegex === null) {
        return null;
      }
      return { kind, name, pattern, replacement, isRegex };
    }

    case "rewritePath": {
      const pattern = readString(value, "pattern");
      const replacement = readString(value, "replacement");
      const isRegex = readBoolean(value, "isRegex");
      if (pattern === null || replacement === null || isRegex === null) {
        return null;
      }
      return { kind, pattern, replacement, isRegex };
    }

    case "setQueryParam": {
      const key = readString(value, "key");
      const paramValue = readString(value, "value");
      if (key === null || paramValue === null) {
        return null;
      }
      return { kind, key, value: paramValue };
    }

    case "removeQueryParam": {
      const key = readString(value, "key");
      return key === null ? null : { kind, key };
    }

    case "replaceBody": {
      const pattern = readString(value, "pattern");
      const replacement = readString(value, "replacement");
      const isRegex = readBoolean(value, "isRegex");
      if (pattern === null || replacement === null || isRegex === null) {
        return null;
      }
      return { kind, pattern, replacement, isRegex };
    }

    case "patchJson": {
      const pointer = readString(value, "pointer");
      const op = readJsonPatchOp(value["op"]);
      const valueJson = readNullableString(value, "valueJson");
      if (pointer === null || op === null || valueJson === undefined) {
        return null;
      }
      return { kind, pointer, op, valueJson };
    }

    case "setStatus": {
      const code = readNumber(value, "code");
      if (code === null) {
        return null;
      }
      return { kind, code };
    }

    case "mockResponse": {
      const status = readNumber(value, "status");
      const headers = decodeHttpHeaders(value["headers"]);
      const body = readString(value, "body");
      if (status === null || headers === null || body === null) {
        return null;
      }
      return { kind, status, headers, body };
    }
  }
}

function decodeRewriteActionList(value: unknown): RewriteAction[] | null {
  if (!Array.isArray(value)) {
    return null;
  }

  const actions: RewriteAction[] = [];
  for (const entry of value) {
    const action = decodeRewriteAction(entry);
    if (action === null) {
      return null;
    }
    actions.push(action);
  }
  return actions;
}

function decodeInterceptRule(value: unknown): InterceptRule | null {
  if (!isRecord(value)) {
    return null;
  }

  const id = readString(value, "id");
  const name = readString(value, "name");
  const enabled = readBoolean(value, "enabled");
  const sortOrder = readNumber(value, "sortOrder");
  const direction = readDirection(value["direction"]);
  const action = readRuleActionMode(value["action"]);
  const combinator = readCombinator(value["combinator"]);
  const conditions = decodeConditionList(value["conditions"]);

  if (
    id === null ||
    name === null ||
    enabled === null ||
    sortOrder === null ||
    direction === null ||
    action === null ||
    combinator === null ||
    conditions === null
  ) {
    return null;
  }

  return {
    id: asRuleId(id),
    name,
    enabled,
    sortOrder,
    direction,
    action,
    combinator,
    conditions,
  };
}

function decodeRewriteRule(value: unknown): RewriteRule | null {
  if (!isRecord(value)) {
    return null;
  }

  const id = readString(value, "id");
  const name = readString(value, "name");
  const enabled = readBoolean(value, "enabled");
  const sortOrder = readNumber(value, "sortOrder");
  const direction = readDirection(value["direction"]);
  const stopOnMatch = readBoolean(value, "stopOnMatch");
  const combinator = readCombinator(value["combinator"]);
  const conditions = decodeConditionList(value["conditions"]);
  const actions = decodeRewriteActionList(value["actions"]);

  if (
    id === null ||
    name === null ||
    enabled === null ||
    sortOrder === null ||
    direction === null ||
    stopOnMatch === null ||
    combinator === null ||
    conditions === null ||
    actions === null
  ) {
    return null;
  }

  return {
    id: asRuleId(id),
    name,
    enabled,
    sortOrder,
    direction,
    stopOnMatch,
    combinator,
    conditions,
    actions,
  };
}

export function serializeRulesBundle(
  interceptRules: readonly InterceptRule[],
  rewriteRules: readonly RewriteRule[],
): string {
  return JSON.stringify(
    {
      version: 1,
      exportedAtMs: Date.now(),
      interceptRules,
      rewriteRules,
    },
    null,
    2,
  );
}

export function parseRulesImport(jsonText: string): AppResult<RulesImportPayload, string> {
  if (jsonText.trim().length === 0) {
    return { ok: false, error: "Rules JSON is empty" };
  }

  let parsedValue: unknown;
  try {
    parsedValue = JSON.parse(jsonText);
  } catch (error) {
    const message = error instanceof Error ? error.message : "invalid JSON";
    return { ok: false, error: `Invalid JSON: ${message}` };
  }

  if (!isRecord(parsedValue)) {
    return { ok: false, error: "Rules JSON must be an object" };
  }

  const interceptRaw = parsedValue["interceptRules"] ?? [];
  const rewriteRaw = parsedValue["rewriteRules"] ?? [];

  if (!Array.isArray(interceptRaw) || !Array.isArray(rewriteRaw)) {
    return { ok: false, error: "Rules JSON must contain interceptRules and rewriteRules arrays" };
  }

  const interceptRules: InterceptRule[] = [];
  for (let index = 0; index < interceptRaw.length; index += 1) {
    const decoded = decodeInterceptRule(interceptRaw[index]);
    if (decoded === null) {
      return { ok: false, error: `Invalid intercept rule at index ${index}` };
    }
    const validationError = validateInterceptRule(decoded);
    if (validationError !== null) {
      return { ok: false, error: `Intercept rule ${index + 1}: ${validationError}` };
    }
    interceptRules.push(decoded);
  }

  const rewriteRules: RewriteRule[] = [];
  for (let index = 0; index < rewriteRaw.length; index += 1) {
    const decoded = decodeRewriteRule(rewriteRaw[index]);
    if (decoded === null) {
      return { ok: false, error: `Invalid rewrite rule at index ${index}` };
    }
    const validationError = validateRewriteRule(decoded);
    if (validationError !== null) {
      return { ok: false, error: `Rewrite rule ${index + 1}: ${validationError}` };
    }
    rewriteRules.push(decoded);
  }

  if (interceptRules.length === 0 && rewriteRules.length === 0) {
    return { ok: false, error: "No rules found in JSON" };
  }

  return {
    ok: true,
    value: {
      interceptRules,
      rewriteRules,
    },
  };
}
