import { useRef, useState, type ReactElement } from "react";
import { PaneHeader } from "../../components/layout/PaneHeader";
import { SplitPane } from "../../components/layout/SplitPane";
import { useMotionBlur } from "../../components/motion/useMotionBlur";
import {
  SegmentedControl,
  type SegmentedControlOption,
} from "../../components/primitives/SegmentedControl";
import { formatDurationMs } from "../../domain/httpFormat";
import type { FlowSummary, WebSocketMessageId } from "../../domain/types";
import { formatMessageCount } from "../../domain/webSocketMessages";
import { useWebSocketMessages } from "./useWebSocketMessages";
import { WebSocketMessageInspector } from "./WebSocketMessageInspector";
import { WebSocketMessageTable } from "./WebSocketMessageTable";
import "./WebSocketInspector.css";

type WebSocketPane = "messages" | "handshake";

const PANE_OPTIONS: readonly SegmentedControlOption<WebSocketPane>[] = [
  { value: "messages", label: "Messages" },
  { value: "handshake", label: "Handshake" },
];

export interface WebSocketInspectorProps {
  readonly flow: FlowSummary;
  readonly handshake: ReactElement;
  readonly onError: (message: string) => void;
}

export function WebSocketInspector({
  flow,
  handshake,
  onError,
}: WebSocketInspectorProps): ReactElement {
  const { messages, loaded } = useWebSocketMessages(flow, onError);
  const [activePane, setActivePane] = useState<WebSocketPane>("messages");
  const contentRef = useRef<HTMLDivElement | null>(null);
  useMotionBlur(contentRef, activePane, "content");
  const [selectedMessageId, setSelectedMessageId] = useState<WebSocketMessageId | null>(null);

  const metadataParts: string[] = [];
  if (loaded) {
    metadataParts.push(formatMessageCount(messages.length));
  }
  if (flow.totalMs !== null) {
    metadataParts.push(formatDurationMs(flow.totalMs));
  }

  const conversation =
    messages.length === 0 ? (
      <div className="history-view__placeholder">{loaded ? "No Messages" : "Loading"}</div>
    ) : (
      <SplitPane
        direction="horizontal"
        initialRatio={0.55}
        primaryMinPx={240}
        secondaryMinPx={140}
        primary={
          <WebSocketMessageTable
            messages={messages}
            selectedMessageId={selectedMessageId}
            onSelectMessage={setSelectedMessageId}
          />
        }
        secondary={
          selectedMessageId === null ? (
            <div className="history-view__placeholder">No Selection</div>
          ) : (
            <WebSocketMessageInspector messageId={selectedMessageId} onError={onError} />
          )
        }
      />
    );

  return (
    <div className="websocket-inspector">
      <PaneHeader
        title="WebSocket"
        metadata={metadataParts.join(", ")}
        actions={
          <SegmentedControl
            options={PANE_OPTIONS}
            value={activePane}
            onChange={setActivePane}
            ariaLabel="WebSocket view"
          />
        }
      />
      {flow.error !== null ? (
        <div className="http-inspector__notice" role="status">
          {flow.error}
        </div>
      ) : null}
      <div ref={contentRef} className="websocket-inspector__content">
        {activePane === "messages" ? conversation : handshake}
      </div>
    </div>
  );
}
