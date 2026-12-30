import { useEffect, useState, type ReactElement, type ReactNode } from "react";
import { CodeEditor } from "../../components/http/CodeEditor";
import { HeadersTable } from "../../components/http/HeadersTable";
import { FormGroup, FormRow, FormSection } from "../../components/layout/FormGroup";
import { PaneHeader } from "../../components/layout/PaneHeader";
import { Button } from "../../components/primitives/Button";
import { Icon } from "../../components/primitives/Icon";
import {
  SegmentedControl,
  type SegmentedControlOption,
} from "../../components/primitives/SegmentedControl";
import {
  SelectMenu,
  type SelectMenuOption,
} from "../../components/primitives/SelectMenu";
import { TextField } from "../../components/primitives/TextField";
import { Toggle } from "../../components/primitives/Toggle";
import {
  validateInterceptRule,
  validateRewriteRule,
} from "../../domain/ruleValidation";
import type {
  Combinator,
  Condition,
  Direction,
  InterceptRule,
  JsonPatchOp,
  RewriteAction,
  RewriteRule,
  RuleActionMode,
  RuleId,
} from "../../domain/types";
import {
  deleteInterceptRule,
  deleteRewriteRule,
  saveInterceptRule,
  saveRewriteRule,
} from "../../ipc/rules";
import { ConditionListEditor } from "./ConditionListEditor";
import {
  createDefaultCondition,
  createDefaultRewriteAction,
  type InterceptRuleDraft,
  type RewriteRuleDraft,
  type RuleDraft,
} from "./ruleDrafts";
import "./RuleEditor.css";

export interface RuleEditorProps {
  readonly draft: RuleDraft;
  readonly isNew: boolean;
  readonly nextSortOrder: number;
  readonly onSaved: (rule: InterceptRule | RewriteRule) => void;
  readonly onDeleted: (ruleId: RuleId) => void;
  readonly onError: (message: string) => void;
}

const DIRECTION_OPTIONS: readonly SelectMenuOption<Direction>[] = [
  { value: "request", label: "Requests" },
  { value: "response", label: "Responses" },
];

const RULE_ACTION_MODE_OPTIONS: readonly SelectMenuOption<RuleActionMode>[] = [
  { value: "include", label: "Pause" },
  { value: "exclude", label: "Let through" },
];

const COMBINATOR_OPTIONS: readonly SelectMenuOption<Combinator>[] = [
  { value: "all", label: "All conditions" },
  { value: "any", label: "Any condition" },
];

const JSON_PATCH_OP_OPTIONS: readonly SegmentedControlOption<JsonPatchOp>[] = [
  { value: "set", label: "Set" },
  { value: "remove", label: "Remove" },
];

const REWRITE_ACTION_OPTIONS: readonly SelectMenuOption<RewriteAction["kind"]>[] = [
  { value: "setHeader", label: "Set Header" },
  { value: "addHeader", label: "Add Header" },
  { value: "removeHeader", label: "Remove Header" },
  { value: "replaceInHeader", label: "Replace in Header" },
  { value: "rewritePath", label: "Rewrite Path" },
  { value: "setQueryParam", label: "Set Query Param" },
  { value: "removeQueryParam", label: "Remove Query Param" },
  { value: "replaceBody", label: "Replace Body" },
  { value: "patchJson", label: "Patch JSON" },
  { value: "setStatus", label: "Set Status" },
  { value: "mockResponse", label: "Mock Response" },
];

function parseDigitsToNumber(value: string): number {
  const digits = value.replace(/[^0-9]/g, "");
  if (digits.length === 0) {
    return 0;
  }
  return Number.parseInt(digits, 10);
}

function statusInputValue(code: number): string {
  return code === 0 ? "" : String(code);
}

interface RuleEditorShellProps {
  readonly name: string;
  readonly isNew: boolean;
  readonly onNameChange: (name: string) => void;
  readonly error: string | null;
  readonly saving: boolean;
  readonly onDelete: () => void;
  readonly onSave: () => void;
  readonly children: ReactNode;
}

