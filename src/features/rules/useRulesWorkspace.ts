import { useCallback, useEffect, useRef, useState } from "react";
import type {
  AppResult,
  InterceptRule,
  RewriteRule,
  RuleId,
} from "../../domain/types";
import { isTauriRuntime } from "../../ipc/client";
import {
  listInterceptRules,
  listRewriteRules,
  reorderInterceptRules,
  reorderRewriteRules,
  saveInterceptRule,
  saveRewriteRule,
} from "../../ipc/rules";
import {
  createEmptyInterceptRuleDraft,
  createEmptyRewriteRuleDraft,
  isRewriteRule,
  type RuleDraft,
  type RuleDraftRequest,
  type RuleKind,
} from "./ruleDrafts";
import { parseRulesImport, serializeRulesBundle } from "./rulesJson";

export interface RulesImportSummary {
  readonly interceptRuleCount: number;
  readonly rewriteRuleCount: number;
}

export interface UseRulesWorkspaceOptions {
  readonly onError: (message: string) => void;
  readonly draftRequest: RuleDraftRequest | null;
  readonly onDraftConsumed: () => void;
}

export interface RulesWorkspace {
  readonly section: RuleKind;
  readonly setSection: (section: RuleKind) => void;
  readonly interceptRules: readonly InterceptRule[];
  readonly rewriteRules: readonly RewriteRule[];
  readonly selectedDraft: RuleDraft | null;
  readonly selectedIsNew: boolean;
  readonly nextSortOrder: number;
  readonly selectRule: (ruleId: RuleId) => void;
  readonly createNewRule: () => void;
  readonly handleSaved: (rule: InterceptRule | RewriteRule) => void;
  readonly handleDeleted: (ruleId: RuleId) => void;
  readonly toggleRule: (ruleId: RuleId, enabled: boolean) => Promise<void>;
  readonly reorderRules: (orderedRuleIds: readonly RuleId[]) => Promise<void>;
  readonly reloadRules: () => Promise<void>;
  readonly exportRulesJson: () => string;
  readonly importRulesJson: (jsonText: string) => Promise<AppResult<RulesImportSummary, string>>;
}

function upsertRule<T extends { readonly id: RuleId }>(items: readonly T[], nextRule: T): T[] {
  let found = false;
  const updated = items.map((item) => {
    if (item.id !== nextRule.id) {
      return item;
    }
    found = true;
    return nextRule;
  });

  if (!found) {
    return [...items, nextRule];
  }
  return updated;
}

function sortBySortOrder<T extends { readonly sortOrder: number; readonly id: RuleId }>(
  rules: readonly T[],
): T[] {
  return [...rules].sort((first, second) => {
    if (first.sortOrder !== second.sortOrder) {
      return first.sortOrder - second.sortOrder;
    }
    return first.id.localeCompare(second.id);
  });
}

function orderRules<T extends { readonly id: RuleId }>(
  rules: readonly T[],
  orderedRuleIds: readonly RuleId[],
): T[] {
  const byId = new Map<RuleId, T>();
  for (const rule of rules) {
    byId.set(rule.id, rule);
  }

  const ordered: T[] = [];
  const seen = new Set<RuleId>();

  for (const ruleId of orderedRuleIds) {
    const rule = byId.get(ruleId);
    if (rule !== undefined && !seen.has(ruleId)) {
      ordered.push(rule);
      seen.add(ruleId);
    }
  }

  for (const rule of rules) {
    if (!seen.has(rule.id)) {
      ordered.push(rule);
    }
  }

  return ordered;
}

