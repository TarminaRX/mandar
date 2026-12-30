import type { ReactElement } from "react";
import { Button } from "../../components/primitives/Button";
import { Icon } from "../../components/primitives/Icon";
import { SelectMenu, type SelectMenuOption } from "../../components/primitives/SelectMenu";
import { TextField } from "../../components/primitives/TextField";
import type { Condition, ConditionField, MatchMode } from "../../domain/types";

type ConditionOperator = `${MatchMode}` | `${MatchMode}:negated`;

const CONDITION_FIELD_OPTIONS: readonly SelectMenuOption<ConditionField>[] = [
  { value: "host", label: "Host" },
  { value: "path", label: "Path" },
  { value: "method", label: "Method" },
  { value: "query", label: "Query" },
  { value: "header", label: "Header" },
  { value: "body", label: "Body" },
  { value: "statusCode", label: "Status" },
  { value: "contentType", label: "Type" },
];

const CONDITION_OPERATOR_OPTIONS: readonly SelectMenuOption<ConditionOperator>[] = [
  { value: "exact", label: "is" },
  { value: "exact:negated", label: "is not" },
  { value: "contains", label: "contains" },
  { value: "contains:negated", label: "does not contain" },
  { value: "glob", label: "matches glob" },
  { value: "glob:negated", label: "does not match glob" },
  { value: "regex", label: "matches regex" },
  { value: "regex:negated", label: "does not match regex" },
];

function operatorFromCondition(condition: Condition): ConditionOperator {
  return condition.negate ? `${condition.matchMode}:negated` : condition.matchMode;
}

function applyOperator(condition: Condition, operator: ConditionOperator): Condition {
  switch (operator) {
    case "exact":
    case "contains":
    case "glob":
    case "regex":
      return { ...condition, matchMode: operator, negate: false };
    case "exact:negated":
      return { ...condition, matchMode: "exact", negate: true };
    case "contains:negated":
      return { ...condition, matchMode: "contains", negate: true };
    case "glob:negated":
      return { ...condition, matchMode: "glob", negate: true };
    case "regex:negated":
      return { ...condition, matchMode: "regex", negate: true };
  }
}

function conditionValuePlaceholder(field: ConditionField): string {
  switch (field) {
    case "host":
      return "api.example.com";
    case "path":
      return "/v1/users";
    case "method":
      return "POST";
    case "query":
      return "debug=1";
    case "header":
      return "Value";
    case "body":
      return "Text";
    case "statusCode":
      return "200";
    case "contentType":
      return "application/json";
  }
}

export interface ConditionListEditorProps {
  readonly conditions: readonly Condition[];
  readonly onChange: (conditions: readonly Condition[]) => void;
}

export function ConditionListEditor({
  conditions,
  onChange,
}: ConditionListEditorProps): ReactElement {
  function updateCondition(index: number, updater: (condition: Condition) => Condition): void {
    onChange(
      conditions.map((condition, conditionIndex) =>
        conditionIndex === index ? updater(condition) : condition,
      ),
    );
  }

  function changeField(index: number, field: ConditionField): void {
    updateCondition(index, (condition) => {
      if (field === "header") {
        return { ...condition, field, headerName: condition.headerName ?? "" };
      }
      return { ...condition, field, headerName: null };
    });
  }

  if (conditions.length === 0) {
    return <div className="form-row rule-editor__empty-row">Matches everything</div>;
  }

  return (
    <>
      {conditions.map((condition, index) => {
        const conditionLabel = `Condition ${index + 1}`;
        return (
          <div key={index} className="form-row rule-editor__condition">
            <div className="rule-editor__condition-fields">
              <SelectMenu<ConditionField>
                options={CONDITION_FIELD_OPTIONS}
                value={condition.field}
                onChange={(field) => changeField(index, field)}
                ariaLabel={`${conditionLabel} field`}
                className="rule-editor__condition-field"
              />

              {condition.field === "header" ? (
                <TextField
                  value={condition.headerName ?? ""}
                  placeholder="Header name"
                  aria-label={`${conditionLabel} header name`}
                  className="rule-editor__condition-header"
                  onChange={(event) => {
                    const headerName = event.currentTarget.value;
                    updateCondition(index, (current) => ({ ...current, headerName }));
                  }}
                />
              ) : null}

              <SelectMenu<ConditionOperator>
                options={CONDITION_OPERATOR_OPTIONS}
                value={operatorFromCondition(condition)}
                onChange={(operator) =>
                  updateCondition(index, (current) => applyOperator(current, operator))
                }
                ariaLabel={`${conditionLabel} operator`}
                className="rule-editor__condition-operator"
              />

              <TextField
                value={condition.value}
                placeholder={conditionValuePlaceholder(condition.field)}
                aria-label={`${conditionLabel} value`}
                className="rule-editor__condition-value"
                onChange={(event) => {
                  const value = event.currentTarget.value;
                  updateCondition(index, (current) => ({ ...current, value }));
                }}
              />
            </div>

            <Button
              aria-pressed={condition.caseSensitive}
              aria-label={`${conditionLabel} match case`}
              title="Match case"
              className="rule-editor__case"
              onClick={() =>
                updateCondition(index, (current) => ({
                  ...current,
                  caseSensitive: !current.caseSensitive,
                }))
              }
            >
              Aa
            </Button>

            <Button
              aria-label={`Remove condition ${index + 1}`}
              leadingIcon={<Icon name="minus" size={16} />}
              onClick={() =>
                onChange(conditions.filter((_, conditionIndex) => conditionIndex !== index))
              }
            />
          </div>
        );
      })}
    </>
  );
}