function RuleEditorShell({
  name,
  isNew,
  onNameChange,
  error,
  saving,
  onDelete,
  onSave,
  children,
}: RuleEditorShellProps): ReactElement {
  return (
    <div className="rule-editor">
      <PaneHeader
        title={
          <TextField
            value={name}
            placeholder="Untitled"
            aria-label="Rule name"
            autoFocus={isNew}
            className="rule-editor__name"
            onChange={(event) => onNameChange(event.currentTarget.value)}
          />
        }
        actions={
          <>
            <Button variant="destructive" disabled={saving} onClick={onDelete}>
              Delete
            </Button>
            <Button variant="prominent" disabled={saving} onClick={onSave}>
              {saving ? "Saving" : "Save"}
            </Button>
          </>
        }
      />
      {error !== null ? (
        <p className="rule-editor__error" role="alert">
          {error}
        </p>
      ) : null}
      <div className="rule-editor__scroll">
        <div className="rule-editor__sections">{children}</div>
      </div>
    </div>
  );
}

interface RegexFlagProps {
  readonly checked: boolean;
  readonly onChange: (checked: boolean) => void;
  readonly label: string;
}

function RegexFlag({ checked, onChange, label }: RegexFlagProps): ReactElement {
  return (
    <Button aria-pressed={checked} aria-label={label} onClick={() => onChange(!checked)}>
      Regex
    </Button>
  );
}

