import { useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import { CodeEditor } from "../../components/http/CodeEditor";
import { Button } from "../../components/primitives/Button";
import { formatByteSize, prettyFormatBody } from "../../domain/httpFormat";
import type { WebSocketMessageDetail, WebSocketMessageId } from "../../domain/types";
import {
  formatHexDump,
  isJsonText,
  MAX_HEX_DUMP_BYTES,
  WEBSOCKET_KIND_LABELS,
} from "../../domain/webSocketMessages";
import { getWebSocketMessage } from "../../ipc/flows";

export interface WebSocketMessageInspectorProps {
  readonly messageId: WebSocketMessageId;
  readonly onError: (message: string) => void;
}

function describeMessage(detail: WebSocketMessageDetail): string {
  const parts = [
    WEBSOCKET_KIND_LABELS[detail.summary.kind],
    formatByteSize(detail.summary.sizeBytes),
  ];
  if (detail.payload.kind === "binary" && detail.summary.sizeBytes > MAX_HEX_DUMP_BYTES) {
    parts.push(`first ${formatByteSize(MAX_HEX_DUMP_BYTES)} shown`);
  } else if (detail.isTruncated) {
    parts.push("cut off");
  }
  return parts.join(", ");
}

export function WebSocketMessageInspector({
  messageId,
  onError,
}: WebSocketMessageInspectorProps): ReactElement {
  const [detail, setDetail] = useState<WebSocketMessageDetail | null>(null);
  const [prettyEnabled, setPrettyEnabled] = useState(false);

  const onErrorRef = useRef(onError);
  onErrorRef.current = onError;

  useEffect(() => {
    let active = true;
    void getWebSocketMessage(messageId).then((result) => {
      if (!active) {
        return;
      }
      if (!result.ok) {
        onErrorRef.current(result.error.message);
        return;
      }
      setDetail(result.value);
    });
    return () => {
      active = false;
    };
  }, [messageId]);

  const payload = detail?.payload ?? null;
  const isJson = useMemo(
    () => payload !== null && payload.kind === "text" && isJsonText(payload.text),
    [payload],
  );
  const displayedText = useMemo(() => {
    if (payload === null) {
      return "";
    }
    if (payload.kind === "binary") {
      return formatHexDump(payload.base64);
    }
    return prettyEnabled && isJson
      ? prettyFormatBody(payload.text, "application/json")
      : payload.text;
  }, [payload, prettyEnabled, isJson]);

  return (
    <div className="websocket-message">
      <div className="http-inspector__body-bar">
        <span className="http-inspector__body-meta tabular-nums">
          {detail === null ? "" : describeMessage(detail)}
        </span>
        {isJson ? (
          <Button
            aria-pressed={prettyEnabled}
            onClick={() => setPrettyEnabled((previous) => !previous)}
          >
            Pretty
          </Button>
        ) : null}
      </div>
      <CodeEditor
        value={displayedText}
        language={isJson ? "json" : "text"}
        readOnly
        ariaLabel="WebSocket message"
      />
    </div>
  );
}
