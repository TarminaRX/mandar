import {
  validateInterceptRule,
  validateRewriteRule,
} from "../domain/ruleValidation";
import type {
  AppResult,
  InterceptRule,
  RewriteRule,
  RuleId,
  RuleTestInput,
  RuleTestResult,
} from "../domain/types";
import { createIpcError, invokeCommand } from "./client";

export function listInterceptRules(): Promise<AppResult<readonly InterceptRule[]>> {
  return invokeCommand<readonly InterceptRule[]>("list_intercept_rules");
}

export async function saveInterceptRule(
  rule: InterceptRule,
): Promise<AppResult<InterceptRule>> {
  const validationError = validateInterceptRule(rule);
  if (validationError !== null) {
    return {
      ok: false,
      error: createIpcError("validation_error", validationError),
    };
  }

  return invokeCommand<InterceptRule>("save_intercept_rule", { rule });
}

export function deleteInterceptRule(ruleId: RuleId): Promise<AppResult<void>> {
  return invokeCommand<void>("delete_intercept_rule", { ruleId });
}

export function reorderInterceptRules(
  orderedRuleIds: readonly RuleId[],
): Promise<AppResult<void>> {
  return invokeCommand<void>("reorder_intercept_rules", { orderedRuleIds });
}

export function listRewriteRules(): Promise<AppResult<readonly RewriteRule[]>> {
  return invokeCommand<readonly RewriteRule[]>("list_rewrite_rules");
}

export async function saveRewriteRule(rule: RewriteRule): Promise<AppResult<RewriteRule>> {
  const validationError = validateRewriteRule(rule);
  if (validationError !== null) {
    return {
      ok: false,
      error: createIpcError("validation_error", validationError),
    };
  }

  return invokeCommand<RewriteRule>("save_rewrite_rule", { rule });
}

export function deleteRewriteRule(ruleId: RuleId): Promise<AppResult<void>> {
  return invokeCommand<void>("delete_rewrite_rule", { ruleId });
}

export function reorderRewriteRules(
  orderedRuleIds: readonly RuleId[],
): Promise<AppResult<void>> {
  return invokeCommand<void>("reorder_rewrite_rules", { orderedRuleIds });
}

export function testRuleMatch(input: RuleTestInput): Promise<AppResult<RuleTestResult>> {
  return invokeCommand<RuleTestResult>("test_rule_match", { input });
}