export function useRulesWorkspace(options: UseRulesWorkspaceOptions): RulesWorkspace {
  const { onError, draftRequest, onDraftConsumed } = options;

  const onErrorRef = useRef(onError);
  onErrorRef.current = onError;

  const onDraftConsumedRef = useRef(onDraftConsumed);
  onDraftConsumedRef.current = onDraftConsumed;

  const [section, setSectionState] = useState<RuleKind>("intercept");
  const [interceptRules, setInterceptRules] = useState<readonly InterceptRule[]>([]);
  const [rewriteRules, setRewriteRules] = useState<readonly RewriteRule[]>([]);
  const [selectedRuleId, setSelectedRuleId] = useState<RuleId | null>(null);
  const [newDraft, setNewDraft] = useState<RuleDraft | null>(null);

  const reloadRules = useCallback(async (): Promise<void> => {
    if (!isTauriRuntime()) {
      return;
    }

    const [interceptResult, rewriteResult] = await Promise.all([
      listInterceptRules(),
      listRewriteRules(),
    ]);

    if (interceptResult.ok) {
      setInterceptRules(interceptResult.value);
    } else {
      onErrorRef.current(interceptResult.error.message);
    }

    if (rewriteResult.ok) {
      setRewriteRules(rewriteResult.value);
    } else {
      onErrorRef.current(rewriteResult.error.message);
    }
  }, []);

  useEffect(() => {
    void reloadRules();
  }, [reloadRules]);

  useEffect(() => {
    if (draftRequest === null) {
      return;
    }

    setSectionState(draftRequest.draft.kind);
    setSelectedRuleId(null);
    setNewDraft(draftRequest.draft);
    onDraftConsumedRef.current();
  }, [draftRequest]);

  useEffect(() => {
    if (newDraft !== null) {
      return;
    }

    const activeList = section === "intercept" ? interceptRules : rewriteRules;
    if (selectedRuleId !== null && activeList.some((rule) => rule.id === selectedRuleId)) {
      return;
    }

    setSelectedRuleId(activeList[0]?.id ?? null);
  }, [interceptRules, newDraft, rewriteRules, section, selectedRuleId]);

  const currentList = section === "intercept" ? interceptRules : rewriteRules;
  const nextSortOrder =
    currentList.reduce((highest, rule) => Math.max(highest, rule.sortOrder), -1) + 1;

  let selectedDraft: RuleDraft | null = null;
  let selectedIsNew = false;

  if (newDraft !== null) {
    selectedDraft = newDraft;
    selectedIsNew = true;
  } else if (section === "intercept") {
    const selected = interceptRules.find((rule) => rule.id === selectedRuleId);
    if (selected !== undefined) {
      selectedDraft = { kind: "intercept", rule: selected };
    }
  } else {
    const selected = rewriteRules.find((rule) => rule.id === selectedRuleId);
    if (selected !== undefined) {
      selectedDraft = { kind: "rewrite", rule: selected };
    }
  }

  const setSection = useCallback((nextSection: RuleKind): void => {
    setSectionState(nextSection);
    setNewDraft(null);
    setSelectedRuleId(null);
  }, []);

  const selectRule = useCallback((ruleId: RuleId): void => {
    setNewDraft(null);
    setSelectedRuleId(ruleId);
  }, []);

  const createNewRule = useCallback((): void => {
    if (section === "intercept") {
      setNewDraft(createEmptyInterceptRuleDraft(nextSortOrder));
    } else {
      setNewDraft(createEmptyRewriteRuleDraft(nextSortOrder));
    }
    setSelectedRuleId(null);
  }, [nextSortOrder, section]);

  const handleSaved = useCallback((savedRule: InterceptRule | RewriteRule): void => {
    if (isRewriteRule(savedRule)) {
      setRewriteRules((previous) => sortBySortOrder(upsertRule(previous, savedRule)));
    } else {
      setInterceptRules((previous) => sortBySortOrder(upsertRule(previous, savedRule)));
    }

    setNewDraft(null);
    setSelectedRuleId(savedRule.id);
  }, []);

  const handleDeleted = useCallback((ruleId: RuleId): void => {
    setInterceptRules((previous) => previous.filter((rule) => rule.id !== ruleId));
    setRewriteRules((previous) => previous.filter((rule) => rule.id !== ruleId));
    setNewDraft(null);
    setSelectedRuleId(null);
  }, []);

  const toggleRule = useCallback(
    async (ruleId: RuleId, enabled: boolean): Promise<void> => {
      if (section === "intercept") {
        const existing = interceptRules.find((rule) => rule.id === ruleId);
        if (existing === undefined) {
          return;
        }

        const optimistic: InterceptRule = { ...existing, enabled };
        setInterceptRules((previous) =>
          previous.map((rule) => (rule.id === ruleId ? optimistic : rule)),
        );

        const result = await saveInterceptRule(optimistic);
        if (!result.ok) {
          setInterceptRules((previous) =>
            previous.map((rule) => (rule.id === ruleId ? existing : rule)),
          );
          onErrorRef.current(result.error.message);
          return;
        }

        setInterceptRules((previous) =>
          previous.map((rule) => (rule.id === ruleId ? result.value : rule)),
        );
        return;
      }

      const existing = rewriteRules.find((rule) => rule.id === ruleId);
      if (existing === undefined) {
        return;
      }

      const optimistic: RewriteRule = { ...existing, enabled };
      setRewriteRules((previous) =>
        previous.map((rule) => (rule.id === ruleId ? optimistic : rule)),
      );

      const result = await saveRewriteRule(optimistic);
      if (!result.ok) {
        setRewriteRules((previous) =>
          previous.map((rule) => (rule.id === ruleId ? existing : rule)),
        );
        onErrorRef.current(result.error.message);
        return;
      }

      setRewriteRules((previous) =>
        previous.map((rule) => (rule.id === ruleId ? result.value : rule)),
      );
    },
    [interceptRules, rewriteRules, section],
  );

  const reorderRules = useCallback(
    async (orderedRuleIds: readonly RuleId[]): Promise<void> => {
      if (section === "intercept") {
        const previous = interceptRules;
        const reordered = orderRules(previous, orderedRuleIds).map((rule, index) => ({
          ...rule,
          sortOrder: index,
        }));
        setInterceptRules(reordered);

        const result = await reorderInterceptRules(reordered.map((rule) => rule.id));
        if (!result.ok) {
          setInterceptRules(previous);
          onErrorRef.current(result.error.message);
        }
        return;
      }

      const previous = rewriteRules;
      const reordered = orderRules(previous, orderedRuleIds).map((rule, index) => ({
        ...rule,
        sortOrder: index,
      }));
      setRewriteRules(reordered);

      const result = await reorderRewriteRules(reordered.map((rule) => rule.id));
      if (!result.ok) {
        setRewriteRules(previous);
        onErrorRef.current(result.error.message);
      }
    },
    [interceptRules, rewriteRules, section],
  );

  const exportRulesJson = useCallback(
    (): string => serializeRulesBundle(interceptRules, rewriteRules),
    [interceptRules, rewriteRules],
  );

  const importRulesJson = useCallback(
    async (jsonText: string): Promise<AppResult<RulesImportSummary, string>> => {
      const parsed = parseRulesImport(jsonText);
      if (!parsed.ok) {
        return parsed;
      }

      let interceptRuleCount = 0;
      for (const rule of parsed.value.interceptRules) {
        const result = await saveInterceptRule(rule);
        if (!result.ok) {
          await reloadRules();
          return {
            ok: false,
            error: `Intercept rule "${rule.name}": ${result.error.message}`,
          };
        }
        interceptRuleCount += 1;
      }

      let rewriteRuleCount = 0;
      for (const rule of parsed.value.rewriteRules) {
        const result = await saveRewriteRule(rule);
        if (!result.ok) {
          await reloadRules();
          return {
            ok: false,
            error: `Rewrite rule "${rule.name}": ${result.error.message}`,
          };
        }
        rewriteRuleCount += 1;
      }

      await reloadRules();

      return {
        ok: true,
        value: {
          interceptRuleCount,
          rewriteRuleCount,
        },
      };
    },
    [reloadRules],
  );

  return {
    section,
    setSection,
    interceptRules,
    rewriteRules,
    selectedDraft,
    selectedIsNew,
    nextSortOrder,
    selectRule,
    createNewRule,
    handleSaved,
    handleDeleted,
    toggleRule,
    reorderRules,
    reloadRules,
    exportRulesJson,
    importRulesJson,
  };
}