function renderRewriteActionFields(
  action: RewriteAction,
  index: number,
  onChange: (action: RewriteAction) => void,
): ReactElement {
  const actionLabel = `Action ${index + 1}`;

  switch (action.kind) {
    case "setHeader":
    case "addHeader":
      return (
        <div className="rule-editor__field-grid">
          <TextField
            mono
            value={action.name}
            placeholder="Header name"
            aria-label={`${actionLabel} header name`}
            onChange={(event) => onChange({ ...action, name: event.currentTarget.value })}
          />
          <TextField
            mono
            value={action.value}
            placeholder="Header value"
            aria-label={`${actionLabel} header value`}
            onChange={(event) => onChange({ ...action, value: event.currentTarget.value })}
          />
        </div>
      );

    case "removeHeader":
      return (
        <div className="rule-editor__field-grid">
          <TextField
            mono
            value={action.name}
            placeholder="Header name"
            aria-label={`${actionLabel} header name`}
            onChange={(event) => onChange({ ...action, name: event.currentTarget.value })}
          />
        </div>
      );

    case "replaceInHeader":
      return (
        <>
          <div className="rule-editor__field-grid">
            <TextField
              mono
              value={action.name}
              placeholder="Header name"
              aria-label={`${actionLabel} header name`}
              onChange={(event) => onChange({ ...action, name: event.currentTarget.value })}
            />
            <TextField
              mono
              value={action.pattern}
              placeholder="Pattern"
              aria-label={`${actionLabel} pattern`}
              onChange={(event) => onChange({ ...action, pattern: event.currentTarget.value })}
            />
            <TextField
              mono
              value={action.replacement}
              placeholder="Replacement"
              aria-label={`${actionLabel} replacement`}
              onChange={(event) =>
                onChange({ ...action, replacement: event.currentTarget.value })
              }
            />
          </div>
          <RegexFlag
            checked={action.isRegex}
            onChange={(isRegex) => onChange({ ...action, isRegex })}
            label={`${actionLabel} regular expression`}
          />
        </>
      );

    case "rewritePath":
      return (
        <>
          <div className="rule-editor__field-grid">
            <TextField
              mono
              value={action.pattern}
              placeholder="Pattern"
              aria-label={`${actionLabel} pattern`}
              onChange={(event) => onChange({ ...action, pattern: event.currentTarget.value })}
            />
            <TextField
              mono
              value={action.replacement}
              placeholder="Replacement"
              aria-label={`${actionLabel} replacement`}
              onChange={(event) =>
                onChange({ ...action, replacement: event.currentTarget.value })
              }
            />
          </div>
          <RegexFlag
            checked={action.isRegex}
            onChange={(isRegex) => onChange({ ...action, isRegex })}
            label={`${actionLabel} regular expression`}
          />
        </>
      );

    case "setQueryParam":
      return (
        <div className="rule-editor__field-grid">
          <TextField
            mono
            value={action.key}
            placeholder="Key"
            aria-label={`${actionLabel} query key`}
            onChange={(event) => onChange({ ...action, key: event.currentTarget.value })}
          />
          <TextField
            mono
            value={action.value}
            placeholder="Value"
            aria-label={`${actionLabel} query value`}
            onChange={(event) => onChange({ ...action, value: event.currentTarget.value })}
          />
        </div>
      );

    case "removeQueryParam":
      return (
        <div className="rule-editor__field-grid">
          <TextField
            mono
            value={action.key}
            placeholder="Key"
            aria-label={`${actionLabel} query key`}
            onChange={(event) => onChange({ ...action, key: event.currentTarget.value })}
          />
        </div>
      );

    case "replaceBody":
      return (
        <>
          <div className="rule-editor__field-grid">
            <TextField
              mono
              value={action.pattern}
              placeholder="Pattern"
              aria-label={`${actionLabel} pattern`}
              onChange={(event) => onChange({ ...action, pattern: event.currentTarget.value })}
            />
            <TextField
              mono
              value={action.replacement}
              placeholder="Replacement"
              aria-label={`${actionLabel} replacement`}
              onChange={(event) =>
                onChange({ ...action, replacement: event.currentTarget.value })
              }
            />
          </div>
          <RegexFlag
            checked={action.isRegex}
            onChange={(isRegex) => onChange({ ...action, isRegex })}
            label={`${actionLabel} regular expression`}
          />
        </>
      );

    case "patchJson":
      return (
        <>
          <div className="rule-editor__field-grid">
            <TextField
              mono
              value={action.pointer}
              placeholder="/path/to/value"
              aria-label={`${actionLabel} JSON pointer`}
              onChange={(event) => onChange({ ...action, pointer: event.currentTarget.value })}
            />
            {action.op === "set" ? (
              <TextField
                mono
                value={action.valueJson ?? ""}
                placeholder='JSON value, e.g. "value" or true'
                aria-label={`${actionLabel} JSON value`}
                onChange={(event) =>
                  onChange({ ...action, valueJson: event.currentTarget.value })
                }
              />
            ) : null}
          </div>
          <SegmentedControl<JsonPatchOp>
            options={JSON_PATCH_OP_OPTIONS}
            value={action.op}
            onChange={(op) =>
              onChange({
                ...action,
                op,
                valueJson: op === "set" ? action.valueJson ?? "null" : null,
              })
            }
            ariaLabel={`${actionLabel} JSON patch operation`}
          />
        </>
      );

    case "setStatus":
      return (
        <div className="rule-editor__field-grid">
          <TextField
            mono
            value={statusInputValue(action.code)}
            placeholder="200"
            inputMode="numeric"
            aria-label={`${actionLabel} status code`}
            onChange={(event) =>
              onChange({ ...action, code: parseDigitsToNumber(event.currentTarget.value) })
            }
          />
        </div>
      );

    case "mockResponse":
      return (
        <>
          <div className="rule-editor__field-grid">
            <TextField
              mono
              value={statusInputValue(action.status)}
              placeholder="200"
              inputMode="numeric"
              aria-label={`${actionLabel} status code`}
              onChange={(event) =>
                onChange({ ...action, status: parseDigitsToNumber(event.currentTarget.value) })
              }
            />
          </div>

          <div className="rule-editor__well">
            <HeadersTable
              headers={action.headers}
              onChange={(headers) => onChange({ ...action, headers })}
              ariaLabel={`${actionLabel} mock response headers`}
            />
          </div>

          <div className="rule-editor__well">
            <CodeEditor
              value={action.body}
              onChange={(body) => onChange({ ...action, body })}
              language="json"
              ariaLabel={`${actionLabel} mock response body`}
              placeholder="Response body"
            />
          </div>
        </>
      );
  }
}

interface RewriteActionEditorProps {
  readonly action: RewriteAction;
  readonly index: number;
  readonly onChange: (action: RewriteAction) => void;
  readonly onRemove: () => void;
}

function RewriteActionEditor({
  action,
  index,
  onChange,
  onRemove,
}: RewriteActionEditorProps): ReactElement {
  const actionLabel = `Action ${index + 1}`;

  return (
    <div className="form-row rule-editor__action">
      <div className="rule-editor__action-header">
        <SelectMenu<RewriteAction["kind"]>
          options={REWRITE_ACTION_OPTIONS}
          value={action.kind}
          onChange={(kind) => onChange(createDefaultRewriteAction(kind))}
          ariaLabel={`${actionLabel} kind`}
        />
        <Button
          aria-label={`Remove ${actionLabel.toLowerCase()}`}
          leadingIcon={<Icon name="minus" size={16} />}
          onClick={onRemove}
        />
      </div>
      <div className="rule-editor__action-body">
        {renderRewriteActionFields(action, index, onChange)}
      </div>
    </div>
  );
}

