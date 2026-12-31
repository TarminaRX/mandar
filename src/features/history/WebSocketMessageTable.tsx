import { useVirtualizer } from "@tanstack/react-virtual";
import {
  useLayoutEffect,
  useRef,
  type KeyboardEvent,
  type ReactElement,
  type UIEvent,
} from "react";
import { classNames } from "../../components/primitives/classNames";
import { formatByteSize } from "../../domain/httpFormat";
import type { WebSocketMessageId, WebSocketMessageSummary } from "../../domain/types";
import { formatClockTime, WEBSOCKET_SENDER_LABELS } from "../../domain/webSocketMessages";
import { resolveRowNavigation } from "./rowNavigation";
import "./VirtualFlowTable.css";

const ROW_HEIGHT = 24;
const HEADER_HEIGHT = 28;
const OVERSCAN = 12;
// Keeps the newest row clear of the faded bottom edge.
const BOTTOM_PADDING = 20;

export interface WebSocketMessageTableProps {
  readonly messages: readonly WebSocketMessageSummary[];
  readonly selectedMessageId: WebSocketMessageId | null;
  readonly onSelectMessage: (messageId: WebSocketMessageId) => void;
}

function formatPreview(message: WebSocketMessageSummary): string {
  return message.kind === "close" ? `Closed: ${message.preview}` : message.preview;
}

export function WebSocketMessageTable({
  messages,
  selectedMessageId,
  onSelectMessage,
}: WebSocketMessageTableProps): ReactElement {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const followsNewestRef = useRef(true);

  const rowVirtualizer = useVirtualizer({
    count: messages.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: OVERSCAN,
    scrollMargin: HEADER_HEIGHT,
    scrollPaddingStart: HEADER_HEIGHT,
    scrollPaddingEnd: BOTTOM_PADDING,
    paddingEnd: BOTTOM_PADDING,
  });

  useLayoutEffect(() => {
    const scrollElement = scrollRef.current;
    if (scrollElement !== null && followsNewestRef.current) {
      scrollElement.scrollTop = scrollElement.scrollHeight;
    }
  }, [messages.length]);

  function handleScroll(event: UIEvent<HTMLDivElement>): void {
    const { scrollHeight, scrollTop, clientHeight } = event.currentTarget;
    followsNewestRef.current = scrollHeight - scrollTop - clientHeight < ROW_HEIGHT;
  }

  function handleRowClick(message: WebSocketMessageSummary): void {
    scrollRef.current?.focus({ preventScroll: true });
    onSelectMessage(message.id);
  }

  function handleKeyDown(event: KeyboardEvent<HTMLDivElement>): void {
    const currentIndex = messages.findIndex((message) => message.id === selectedMessageId);
    const nextIndex = resolveRowNavigation(event.key, currentIndex, messages.length);
    if (nextIndex === null) {
      return;
    }

    event.preventDefault();
    const nextMessage = messages[nextIndex];
    if (nextMessage === undefined) {
      return;
    }
    onSelectMessage(nextMessage.id);
    rowVirtualizer.scrollToIndex(nextIndex, { align: "auto" });
  }

  return (
    <div className="flow-table websocket-messages">
      <div
        ref={scrollRef}
        className="flow-table__scroll"
        role="grid"
        aria-label="WebSocket messages"
        aria-rowcount={messages.length + 1}
        aria-colcount={4}
        tabIndex={0}
        onKeyDown={handleKeyDown}
        onScroll={handleScroll}
      >
        <div className="flow-table__header" role="row" aria-rowindex={1} data-scroll-header>
          <div role="columnheader" className="flow-table__cell flow-table__cell--id">
            Time
          </div>
          <div role="columnheader" className="flow-table__cell">
            Direction
          </div>
          <div role="columnheader" className="flow-table__cell">
            Message
          </div>
          <div role="columnheader" className="flow-table__cell flow-table__cell--numeric">
            Size
          </div>
        </div>

        <div
          className="flow-table__body"
          style={{ height: `${rowVirtualizer.getTotalSize()}px` }}
          role="rowgroup"
        >
          {rowVirtualizer.getVirtualItems().map((virtualRow) => {
            const message = messages[virtualRow.index];
            if (message === undefined) {
              return null;
            }

            const isSelected = message.id === selectedMessageId;
            return (
              <div
                key={message.id}
                role="row"
                aria-rowindex={virtualRow.index + 2}
                aria-selected={isSelected}
                className={classNames(
                  "flow-table__row",
                  virtualRow.index % 2 === 1 && "flow-table__row--striped",
                  isSelected && "is-selected",
                )}
                style={{
                  height: `${virtualRow.size}px`,
                  transform: `translateY(${virtualRow.start - HEADER_HEIGHT}px)`,
                }}
                onClick={() => handleRowClick(message)}
              >
                <div
                  role="gridcell"
                  className="flow-table__cell flow-table__cell--id flow-table__cell--secondary tabular-nums"
                >
                  {formatClockTime(message.capturedAtMs)}
                </div>
                <div role="gridcell" className="flow-table__cell flow-table__cell--secondary">
                  {WEBSOCKET_SENDER_LABELS[message.sender]}
                </div>
                <div role="gridcell" className="flow-table__cell websocket-messages__preview">
                  {formatPreview(message)}
                </div>
                <div
                  role="gridcell"
                  className="flow-table__cell flow-table__cell--secondary flow-table__cell--numeric tabular-nums"
                >
                  {formatByteSize(message.sizeBytes)}
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
