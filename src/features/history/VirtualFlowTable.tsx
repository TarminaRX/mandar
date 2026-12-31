import { useVirtualizer } from "@tanstack/react-virtual";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactElement,
  type UIEvent,
} from "react";
import type { FlowId, FlowSummary } from "../../domain/types";
import { useLiquidGlass } from "../../components/glass/LiquidGlassContext";
import { classNames } from "../../components/primitives/classNames";
import { findFlowIndex } from "./flowList";
import { FlowRow } from "./FlowRow";
import { resolveRowNavigation } from "./rowNavigation";
import "./VirtualFlowTable.css";

export interface VirtualFlowTableContextMenuPosition {
  readonly x: number;
  readonly y: number;
}

export interface VirtualFlowTableProps {
  readonly flows: readonly FlowSummary[];
  readonly selectedFlowId: FlowId | null;
  readonly onReachOldestFlows: () => void;
  readonly onSelectFlow: (flowId: FlowId) => void;
  readonly onOpenContextMenu: (
    flow: FlowSummary,
    position: VirtualFlowTableContextMenuPosition,
  ) => void;
}

interface FlowColumn {
  readonly key: string;
  readonly label: string;
  readonly ariaLabel: string;
  readonly minWidth: number;
  readonly className?: string;
}

const FLOW_COLUMNS: readonly FlowColumn[] = [
  {
    key: "id",
    label: "#",
    ariaLabel: "ID",
    minWidth: 64,
    className: "flow-table__cell--id",
  },
  { key: "host", label: "Host", ariaLabel: "Host", minWidth: 80 },
  { key: "method", label: "Method", ariaLabel: "Method", minWidth: 64 },
  { key: "path", label: "Path", ariaLabel: "Path", minWidth: 80 },
  { key: "status", label: "Status", ariaLabel: "Status", minWidth: 56 },
  { key: "type", label: "Type", ariaLabel: "Type", minWidth: 56 },
  {
    key: "size",
    label: "Size",
    ariaLabel: "Size",
    minWidth: 56,
    className: "flow-table__cell--numeric",
  },
  {
    key: "time",
    label: "Time",
    ariaLabel: "Time",
    minWidth: 56,
    className: "flow-table__cell--numeric",
  },
];

const ROW_HEIGHT = 24;
const HEADER_HEIGHT = 28;
const OVERSCAN = 12;
// Keeps the selected row clear of the faded bottom edge.
const BOTTOM_PADDING = 20;
const LOAD_OLDER_WITHIN_ROWS = 250;
const MAX_COLUMN_WIDTH = 1200;
const COLUMN_RESIZE_KEYBOARD_STEP = 8;
const COLUMN_RESIZE_KEYBOARD_LARGE_STEP = 32;
const TABLE_HORIZONTAL_PADDING = 20;

function clampColumnWidth(width: number, minWidth: number): number {
  return Math.min(MAX_COLUMN_WIDTH, Math.max(minWidth, width));
}

