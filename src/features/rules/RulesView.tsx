import {
  useLayoutEffect,
  useRef,
  useState,
  type DragEvent,
  type KeyboardEvent,
  type ReactElement,
} from "react";
import { SplitPane } from "../../components/layout/SplitPane";
import { useMotionBlur } from "../../components/motion/useMotionBlur";
import { classNames } from "../../components/primitives/classNames";
import { ContextMenu, type ContextMenuItem } from "../../components/primitives/ContextMenu";
import { EmptyState } from "../../components/primitives/EmptyState";
import { Icon } from "../../components/primitives/Icon";
import {
  SegmentedControl,
  type SegmentedControlOption,
} from "../../components/primitives/SegmentedControl";
import { Toggle } from "../../components/primitives/Toggle";
import type { InterceptRule, RewriteRule, RuleId } from "../../domain/types";
import { isRewriteRule, type RuleDraft, type RuleKind } from "./ruleDrafts";
import { RuleEditor } from "./RuleEditor";
import { RuleTester } from "./RuleTester";
import type { RulesWorkspace } from "./useRulesWorkspace";
import "../../components/layout/SourceList.css";
import "./RulesView.css";

export interface RulesViewProps {
  readonly workspace: RulesWorkspace;
  readonly onError: (message: string) => void;
}

interface RowMenuState {
  readonly ruleId: RuleId;
  readonly x: number;
  readonly y: number;
}

const SECTION_OPTIONS: readonly SegmentedControlOption<RuleKind>[] = [
  { value: "intercept", label: "Intercept" },
  { value: "rewrite", label: "Rewrite" },
];

function describeRule(rule: InterceptRule | RewriteRule): string {
  const messageLabel = rule.direction === "request" ? "requests" : "responses";
  if (!isRewriteRule(rule)) {
    return rule.action === "include" ? `Pause ${messageLabel}` : `Let ${messageLabel} through`;
  }

  const actionCount = rule.actions.length;
  return `Rewrite ${messageLabel}, ${actionCount} ${actionCount === 1 ? "action" : "actions"}`;
}

function moveItem<T>(items: readonly T[], fromIndex: number, toIndex: number): T[] | null {
  if (
    fromIndex < 0 ||
    toIndex < 0 ||
    fromIndex >= items.length ||
    toIndex >= items.length ||
    fromIndex === toIndex
  ) {
    return null;
  }

  const next = [...items];
  const [moved] = next.splice(fromIndex, 1);
  if (moved === undefined) {
    return null;
  }
  next.splice(toIndex, 0, moved);
  return next;
}

function buildEditorKey(draft: RuleDraft | null, isNew: boolean): string {
  if (draft === null) {
    return "empty";
  }
  return `${draft.kind}:${draft.rule.id}:${isNew ? "new" : "existing"}`;
}

