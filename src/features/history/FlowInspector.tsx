import { memo, type ReactElement } from "react";
import {
  buildInspectorMessageFromSnapshot,
  HttpMessageInspector,
  type InspectorMessage,
} from "../../components/http/HttpMessageInspector";
import { SplitPane } from "../../components/layout/SplitPane";
import { EmptyState } from "../../components/primitives/EmptyState";
import type {
  Direction,
  FlowDetail,
  FlowMessageSnapshot,
  FlowSummary,
  OriginalStartLine,
} from "../../domain/types";
import { hasWebSocketMessages, isWebSocketFlow } from "../../domain/webSocketMessages";
import { WebSocketInspector } from "./WebSocketInspector";

export interface FlowInspectorProps {
  readonly detail: FlowDetail;
  /** The live row of a WebSocket flow, whose messages keep arriving. Null for other flows. */
  readonly latestSummary: FlowSummary | null;
  readonly onError: (message: string) => void;
}

function buildMessagePair(
  kind: Direction,
  summary: FlowSummary,
  originalStartLine: OriginalStartLine | null,
  originalSnapshot: FlowMessageSnapshot,
  modifiedSnapshot: FlowMessageSnapshot | null,
): { readonly original: InspectorMessage; readonly modified: InspectorMessage | null } {
  const finalStartLine = buildInspectorMessageFromSnapshot(kind, summary, originalSnapshot);
  const original: InspectorMessage =
    originalStartLine === null || modifiedSnapshot === null
      ? finalStartLine
      : {
          ...finalStartLine,
          method: kind === "request" ? originalStartLine.method : null,
          url: kind === "request" ? originalStartLine.url : null,
          status: kind === "response" ? originalStartLine.status : null,
        };
  const modified =
    modifiedSnapshot === null
      ? null
      : buildInspectorMessageFromSnapshot(kind, summary, modifiedSnapshot);
  return { original, modified };
}

export const FlowInspector = memo(function FlowInspector({
  detail,
  latestSummary,
  onError,
}: FlowInspectorProps): ReactElement {
  // A WebSocket's own size and time cover its messages, not this handshake.
  const isHandshake = isWebSocketFlow(detail.summary);
  const requestPair = buildMessagePair(
    "request",
    detail.summary,
    detail.originalStartLine,
    detail.requestOriginal,
    detail.requestModified,
  );

  const responseOriginalSnapshot = detail.responseOriginal;
  const responsePair =
    responseOriginalSnapshot === null
      ? null
      : buildMessagePair(
          "response",
          detail.summary,
          detail.originalStartLine,
          responseOriginalSnapshot,
          detail.responseModified,
        );

  const responseContent =
    responsePair === null ? (
      <EmptyState
        title="No Response"
        subtitle={
          detail.summary.dropped
            ? "The flow was dropped"
            : detail.summary.error !== null
              ? detail.summary.error
              : "No response was captured"
        }
      />
    ) : (
      <HttpMessageInspector
        kind="response"
        message={responsePair.modified ?? responsePair.original}
        messageKey={detail.summary.id}
        originalMessage={responsePair.modified !== null ? responsePair.original : null}
        modifiedMessage={responsePair.modified}
        mimeType={detail.summary.mimeType}
        byteSize={
          isHandshake ? responsePair.original.sizeBytes : detail.summary.responseBytes
        }
        durationMs={isHandshake ? detail.summary.ttfbMs : detail.summary.totalMs}
      />
    );

  const messagePanes = (
    <SplitPane
      direction="horizontal"
      initialRatio={0.5}
      primaryMinPx={140}
      secondaryMinPx={140}
      primary={
        <HttpMessageInspector
          kind="request"
          message={requestPair.modified ?? requestPair.original}
          messageKey={detail.summary.id}
          originalMessage={requestPair.modified !== null ? requestPair.original : null}
          modifiedMessage={requestPair.modified}
          byteSize={
            isHandshake ? requestPair.original.sizeBytes : detail.summary.requestBytes
          }
        />
      }
      secondary={responseContent}
    />
  );

  if (!hasWebSocketMessages(detail.summary)) {
    return messagePanes;
  }

  return (
    <WebSocketInspector
      key={`websocket:${detail.summary.id}`}
      flow={latestSummary ?? detail.summary}
      handshake={messagePanes}
      onError={onError}
    />
  );
});