export function VirtualFlowTable({
  flows,
  selectedFlowId,
  onReachOldestFlows,
  onSelectFlow,
  onOpenContextMenu,
}: VirtualFlowTableProps): ReactElement {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const bodyRef = useRef<HTMLDivElement | null>(null);
  const isAtTopRef = useRef(true);
  const liquidGlass = useLiquidGlass();
  const headerCellRefs = useRef<Array<HTMLDivElement | null>>([]);
  const resizeCleanupRef = useRef<(() => void) | null>(null);
  const [columnWidths, setColumnWidths] = useState<readonly number[] | null>(null);
  const [resizingColumn, setResizingColumn] = useState<number | null>(null);

  useEffect(() => {
    return () => {
      resizeCleanupRef.current?.();
    };
  }, []);

  const getFlowKey = useCallback(
    (index: number): number => flows[index]?.id ?? index,
    [flows],
  );

  const rowVirtualizer = useVirtualizer({
    count: flows.length,
    getItemKey: getFlowKey,
    // Holds the rows being read in place while newer flows arrive above them.
    anchorTo: isAtTopRef.current ? "start" : "end",
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: OVERSCAN,
    scrollMargin: HEADER_HEIGHT,
    scrollPaddingStart: HEADER_HEIGHT,
    scrollPaddingEnd: BOTTOM_PADDING,
    paddingEnd: BOTTOM_PADDING,
  });

  const virtualRows = rowVirtualizer.getVirtualItems();
  const lastRenderedIndex = virtualRows[virtualRows.length - 1]?.index ?? 0;
  const isNearOldestFlow = lastRenderedIndex >= flows.length - LOAD_OLDER_WITHIN_ROWS;

  useEffect(() => {
    if (isNearOldestFlow) {
      onReachOldestFlows();
    }
  }, [flows, isNearOldestFlow, onReachOldestFlows]);

  function handleScroll(event: UIEvent<HTMLDivElement>): void {
    const { scrollTop } = event.currentTarget;
    isAtTopRef.current = scrollTop <= 0;
    if (liquidGlass) {
      bodyRef.current?.style.setProperty("--flow-table-scroll-top", `${scrollTop}px`);
    }
  }

  const handleRowClick = useCallback(
    (flow: FlowSummary): void => {
      scrollRef.current?.focus({ preventScroll: true });
      onSelectFlow(flow.id);
    },
    [onSelectFlow],
  );

  const handleRowContextMenu = useCallback(
    (flow: FlowSummary, event: MouseEvent<HTMLDivElement>): void => {
      event.preventDefault();
      scrollRef.current?.focus({ preventScroll: true });
      onSelectFlow(flow.id);
      onOpenContextMenu(flow, { x: event.clientX, y: event.clientY });
    },
    [onSelectFlow, onOpenContextMenu],
  );

  function handleKeyDown(event: KeyboardEvent<HTMLDivElement>): void {
    const currentIndex = selectedFlowId === null ? -1 : findFlowIndex(flows, selectedFlowId);
    const nextIndex = resolveRowNavigation(event.key, currentIndex, flows.length);
    if (nextIndex === null) {
      return;
    }

    event.preventDefault();
    const nextFlow = flows[nextIndex];
    if (nextFlow === undefined) {
      return;
    }

    onSelectFlow(nextFlow.id);
    rowVirtualizer.scrollToIndex(nextIndex, { align: "auto" });
  }

  function measureColumnWidths(): number[] {
    return FLOW_COLUMNS.map((column, index) => {
      const measuredWidth =
        headerCellRefs.current[index]?.getBoundingClientRect().width ?? 0;
      return measuredWidth > 0 ? Math.round(measuredWidth) : column.minWidth;
    });
  }

  function handleColumnResizePointerDown(
    columnIndex: number,
    event: ReactPointerEvent<HTMLDivElement>,
  ): void {
    if (event.button !== 0) {
      return;
    }

    const column = FLOW_COLUMNS[columnIndex];
    if (column === undefined) {
      return;
    }

    event.preventDefault();
    event.stopPropagation();

    const minWidth = column.minWidth;
    const startWidths = columnWidths ?? measureColumnWidths();
    const startWidth = startWidths[columnIndex] ?? minWidth;
    const startX = event.clientX;

    if (columnWidths === null) {
      setColumnWidths(startWidths);
    }

    resizeCleanupRef.current?.();
    setResizingColumn(columnIndex);

    const previousBodyCursor = document.body.style.cursor;
    document.body.style.cursor = "col-resize";

    function handlePointerMove(moveEvent: PointerEvent): void {
      const deltaX = moveEvent.clientX - startX;
      const nextWidth = Math.round(clampColumnWidth(startWidth + deltaX, minWidth));

      setColumnWidths((currentWidths) => {
        const baseWidths = currentWidths ?? startWidths;
        if ((baseWidths[columnIndex] ?? startWidth) === nextWidth) {
          return baseWidths;
        }

        const updatedWidths = [...baseWidths];
        updatedWidths[columnIndex] = nextWidth;
        return updatedWidths;
      });
    }

    function cleanup(): void {
      window.removeEventListener("pointermove", handlePointerMove);
      window.removeEventListener("pointerup", cleanup);
      window.removeEventListener("pointercancel", cleanup);
      document.body.style.cursor = previousBodyCursor;
      setResizingColumn(null);
      resizeCleanupRef.current = null;
    }

    window.addEventListener("pointermove", handlePointerMove);
    window.addEventListener("pointerup", cleanup);
    window.addEventListener("pointercancel", cleanup);
    resizeCleanupRef.current = cleanup;
  }

  function handleColumnResizeKeyDown(
    columnIndex: number,
    event: KeyboardEvent<HTMLDivElement>,
  ): void {
    const column = FLOW_COLUMNS[columnIndex];
    if (column === undefined) {
      return;
    }

    const step = event.shiftKey
      ? COLUMN_RESIZE_KEYBOARD_LARGE_STEP
      : COLUMN_RESIZE_KEYBOARD_STEP;
    let delta = 0;
    if (event.key === "ArrowLeft") {
      delta = -step;
    } else if (event.key === "ArrowRight") {
      delta = step;
    } else {
      return;
    }

    event.preventDefault();
    event.stopPropagation();

    setColumnWidths((currentWidths) => {
      const widths = currentWidths ?? measureColumnWidths();
      const startWidth = widths[columnIndex] ?? column.minWidth;
      const nextWidth = clampColumnWidth(startWidth + delta, column.minWidth);
      if (nextWidth === widths[columnIndex]) {
        return widths;
      }

      const updatedWidths = [...widths];
      updatedWidths[columnIndex] = nextWidth;
      return updatedWidths;
    });
  }

  const tableStyle: CSSProperties | undefined =
    columnWidths === null
      ? undefined
      : ({
          "--flow-columns": `${columnWidths
            .map((width) => `${width}px`)
            .join(" ")} minmax(0, 1fr)`,
          "--flow-min-width": `${columnWidths.reduce((total, width) => total + width, 0) + TABLE_HORIZONTAL_PADDING}px`,
        } as CSSProperties);

  return (
    <div
      className={classNames(
        "flow-table",
        resizingColumn !== null && "flow-table--resizing",
      )}
      style={tableStyle}
    >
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
        <div className="flow-table__header" role="row" aria-rowindex={1} data-scroll-header>
          {FLOW_COLUMNS.map((column, index) => (
            <div
              key={column.key}
              ref={(node) => {
                headerCellRefs.current[index] = node;
              }}
              role="columnheader"
              className={classNames(
                "flow-table__cell",
                "flow-table__header-cell",
                column.className,
              )}
            >
              <span className="flow-table__header-label">{column.label}</span>
              <div
                role="separator"
                aria-orientation="vertical"
                aria-label={`Resize ${column.ariaLabel} column`}
                aria-valuemin={column.minWidth}
                aria-valuemax={MAX_COLUMN_WIDTH}
                aria-valuenow={columnWidths?.[index]}
                tabIndex={0}
                className={classNames(
                  "flow-table__resize-handle",
                  resizingColumn === index && "is-active",
                )}
                onPointerDown={(event) => handleColumnResizePointerDown(index, event)}
                onKeyDown={(event) => handleColumnResizeKeyDown(index, event)}
              />
            </div>
          ))}
        </div>

        {flows.length === 0 ? (
          <div className="flow-table__empty">No captured flows</div>
        ) : (
          <div
            ref={bodyRef}
            className="flow-table__body"
            style={{ height: `${rowVirtualizer.getTotalSize()}px` }}
            role="rowgroup"
          >
            {virtualRows.map((virtualRow) => {
              const flow = flows[virtualRow.index];
              if (flow === undefined) {
                return null;
              }

              // Counted from the oldest flow so stripes stay put when newer flows arrive.
              const isStriped = (flows.length - virtualRow.index) % 2 === 0;

              return (
                <FlowRow
                  key={flow.id}
                  flow={flow}
                  rowIndex={virtualRow.index}
                  height={virtualRow.size}
                  offsetTop={virtualRow.start - HEADER_HEIGHT}
                  isStriped={isStriped}
                  isSelected={flow.id === selectedFlowId}
                  onClick={handleRowClick}
                  onContextMenu={handleRowContextMenu}
                />
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
