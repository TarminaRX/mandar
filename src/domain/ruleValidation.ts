import type {
  Condition,
  Direction,
  InterceptRule,
  JsonPatchOp,
  MatchMode,
  ProxyConfig,
  RewriteAction,
  RewriteRule,
} from "./types";

const HTTP_TOKEN_PATTERN = /^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/;
const HOST_PATTERN = /^[A-Za-z0-9.:\-\[\]]+$/;
const PASSTHROUGH_HOST_PATTERN =
  /^(\*\.)?[A-Za-z0-9]([A-Za-z0-9-]*[A-Za-z0-9])?(\.[A-Za-z0-9]([A-Za-z0-9-]*[A-Za-z0-9])?)*$/;

const VALID_MATCH_MODES: ReadonlySet<MatchMode> = new Set(["exact", "contains", "glob", "regex"]);
const VALID_PATCH_OPS: ReadonlySet<JsonPatchOp> = new Set(["set", "remove"]);

function validateNonEmptyLabel(value: string, label: string): string | null {
  if (value.trim().length === 0) {
    return `${label} must not be empty`;
  }
  if (value.length > 200) {
    return `${label} must be 200 characters or fewer`;
  }
  return null;
}

function validateRegexPattern(pattern: string, label: string): string | null {
  // Rust also accepts leading flags such as (?i) and names groups with (?P<name>).
  const browserPattern = pattern.replace(/^\(\?[imsUux]+\)/, "").replaceAll("(?P<", "(?<");
  try {
    new RegExp(browserPattern);
    return null;
  } catch (error) {
    const message = error instanceof Error ? error.message : "invalid syntax";
    return `${label} is not a valid regular expression: ${message}`;
  }
}

function validateHeaderName(name: string, label: string): string | null {
  if (name.trim().length === 0) {
    return `${label} must not be empty`;
  }
  if (!HTTP_TOKEN_PATTERN.test(name.trim())) {
    return `${label} contains characters not allowed in an HTTP header name`;
  }
  return null;
}

function validateHeaderValue(value: string, label: string): string | null {
  if (/[\r\n]/.test(value)) {
    return `${label} must not contain line breaks`;
  }
  return null;
}

function validateStatusCode(code: number, label: string): string | null {
  if (!Number.isInteger(code) || code < 100 || code > 599) {
    return `${label} must be an integer between 100 and 599`;
  }
  return null;
}

export function validateRegexPatternSyntax(pattern: string): string | null {
  return validateRegexPattern(pattern, "Pattern");
}

export function validateJsonPointerSyntax(pointer: string): string | null {
  if (pointer.length === 0) {
    return null;
  }

  if (!pointer.startsWith("/")) {
    return "JSON pointer must be empty or start with '/'";
  }

  for (let characterIndex = 1; characterIndex < pointer.length; characterIndex += 1) {
    const character = pointer[characterIndex];
    if (character !== "~") {
      continue;
    }
    const nextCharacter = pointer[characterIndex + 1];
    if (nextCharacter !== "0" && nextCharacter !== "1") {
      return "JSON pointer escape sequences must use '~0' or '~1'";
    }
    characterIndex += 1;
  }

  return null;
}

export function validatePort(port: number): string | null {
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    return "Port must be an integer between 1 and 65535";
  }
  return null;
}

function validateCondition(condition: Condition, index: number): string | null {
  const label = `Condition ${index + 1}`;

  if (!VALID_MATCH_MODES.has(condition.matchMode)) {
    return `${label} has an unknown match mode`;
  }

  if (condition.field === "header") {
    if (condition.headerName === null) {
      return `${label} requires a header name`;
    }
    const headerNameError = validateHeaderName(condition.headerName, `${label} header name`);
    if (headerNameError !== null) {
      return headerNameError;
    }
  }

  if (condition.value.trim().length === 0) {
    return `${label} value must not be empty`;
  }

  if (condition.matchMode === "regex") {
    const regexError = validateRegexPattern(condition.value, `${label} pattern`);
    if (regexError !== null) {
      return regexError;
    }
  }

  return null;
}

function validateConditions(conditions: readonly Condition[]): string | null {
  for (let index = 0; index < conditions.length; index += 1) {
    const condition = conditions[index];
    if (condition === undefined) {
      continue;
    }
    const conditionError = validateCondition(condition, index);
    if (conditionError !== null) {
      return conditionError;
    }
  }
  return null;
}

export function validateInterceptRule(rule: InterceptRule): string | null {
  const nameError = validateNonEmptyLabel(rule.name, "Rule name");
  if (nameError !== null) {
    return nameError;
  }

  if (rule.combinator !== "all" && rule.combinator !== "any") {
    return "Combinator must be 'all' or 'any'";
  }

  if (rule.action !== "include" && rule.action !== "exclude") {
    return "Action must be 'include' or 'exclude'";
  }

  return validateConditions(rule.conditions);
}

