import { useEffect, useRef, useState, type ReactElement } from "react";
import type { HttpHeader } from "../../domain/types";
import { Button } from "../primitives/Button";
import { classNames } from "../primitives/classNames";
import { Icon } from "../primitives/Icon";
import "./HeadersTable.css";

export interface HeadersTableProps {
  readonly headers: readonly HttpHeader[];
  readonly onChange?: ((headers: readonly HttpHeader[]) => void) | undefined;
  readonly readOnly?: boolean;
  readonly ariaLabel?: string;
  readonly className?: string;
}

function createRowKeys(count: number, existingKeys: readonly string[], nextId: () => string): string[] {
  const keys = [...existingKeys];
  while (keys.length < count) {
    keys.push(nextId());
  }
  if (keys.length > count) {
    keys.length = count;
  }
  return keys;
}

export function HeadersTable({
  headers,
  onChange,
  readOnly = false,
  ariaLabel = "Headers",
  className,
}: HeadersTableProps): ReactElement {
  const editable = !readOnly && onChange !== undefined;
  const nextRowIdRef = useRef(0);
  const rowKeysRef = useRef<string[]>([]);
  const nameInputRefs = useRef<Array<HTMLInputElement | null>>([]);
  const [pendingFocusIndex, setPendingFocusIndex] = useState<number | null>(null);

  const rowKeys = createRowKeys(headers.length, rowKeysRef.current, () => {
    nextRowIdRef.current += 1;
    return `header-row-${nextRowIdRef.current}`;
  });
  rowKeysRef.current = rowKeys;

  useEffect(() => {
    if (pendingFocusIndex === null) {
      return;
    }
    const targetInput = nameInputRefs.current[pendingFocusIndex];
    if (targetInput !== null && targetInput !== undefined) {
      targetInput.focus();
      setPendingFocusIndex(null);
    }
  }, [pendingFocusIndex, headers.length]);

  function updateHeader(index: number, field: "name" | "value", nextValue: string): void {
    if (onChange === undefined) {
      return;
    }
    const nextHeaders = headers.map((header, headerIndex) => {
      if (headerIndex !== index) {
        return header;
      }
      if (field === "name") {
        return { name: nextValue, value: header.value };
      }
      return { name: header.name, value: nextValue };
    });
    onChange(nextHeaders);
  }

  function removeHeader(index: number): void {
    if (onChange === undefined) {
      return;
    }
    onChange(headers.filter((_, headerIndex) => headerIndex !== index));
  }

  function addHeader(): void {
    if (onChange === undefined) {
      return;
    }
    setPendingFocusIndex(headers.length);
    onChange([...headers, { name: "", value: "" }]);
  }

  return (
    <div className={classNames("headers-table", editable && "headers-table--editable", className)}>
      <div className="headers-table__scroll">
        <table className="headers-table__table" aria-label={ariaLabel}>
          <thead>
            <tr>
              <th
                className="headers-table__column headers-table__column--name"
                scope="col"
                data-scroll-header
              >
                Name
              </th>
              <th className="headers-table__column headers-table__column--value" scope="col">
                Value
              </th>
              {editable ? (
                <th className="headers-table__column headers-table__column--actions" scope="col">
                  <span className="sr-only">Actions</span>
                </th>
              ) : null}
            </tr>
          </thead>
          <tbody>
            {headers.map((header, index) => {
              const rowKey = rowKeys[index] ?? `header-row-fallback-${index}`;
              if (!editable) {
                return (
                  <tr key={rowKey} className="headers-table__row">
                    <td className="headers-table__cell headers-table__name">{header.name}</td>
                    <td className="headers-table__cell headers-table__value">{header.value}</td>
                  </tr>
                );
              }

              return (
                <tr key={rowKey} className="headers-table__row headers-table__row--editable">
                  <td className="headers-table__cell headers-table__cell--input">
                    <input
                      ref={(element) => {
                        nameInputRefs.current[index] = element;
                      }}
                      className="headers-table__input"
                      value={header.name}
                      aria-label={`Header ${index + 1} name`}
                      spellCheck={false}
                      autoComplete="off"
                      autoCapitalize="off"
                      onChange={(event) => updateHeader(index, "name", event.currentTarget.value)}
                    />
                  </td>
                  <td className="headers-table__cell headers-table__cell--input">
                    <input
                      className="headers-table__input"
                      value={header.value}
                      aria-label={`Header ${index + 1} value`}
                      spellCheck={false}
                      autoComplete="off"
                      autoCapitalize="off"
                      onChange={(event) => updateHeader(index, "value", event.currentTarget.value)}
                    />
                  </td>
                  <td className="headers-table__cell headers-table__cell--actions">
                    <button
                      type="button"
                      className="headers-table__remove"
                      aria-label={`Remove header ${header.name.length > 0 ? header.name : index + 1}`}
                      onClick={() => removeHeader(index)}
                    >
                      <Icon name="minus" />
                    </button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>

        {headers.length === 0 && !editable ? (
          <p className="headers-table__empty">No headers</p>
        ) : null}
      </div>

      {editable ? (
        <div className="headers-table__footer">
          <Button
            variant="borderless"
            leadingIcon={<Icon name="plusSmall" />}
            onClick={addHeader}
          >
            Add Header
          </Button>
        </div>
      ) : null}
    </div>
  );
}