interface InterceptRuleEditorProps {
  readonly draft: InterceptRuleDraft;
  readonly isNew: boolean;
  readonly nextSortOrder: number;
  readonly onSaved: (rule: InterceptRule) => void;
  readonly onDeleted: (ruleId: RuleId) => void;
  readonly onError: (message: string) => void;
}

function InterceptRuleEditor({
  draft,
  isNew,
  nextSortOrder,
  onSaved,
  onDeleted,
  onError,
}: InterceptRuleEditorProps): ReactElement {
  const [name, setName] = useState(draft.rule.name);
  const [direction, setDirection] = useState<Direction>(draft.rule.direction);
  const [action, setAction] = useState<RuleActionMode>(draft.rule.action);
  const [combinator, setCombinator] = useState<Combinator>(draft.rule.combinator);
  const [conditions, setConditions] = useState<readonly Condition[]>(draft.rule.conditions);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    setError(null);
  }, [name, direction, action, combinator, conditions]);

  async function handleSave(): Promise<void> {
    const candidate: InterceptRule = {
      id: draft.rule.id,
      name: name.trim(),
      enabled: draft.rule.enabled,
      sortOrder: isNew ? nextSortOrder : draft.rule.sortOrder,
      direction,
      action,
      combinator,
      conditions,
    };

    const validationError = validateInterceptRule(candidate);
    if (validationError !== null) {
      setError(validationError);
      return;
    }

    setSaving(true);
    const result = await saveInterceptRule(candidate);
    setSaving(false);

    if (!result.ok) {
      setError(result.error.message);
      onError(result.error.message);
      return;
    }

    onSaved(result.value);
  }

  async function handleDelete(): Promise<void> {
    if (isNew) {
      onDeleted(draft.rule.id);
      return;
    }

    setSaving(true);
    const result = await deleteInterceptRule(draft.rule.id);
    setSaving(false);

    if (!result.ok) {
      setError(result.error.message);
      onError(result.error.message);
      return;
    }

    onDeleted(draft.rule.id);
  }

  return (
    <RuleEditorShell
      name={name}
      isNew={isNew}
      onNameChange={setName}
      error={error}
      saving={saving}
      onDelete={() => {
        void handleDelete();
      }}
      onSave={() => {
        void handleSave();
      }}
    >
      <FormSection>
        <FormGroup>
          <FormRow label="Applies to">
            <SelectMenu<Direction>
              options={DIRECTION_OPTIONS}
              value={direction}
              onChange={setDirection}
              variant="plain"
              ariaLabel="Rule direction"
            />
          </FormRow>
          <FormRow label="When matched">
            <SelectMenu<RuleActionMode>
              options={RULE_ACTION_MODE_OPTIONS}
              value={action}
              onChange={setAction}
              variant="plain"
              ariaLabel="Action when matched"
            />
          </FormRow>
          <FormRow label="Match">
            <SelectMenu<Combinator>
              options={COMBINATOR_OPTIONS}
              value={combinator}
              onChange={setCombinator}
              variant="plain"
              ariaLabel="Condition combinator"
            />
          </FormRow>
        </FormGroup>
      </FormSection>

      <FormSection
        title="Conditions"
        footer={
          <Button onClick={() => setConditions([...conditions, createDefaultCondition()])}>
            Add Condition
          </Button>
        }
      >
        <FormGroup>
          <ConditionListEditor conditions={conditions} onChange={setConditions} />
        </FormGroup>
      </FormSection>
    </RuleEditorShell>
  );
}

interface RewriteRuleEditorProps {
  readonly draft: RewriteRuleDraft;
  readonly isNew: boolean;
  readonly nextSortOrder: number;
  readonly onSaved: (rule: RewriteRule) => void;
  readonly onDeleted: (ruleId: RuleId) => void;
  readonly onError: (message: string) => void;
}