function validateJsonPatchAction(
  pointer: string,
  op: JsonPatchOp,
  valueJson: string | null,
  label: string,
): string | null {
  const pointerError = validateJsonPointerSyntax(pointer);
  if (pointerError !== null) {
    return `${label}: ${pointerError}`;
  }

  if (!VALID_PATCH_OPS.has(op)) {
    return `${label} has an unknown JSON patch operation`;
  }

  if (op === "set") {
    if (valueJson === null || valueJson.trim().length === 0) {
      return `${label}: PatchJson set requires valueJson`;
    }
    try {
      JSON.parse(valueJson);
    } catch (error) {
      const message = error instanceof Error ? error.message : "invalid JSON";
      return `${label}: valueJson is not valid JSON: ${message}`;
    }
  }

  return null;
}

function validateRewriteAction(
  action: RewriteAction,
  direction: Direction,
  index: number,
): string | null {
  const label = `Action ${index + 1}`;

  switch (action.kind) {
    case "setHeader":
    case "addHeader": {
      const nameError = validateHeaderName(action.name, `${label} header name`);
      if (nameError !== null) {
        return nameError;
      }
      return validateHeaderValue(action.value, `${label} header value`);
    }

    case "removeHeader": {
      return validateHeaderName(action.name, `${label} header name`);
    }

    case "replaceInHeader": {
      const nameError = validateHeaderName(action.name, `${label} header name`);
      if (nameError !== null) {
        return nameError;
      }
      if (action.pattern.length === 0) {
        return `${label} pattern must not be empty`;
      }
      if (action.isRegex) {
        const regexError = validateRegexPattern(action.pattern, `${label} pattern`);
        if (regexError !== null) {
          return regexError;
        }
      }
      return validateHeaderValue(action.replacement, `${label} replacement`);
    }

    case "rewritePath": {
      if (action.pattern.length === 0) {
        return `${label} pattern must not be empty`;
      }
      if (action.isRegex) {
        return validateRegexPattern(action.pattern, `${label} pattern`);
      }
      return null;
    }

    case "setQueryParam": {
      return validateNonEmptyLabel(action.key, `${label} query key`);
    }

    case "removeQueryParam": {
      return validateNonEmptyLabel(action.key, `${label} query key`);
    }

    case "replaceBody": {
      if (action.pattern.length === 0) {
        return `${label} pattern must not be empty`;
      }
      if (action.isRegex) {
        return validateRegexPattern(action.pattern, `${label} pattern`);
      }
      return null;
    }

    case "patchJson": {
      return validateJsonPatchAction(action.pointer, action.op, action.valueJson, label);
    }

    case "setStatus": {
      if (direction !== "response") {
        return `${label}: SetStatus applies to responses only`;
      }
      return validateStatusCode(action.code, `${label} status code`);
    }

    case "mockResponse": {
      if (direction !== "request") {
        return `${label}: MockResponse applies to requests only`;
      }
      const statusError = validateStatusCode(action.status, `${label} status code`);
      if (statusError !== null) {
        return statusError;
      }
      for (let headerIndex = 0; headerIndex < action.headers.length; headerIndex += 1) {
        const header = action.headers[headerIndex];
        if (header === undefined) {
          continue;
        }
        const nameError = validateHeaderName(header.name, `${label} header ${headerIndex + 1} name`);
        if (nameError !== null) {
          return nameError;
        }
        const valueError = validateHeaderValue(
          header.value,
          `${label} header ${headerIndex + 1} value`,
        );
        if (valueError !== null) {
          return valueError;
        }
      }
      return null;
    }

    default: {
      return `${label} has an unknown action kind`;
    }
  }
}

export function validateRewriteRule(rule: RewriteRule): string | null {
  const nameError = validateNonEmptyLabel(rule.name, "Rule name");
  if (nameError !== null) {
    return nameError;
  }

  if (rule.direction !== "request" && rule.direction !== "response") {
    return "Direction must be 'request' or 'response'";
  }

  if (rule.combinator !== "all" && rule.combinator !== "any") {
    return "Combinator must be 'all' or 'any'";
  }

  const conditionsError = validateConditions(rule.conditions);
  if (conditionsError !== null) {
    return conditionsError;
  }

  if (rule.actions.length === 0) {
    return "A rewrite rule must include at least one action";
  }

  for (let index = 0; index < rule.actions.length; index += 1) {
    const action = rule.actions[index];
    if (action === undefined) {
      continue;
    }
    const actionError = validateRewriteAction(action, rule.direction, index);
    if (actionError !== null) {
      return actionError;
    }
  }

  return null;
}

export function validateProxyConfig(config: ProxyConfig): string | null {
  const host = config.listenHost.trim();
  if (host.length === 0) {
    return "Listen host must not be empty";
  }
  if (!HOST_PATTERN.test(host)) {
    return "Listen host contains invalid characters";
  }

  const portError = validatePort(config.listenPort);
  if (portError !== null) {
    return portError;
  }

  if (
    !Number.isInteger(config.maxBodyCaptureBytes) ||
    config.maxBodyCaptureBytes <= 0 ||
    !Number.isFinite(config.maxBodyCaptureBytes)
  ) {
    return "Max body capture size must be a positive integer";
  }

  for (const rawHostPattern of config.tlsPassthroughHosts) {
    const pattern = rawHostPattern.trim();
    if (pattern.length === 0) {
      return "TLS passthrough hosts must not contain empty entries";
    }
    if (!PASSTHROUGH_HOST_PATTERN.test(pattern)) {
      return `Invalid TLS passthrough host pattern: ${pattern}`;
    }
  }

  return null;
}
