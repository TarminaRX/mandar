import { useVirtualizer } from "@tanstack/react-virtual";
import {
  useRef,
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent,
  type ReactElement,
  type UIEvent,
} from "react";
import {
  classifyStatus,
  formatByteSize,
  formatDurationMs,
} from "../../domain/httpFormat";
import type { FlowId, FlowSummary } from "../../domain/types";
import { classNames } from "../../components/primitives/classNames";
import { Icon } from "../../components/primitives/Icon";
import "./VirtualFlowTable.css";

export interface VirtualFlowTableContextMenuPosition {
  readonly x: number;
  readonly y: number;
}

export interface VirtualFlowTableProps {
  readonly flows: readonly FlowSummary[];
  readonly selectedFlowId: FlowId | null;
  readonly onSelectFlow: (flowId: FlowId) => void;
  readonly onOpenContextMenu: (
    flow: FlowSummary,
    position: VirtualFlowTableContextMenuPosition,
  ) => void;
}

const ROW_HEIGHT = 24;
const HEADER_HEIGHT = 28;
const OVERSCAN = 12;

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

export function VirtualFlowTable({
  flows,
  selectedFlowId,
  onSelectFlow,
  onOpenContextMenu,
}: VirtualFlowTableProps): ReactElement {
  const scrollRef = useRef<HTMLDivElement | null>(null);

  const rowVirtualizer = useVirtualizer({
    count: flows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: OVERSCAN,
    scrollMargin: HEADER_HEIGHT,
  });

  const virtualRows = rowVirtualizer.getVirtualItems();
  const bodyHeight = Math.max(0, rowVirtualizer.getTotalSize() - HEADER_HEIGHT);

  function handleScroll(event: UIEvent<HTMLDivElement>): void {
    const scrollElement = event.currentTarget;
    scrollElement.style.setProperty("--flow-table-scroll-top", `${scrollElement.scrollTop}px`);
  }

  function handleRowClick(flow: FlowSummary): void {
    scrollRef.current?.focus({ preventScroll: true });
    onSelectFlow(flow.id);
  }

  function handleRowContextMenu(flow: FlowSummary, event: MouseEvent<HTMLDivElement>): void {
    event.preventDefault();
    scrollRef.current?.focus({ preventScroll: true });
    onSelectFlow(flow.id);
    onOpenContextMenu(flow, { x: event.clientX, y: event.clientY });
  }

  function handleKeyDown(event: KeyboardEvent<HTMLDivElement>): void {
    if (flows.length === 0) {
      return;
    }

    if (
      event.key !== "ArrowDown" &&
      event.key !== "ArrowUp" &&
      event.key !== "Home" &&
      event.key !== "End"
    ) {
      return;
    }

    event.preventDefault();

    const currentIndex =
      selectedFlowId === null
        ? -1
        : flows.findIndex((flow) => flow.id === selectedFlowId);

    let nextIndex = currentIndex;
    if (event.key === "ArrowDown") {
      nextIndex = Math.min(flows.length - 1, currentIndex + 1);
    } else if (event.key === "ArrowUp") {
      nextIndex = Math.max(0, currentIndex - 1);
    } else if (event.key === "Home") {
      nextIndex = 0;
    } else {
      nextIndex = flows.length - 1;
    }

    const nextFlow = flows[nextIndex];
    if (nextFlow === undefined) {
      return;
    }

    onSelectFlow(nextFlow.id);
    rowVirtualizer.scrollToIndex(nextIndex, { align: "auto" });
  }

  return (
    <div className="flow-table">
      <div
        ref={scrollRef}
        className="flow-table__scroll"
        role="grid"
        aria-label="Captured flows"
        aria-rowcount={flows.length + 1}
        aria-colcount={8}
        tabIndex={0}
        onKeyDown={handleKeyDown}
        onScroll={handleScroll}
      >
        <div className="flow-table__header" role="row" aria-rowindex={1}>
          <div role="columnheader" className="flow-table__cell flow-table__cell--id">
            #
          </div>
          <div role="columnheader" className="flow-table__cell">
            Host
          </div>
          <div role="columnheader" className="flow-table__cell">
            Method
          </div>
          <div role="columnheader" className="flow-table__cell">
            Path
          </div>
          <div role="columnheader" className="flow-table__cell">
            Status
          </div>
          <div role="columnheader" className="flow-table__cell">
            Type
          </div>
          <div role="columnheader" className="flow-table__cell flow-table__cell--numeric">
            Size
          </div>
          <div role="columnheader" className="flow-table__cell flow-table__cell--numeric">
            Time
          </div>
        </div>

        {flows.length === 0 ? (
          <div className="flow-table__empty">No captured flows</div>
        ) : (
          <div
            className="flow-table__body"
            style={{ height: `${bodyHeight}px` }}
            role="rowgroup"
          >
            {virtualRows.map((virtualRow) => {
              const flow = flows[virtualRow.index];
              if (flow === undefined) {
                return null;
              }

              const isSelected = flow.id === selectedFlowId;
              const isModified = flow.autoModified || flow.manualModified;
              const rowStyle: CSSProperties = {
                height: `${virtualRow.size}px`,
                transform: `translateY(${virtualRow.start - HEADER_HEIGHT}px)`,
              };

              return (
                <div
                  key={flow.id}
                  role="row"
                  aria-rowindex={virtualRow.index + 2}
                  aria-selected={isSelected}
                  className={classNames(
                    "flow-table__row",
                    virtualRow.index % 2 === 1 && "flow-table__row--striped",
                    isSelected && "is-selected",
                  )}
                  style={rowStyle}
                  onClick={() => handleRowClick(flow)}
                  onContextMenu={(event) => handleRowContextMenu(flow, event)}
                >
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
                    title={flow.mimeType ?? undefined}
                  >
                    {formatShortMimeType(flow.mimeType)}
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
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