function RewriteRuleEditor({
  draft,
  isNew,
  nextSortOrder,
  onSaved,
  onDeleted,
  onError,
}: RewriteRuleEditorProps): ReactElement {
  const [name, setName] = useState(draft.rule.name);
  const [direction, setDirection] = useState<Direction>(draft.rule.direction);
  const [stopOnMatch, setStopOnMatch] = useState(draft.rule.stopOnMatch);
  const [combinator, setCombinator] = useState<Combinator>(draft.rule.combinator);
  const [conditions, setConditions] = useState<readonly Condition[]>(draft.rule.conditions);
  const [actions, setActions] = useState<readonly RewriteAction[]>(draft.rule.actions);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    setError(null);
  }, [name, direction, stopOnMatch, combinator, conditions, actions]);

  function updateAction(index: number, nextAction: RewriteAction): void {
    setActions((previous) =>
      previous.map((action, actionIndex) => (actionIndex === index ? nextAction : action)),
    );
  }

  async function handleSave(): Promise<void> {
    const candidate: RewriteRule = {
      id: draft.rule.id,
      name: name.trim(),
      enabled: draft.rule.enabled,
      sortOrder: isNew ? nextSortOrder : draft.rule.sortOrder,
      direction,
      stopOnMatch,
      combinator,
      conditions,
      actions,
    };

    const validationError = validateRewriteRule(candidate);
    if (validationError !== null) {
      setError(validationError);
      return;
    }

    setSaving(true);
    const result = await saveRewriteRule(candidate);
    setSaving(false);

    if (!result.ok) {
      setError(result.error.message);
      onError(result.error.message);
      return;
    }

    onSaved(result.value);
  }

  async function handleDelete(): Promise<void> {
    if (isNew) {
      onDeleted(draft.rule.id);
      return;
    }

    setSaving(true);
    const result = await deleteRewriteRule(draft.rule.id);
    setSaving(false);

    if (!result.ok) {
      setError(result.error.message);
      onError(result.error.message);
      return;
    }

    onDeleted(draft.rule.id);
  }

  return (
    <RuleEditorShell
      name={name}
      isNew={isNew}
      onNameChange={setName}
      error={error}
      saving={saving}
      onDelete={() => {
        void handleDelete();
      }}
      onSave={() => {
        void handleSave();
      }}
    >
      <FormSection>
        <FormGroup>
          <FormRow label="Applies to">
            <SelectMenu<Direction>
              options={DIRECTION_OPTIONS}
              value={direction}
              onChange={setDirection}
              variant="plain"
              ariaLabel="Rule direction"
            />
          </FormRow>
          <FormRow label="Stop after this rule">
            <Toggle
              checked={stopOnMatch}
              onCheckedChange={setStopOnMatch}
              label="Stop after this rule"
            />
          </FormRow>
          <FormRow label="Match">
            <SelectMenu<Combinator>
              options={COMBINATOR_OPTIONS}
              value={combinator}
              onChange={setCombinator}
              variant="plain"
              ariaLabel="Condition combinator"
            />
          </FormRow>
        </FormGroup>
      </FormSection>

      <FormSection
        title="Conditions"
        footer={
          <Button onClick={() => setConditions([...conditions, createDefaultCondition()])}>
            Add Condition
          </Button>
        }
      >
        <FormGroup>
          <ConditionListEditor conditions={conditions} onChange={setConditions} />
        </FormGroup>
      </FormSection>

      <FormSection
        title="Actions"
        footer={
          <Button
            onClick={() =>
              setActions((previous) => [...previous, createDefaultRewriteAction("setHeader")])
            }
          >
            Add Action
          </Button>
        }
      >
        <FormGroup>
          {actions.length === 0 ? (
            <div className="form-row rule-editor__empty-row">No actions</div>
          ) : (
            actions.map((action, index) => (
              <RewriteActionEditor
                key={index}
                action={action}
                index={index}
                onChange={(nextAction) => updateAction(index, nextAction)}
                onRemove={() =>
                  setActions((previous) =>
                    previous.filter((_, actionIndex) => actionIndex !== index),
                  )
                }
              />
            ))
          )}
        </FormGroup>
      </FormSection>
    </RuleEditorShell>
  );
}

export function RuleEditor(props: RuleEditorProps): ReactElement {
  if (props.draft.kind === "intercept") {
    return (
      <InterceptRuleEditor
        draft={props.draft}
        isNew={props.isNew}
        nextSortOrder={props.nextSortOrder}
        onSaved={props.onSaved}
        onDeleted={props.onDeleted}
        onError={props.onError}
      />
    );
  }

  return (
    <RewriteRuleEditor
      draft={props.draft}
      isNew={props.isNew}
      nextSortOrder={props.nextSortOrder}
      onSaved={props.onSaved}
      onDeleted={props.onDeleted}
      onError={props.onError}
    />
  );
}
