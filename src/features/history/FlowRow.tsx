import { memo, type CSSProperties, type MouseEvent, type ReactElement } from "react";
import { classNames } from "../../components/primitives/classNames";
import { Icon } from "../../components/primitives/Icon";
import {
  classifyStatus,
  formatByteSize,
  formatDurationMs,
} from "../../domain/httpFormat";
import type { FlowSummary } from "../../domain/types";
import { isWebSocketFlow } from "../../domain/webSocketMessages";

export interface FlowRowProps {
  readonly flow: FlowSummary;
  readonly rowIndex: number;
  readonly height: number;
  readonly offsetTop: number;
  readonly isStriped: boolean;
  readonly isSelected: boolean;
  readonly onClick: (flow: FlowSummary) => void;
  readonly onContextMenu: (flow: FlowSummary, event: MouseEvent<HTMLDivElement>) => void;
}

function formatFlowStatus(flow: FlowSummary): string {
  if (flow.status !== null) {
    return String(flow.status);
  }
  if (flow.dropped) {
    return "Dropped";
  }
  if (flow.error !== null) {
    return "Error";
  }
  return "-";
}

function statusToneClass(flow: FlowSummary): string | undefined {
  const statusClass = classifyStatus(flow.status);
  if (statusClass === "4xx") {
    return "flow-table__status--4xx";
  }
  if (statusClass === "5xx" || flow.dropped || flow.error !== null) {
    return "flow-table__status--5xx";
  }
  return undefined;
}

function formatFlowType(flow: FlowSummary): string {
  if (isWebSocketFlow(flow)) {
    return flow.scheme;
  }
  return formatShortMimeType(flow.mimeType);
}

function formatShortMimeType(mimeType: string | null): string {
  if (mimeType === null) {
    return "";
  }
  const mediaType = mimeType.split(";")[0] ?? mimeType;
  const subtype = mediaType.split("/")[1] ?? mediaType;
  return subtype.split("+")[0] ?? subtype;
}

function buildDisplayPath(flow: FlowSummary): string {
  if (flow.query !== null && flow.query.length > 0) {
    return `${flow.path}?${flow.query}`;
  }
  return flow.path.length > 0 ? flow.path : "/";
}

interface FlowRowCellsProps {
  readonly flow: FlowSummary;
}

// New traffic moves every row, so the cells are kept apart from the row's position.
const FlowRowCells = memo(function FlowRowCells({ flow }: FlowRowCellsProps): ReactElement {
  const isModified = flow.autoModified || flow.manualModified;

  return (
    <>
      <div
        role="gridcell"
        className="flow-table__cell flow-table__cell--id flow-table__cell--secondary"
      >
        <span className="flow-table__id tabular-nums">{flow.id}</span>
        {isModified ? (
          <span className="flow-table__modified" title="Modified">
            <Icon name="pencil" />
          </span>
        ) : null}
      </div>
      <div role="gridcell" className="flow-table__cell flow-table__cell--host">
        {flow.host}
      </div>
      <div role="gridcell" className="flow-table__cell flow-table__cell--secondary">
        {flow.method}
      </div>
      <div role="gridcell" className="flow-table__cell flow-table__cell--secondary">
        {buildDisplayPath(flow)}
      </div>
      <div
        role="gridcell"
        className={classNames(
          "flow-table__cell tabular-nums",
          statusToneClass(flow),
        )}
      >
        {formatFlowStatus(flow)}
      </div>
      <div
        role="gridcell"
        className="flow-table__cell flow-table__cell--secondary"
        title={isWebSocketFlow(flow) ? "WebSocket" : (flow.mimeType ?? undefined)}
      >
        {formatFlowType(flow)}
      </div>
      <div
        role="gridcell"
        className="flow-table__cell flow-table__cell--secondary flow-table__cell--numeric tabular-nums"
      >
        {formatByteSize(flow.responseBytes)}
      </div>
      <div
        role="gridcell"
        className="flow-table__cell flow-table__cell--secondary flow-table__cell--numeric tabular-nums"
      >
        {formatDurationMs(flow.totalMs)}
      </div>
    </>
  );
});

export const FlowRow = memo(function FlowRow({
  flow,
  rowIndex,
  height,
  offsetTop,
  isStriped,
  isSelected,
  onClick,
  onContextMenu,
}: FlowRowProps): ReactElement {
  const rowStyle: CSSProperties = {
    height: `${height}px`,
    transform: `translateY(${offsetTop}px)`,
  };

  return (
    <div
      role="row"
      aria-rowindex={rowIndex + 2}
      aria-selected={isSelected}
      className={classNames(
        "flow-table__row",
        isStriped && "flow-table__row--striped",
        isSelected && "is-selected",
      )}
      style={rowStyle}
      onClick={() => onClick(flow)}
      onContextMenu={(event) => onContextMenu(flow, event)}
    >
      <FlowRowCells flow={flow} />
    </div>
  );
});