export function RulesView({ workspace, onError }: RulesViewProps): ReactElement {
  const editorKey = buildEditorKey(workspace.selectedDraft, workspace.selectedIsNew);
  const ruleListRef = useRef<HTMLDivElement | null>(null);
  const editorAreaRef = useRef<HTMLDivElement | null>(null);
  useMotionBlur(ruleListRef, workspace.section, "content");
  useMotionBlur(editorAreaRef, editorKey, "content");

  const splitHostRef = useRef<HTMLDivElement | null>(null);
  const [initialRatio, setInitialRatio] = useState<number | null>(null);
  const [draggedRuleId, setDraggedRuleId] = useState<RuleId | null>(null);
  const [rowMenu, setRowMenu] = useState<RowMenuState | null>(null);
  const [dragOverRuleId, setDragOverRuleId] = useState<RuleId | null>(null);

  useLayoutEffect(() => {
    const hostElement = splitHostRef.current;
    if (hostElement === null) {
      return;
    }
    const width = hostElement.clientWidth;
    if (width <= 0) {
      return;
    }
    const ratio = 240 / Math.max(width - 8, 1);
    setInitialRatio(Math.min(0.5, Math.max(0.15, ratio)));
  }, []);

  const rules: readonly (InterceptRule | RewriteRule)[] =
    workspace.section === "intercept" ? workspace.interceptRules : workspace.rewriteRules;

  function persistOrder(nextRules: readonly (InterceptRule | RewriteRule)[]): void {
    void workspace.reorderRules(nextRules.map((rule) => rule.id));
  }

  function handleMove(ruleId: RuleId, delta: -1 | 1): void {
    const current = [...rules];
    const index = current.findIndex((rule) => rule.id === ruleId);
    if (index < 0) {
      return;
    }

    const reordered = moveItem(current, index, index + delta);
    if (reordered === null) {
      return;
    }
    persistOrder(reordered);
  }

  function handleDragStart(ruleId: RuleId, event: DragEvent<HTMLDivElement>): void {
    setDraggedRuleId(ruleId);
    event.dataTransfer.effectAllowed = "move";
    event.dataTransfer.setData("text/plain", ruleId);
  }

  function handleDragOver(ruleId: RuleId, event: DragEvent<HTMLDivElement>): void {
    if (draggedRuleId === null || draggedRuleId === ruleId) {
      return;
    }
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
    if (dragOverRuleId !== ruleId) {
      setDragOverRuleId(ruleId);
    }
  }

  function handleDrop(targetRuleId: RuleId, event: DragEvent<HTMLDivElement>): void {
    event.preventDefault();
    const draggedId = draggedRuleId;
    setDraggedRuleId(null);
    setDragOverRuleId(null);

    if (draggedId === null || draggedId === targetRuleId) {
      return;
    }

    const current = [...rules];
    const fromIndex = current.findIndex((rule) => rule.id === draggedId);
    const toIndex = current.findIndex((rule) => rule.id === targetRuleId);
    const reordered = moveItem(current, fromIndex, toIndex);
    if (reordered === null) {
      return;
    }
    persistOrder(reordered);
  }

  function handleDragEnd(): void {
    setDraggedRuleId(null);
    setDragOverRuleId(null);
  }

  function handleRowKeyDown(ruleId: RuleId, event: KeyboardEvent<HTMLButtonElement>): void {
    if (!event.altKey) {
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      handleMove(ruleId, -1);
    } else if (event.key === "ArrowDown") {
      event.preventDefault();
      handleMove(ruleId, 1);
    }
  }

  function handleMenuAction(actionId: string): void {
    if (rowMenu === null) {
      return;
    }
    if (actionId === "move-up") {
      handleMove(rowMenu.ruleId, -1);
    } else if (actionId === "move-down") {
      handleMove(rowMenu.ruleId, 1);
    }
  }

  const menuRuleIndex = rules.findIndex((rule) => rule.id === rowMenu?.ruleId);
  const rowMenuItems: readonly ContextMenuItem[] = [
    { kind: "item", id: "move-up", label: "Move Up", disabled: menuRuleIndex <= 0 },
    {
      kind: "item",
      id: "move-down",
      label: "Move Down",
      disabled: menuRuleIndex < 0 || menuRuleIndex === rules.length - 1,
    },
  ];

  const listSection = (
    <div className="rules-list">
      <SegmentedControl<RuleKind>
        options={SECTION_OPTIONS}
        value={workspace.section}
        onChange={workspace.setSection}
        ariaLabel="Rule category"
        className="rules-list__sections"
      />
      <div ref={ruleListRef} className="source-list" role="list" aria-label="Rules">
        {rules.length === 0 ? (
          <p className="source-list__empty">No Rules</p>
        ) : (
          rules.map((rule) => {
            const ruleName = rule.name.length > 0 ? rule.name : "Untitled";
            const isSelected =
              !workspace.selectedIsNew && workspace.selectedDraft?.rule.id === rule.id;
            const isDragOver = dragOverRuleId === rule.id && draggedRuleId !== rule.id;

            return (
              <div
                key={rule.id}
                role="listitem"
                className={classNames(
                  "source-list__row",
                  isSelected && "is-selected",
                  draggedRuleId === rule.id && "is-dragging",
                  isDragOver && "is-drag-over",
                )}
                draggable
                onDragStart={(event) => handleDragStart(rule.id, event)}
                onDragOver={(event) => handleDragOver(rule.id, event)}
                onDrop={(event) => handleDrop(rule.id, event)}
                onDragEnd={handleDragEnd}
                onContextMenu={(event) => {
                  event.preventDefault();
                  setRowMenu({ ruleId: rule.id, x: event.clientX, y: event.clientY });
                }}
              >
                <button
                  type="button"
                  className="source-list__text rules-list__select"
                  aria-current={isSelected ? "true" : undefined}
                  aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
                  onClick={() => workspace.selectRule(rule.id)}
                  onKeyDown={(event) => handleRowKeyDown(rule.id, event)}
                >
                  <span className="source-list__title">{ruleName}</span>
                  <span className="source-list__detail">{describeRule(rule)}</span>
                </button>
                <Toggle
                  checked={rule.enabled}
                  onCheckedChange={(enabled) => {
                    void workspace.toggleRule(rule.id, enabled);
                  }}
                  label={`Enable ${ruleName}`}
                />
              </div>
            );
          })
        )}
      </div>
      <ContextMenu
        open={rowMenu !== null}
        x={rowMenu?.x ?? 0}
        y={rowMenu?.y ?? 0}
        items={rowMenuItems}
        onSelect={handleMenuAction}
        onClose={() => setRowMenu(null)}
        ariaLabel="Rule actions"
      />
    </div>
  );

  return (
    <div className="rules-view">
      <div ref={splitHostRef} className="rules-view__split-host">
        {initialRatio !== null ? (
          <SplitPane
            direction="horizontal"
            initialRatio={initialRatio}
            primaryMinPx={260}
            secondaryMinPx={360}
            primary={listSection}
            secondary={
              <div className="rules-view__right">
                <div ref={editorAreaRef} className="rules-view__editor-area">
                  {workspace.selectedDraft !== null ? (
                    <RuleEditor
                      key={editorKey}
                      draft={workspace.selectedDraft}
                      isNew={workspace.selectedIsNew}
                      nextSortOrder={workspace.nextSortOrder}
                      onSaved={workspace.handleSaved}
                      onDeleted={workspace.handleDeleted}
                      onError={onError}
                    />
                  ) : (
                    <EmptyState
                      icon={<Icon name="rulesLarge" />}
                      title={rules.length === 0 ? "No Rules" : "No Selection"}
                      subtitle={
                        rules.length === 0
                          ? "Add one to pause or rewrite traffic"
                          : "Choose a rule to edit"
                      }
                    />
                  )}
                </div>
                <RuleTester
                  interceptRules={workspace.interceptRules}
                  rewriteRules={workspace.rewriteRules}
                  onError={onError}
                />
              </div>
            }
          />
        ) : null}
      </div>
    </div>
  );
}
