import {
  useEffect,
  useRef,
  useState,
  type ReactElement,
} from "react";
import {
  buildInspectorMessageFromSnapshot,
  HttpMessageInspector,
  type InspectorMessage,
} from "../../components/http/HttpMessageInspector";
import { SplitPane } from "../../components/layout/SplitPane";
import {
  ContextMenu,
  type ContextMenuItem,
} from "../../components/primitives/ContextMenu";
import { EmptyState } from "../../components/primitives/EmptyState";
import { Icon } from "../../components/primitives/Icon";
import { formatCurlCommand, formatFlowUrl } from "../../domain/httpFormat";
import type {
  Direction,
  FlowDetail,
  FlowId,
  FlowMessageSnapshot,
  FlowSummary,
} from "../../domain/types";
import { hasWebSocketMessages, isWebSocketFlow } from "../../domain/webSocketMessages";
import {
  deleteFlow,
  getFlowDetail,
} from "../../ipc/flows";
import type { RuleKind } from "../rules/ruleDrafts";
import {
  VirtualFlowTable,
  type VirtualFlowTableContextMenuPosition,
} from "./VirtualFlowTable";
import { WebSocketInspector } from "./WebSocketInspector";
import "./HistoryView.css";

interface ContextMenuState {
  readonly flowId: FlowId;
  readonly x: number;
  readonly y: number;
}

export interface HistoryViewProps {
  readonly flows: readonly FlowSummary[];
  readonly hasActiveFilters: boolean;
  readonly onFlowDeleted: (flowId: FlowId) => void;
  readonly onCreateRuleFromFlow: (kind: RuleKind, flow: FlowSummary) => void;
  readonly onError: (message: string) => void;
}

const FLOW_CONTEXT_MENU_ITEMS: readonly ContextMenuItem[] = [
  {
    kind: "item",
    id: "copy-url",
    label: "Copy URL",
  },
  {
    kind: "item",
    id: "copy-curl",
    label: "Copy as cURL",
  },
  { kind: "separator", id: "separator-rule-actions" },
  {
    kind: "item",
    id: "create-rewrite",
    label: "Create Rewrite Rule",
  },
  {
    kind: "item",
    id: "create-intercept",
    label: "Create Intercept Rule",
  },
  { kind: "separator", id: "separator-delete" },
  {
    kind: "item",
    id: "delete",
    label: "Delete Flow",
    tone: "destructive",
  },
];

const RULE_MENU_ITEM_IDS: ReadonlySet<string> = new Set([
  "separator-rule-actions",
  "create-rewrite",
  "create-intercept",
]);

// Rules do not apply to WebSockets.
const WEBSOCKET_CONTEXT_MENU_ITEMS = FLOW_CONTEXT_MENU_ITEMS.filter(
  (item) => !RULE_MENU_ITEM_IDS.has(item.id),
);

function buildMessagePair(
  kind: Direction,
  summary: FlowSummary,
  originalSnapshot: FlowMessageSnapshot,
  modifiedSnapshot: FlowMessageSnapshot | null,
): { readonly original: InspectorMessage; readonly modified: InspectorMessage | null } {
  const original = buildInspectorMessageFromSnapshot(kind, summary, originalSnapshot);
  const modified =
    modifiedSnapshot === null
      ? null
      : buildInspectorMessageFromSnapshot(kind, summary, modifiedSnapshot);
  return { original, modified };
}

export function HistoryView({
  flows,
  hasActiveFilters,
  onFlowDeleted,
  onCreateRuleFromFlow,
  onError,
}: HistoryViewProps): ReactElement {
  const [selectedFlowId, setSelectedFlowId] = useState<FlowId | null>(null);
  const [detail, setDetail] = useState<FlowDetail | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<string | null>(null);
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);

  const detailRequestCounterRef = useRef(0);

  const onErrorRef = useRef(onError);
  onErrorRef.current = onError;

  useEffect(() => {
    if (selectedFlowId === null) {
      detailRequestCounterRef.current += 1;
      setDetail(null);
      setDetailLoading(false);
      setDetailError(null);
      return;
    }

    detailRequestCounterRef.current += 1;
    const requestId = detailRequestCounterRef.current;
    let active = true;

    setDetail(null);
    setDetailLoading(true);
    setDetailError(null);

    void getFlowDetail(selectedFlowId).then((result) => {
      if (!active || requestId !== detailRequestCounterRef.current) {
        return;
      }

      setDetailLoading(false);

      if (!result.ok) {
        setDetailError(result.error.message);
        onErrorRef.current(result.error.message);
        return;
      }

      setDetail(result.value);
    });

    return () => {
      active = false;
      detailRequestCounterRef.current += 1;
    };
  }, [selectedFlowId]);

  useEffect(() => {
    if (selectedFlowId === null) {
      return;
    }
    if (!flows.some((flow) => flow.id === selectedFlowId)) {
      setSelectedFlowId(null);
    }
  }, [flows, selectedFlowId]);

  async function copyTextToClipboard(text: string): Promise<void> {
    if (typeof navigator === "undefined" || navigator.clipboard === undefined) {
      onError("Clipboard is unavailable");
      return;
    }

    try {
      await navigator.clipboard.writeText(text);
    } catch (error) {
      const message = error instanceof Error ? error.message : "Clipboard write failed";
      onError(message);
    }
  }

  async function copyFlowAsCurl(flow: FlowSummary): Promise<void> {
    const result = await getFlowDetail(flow.id);
    if (!result.ok) {
      onError(result.error.message);
      return;
    }
    await copyTextToClipboard(formatCurlCommand(result.value));
  }

  async function deleteFlowAction(flow: FlowSummary): Promise<void> {
    const result = await deleteFlow(flow.id);
    if (!result.ok) {
      onError(result.error.message);
      return;
    }
    onFlowDeleted(flow.id);
  }

  function handleOpenContextMenu(
    flow: FlowSummary,
    position: VirtualFlowTableContextMenuPosition,
  ): void {
    setContextMenu({ flowId: flow.id, x: position.x, y: position.y });
  }

  function handleContextAction(actionId: string): void {
    const flowId = contextMenu?.flowId;
    if (flowId === undefined) {
      return;
    }

    const flow = flows.find((candidate) => candidate.id === flowId);
    if (flow === undefined) {
      return;
    }

    switch (actionId) {
      case "copy-url":
        void copyTextToClipboard(formatFlowUrl(flow));
        break;
      case "copy-curl":
        void copyFlowAsCurl(flow);
        break;
      case "create-rewrite":
        onCreateRuleFromFlow("rewrite", flow);
        break;
      case "create-intercept":
        onCreateRuleFromFlow("intercept", flow);
        break;
      case "delete":
        void deleteFlowAction(flow);
        break;
      default:
        break;
    }
  }

  const contextMenuFlow = flows.find((flow) => flow.id === contextMenu?.flowId);
  const contextMenuItems =
    contextMenuFlow !== undefined && isWebSocketFlow(contextMenuFlow)
      ? WEBSOCKET_CONTEXT_MENU_ITEMS
      : FLOW_CONTEXT_MENU_ITEMS;

  let inspectorSection: ReactElement | null = null;
  if (detail !== null) {
    // A WebSocket's own size and time cover its messages, not this handshake.
    const isHandshake = isWebSocketFlow(detail.summary);
    const requestPair = buildMessagePair(
      "request",
      detail.summary,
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
          key={`response:${detail.summary.id}`}
          kind="response"
          message={responsePair.modified ?? responsePair.original}
          originalMessage={responsePair.modified !== null ? responsePair.original : null}
          modifiedMessage={responsePair.modified}
          mimeType={detail.summary.mimeType}
          byteSize={
            isHandshake ? responsePair.original.sizeBytes : detail.summary.responseBytes
          }
          durationMs={isHandshake ? detail.summary.ttfbMs : detail.summary.totalMs}
        />
      );

    inspectorSection = (
      <SplitPane
        direction="horizontal"
        initialRatio={0.5}
        primaryMinPx={140}
        secondaryMinPx={140}
        primary={
          <HttpMessageInspector
            key={`request:${detail.summary.id}`}
            kind="request"
            message={requestPair.modified ?? requestPair.original}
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

    if (hasWebSocketMessages(detail.summary)) {
      const flowId = detail.summary.id;
      const latestSummary = flows.find((flow) => flow.id === flowId) ?? detail.summary;
      inspectorSection = (
        <WebSocketInspector
          key={`websocket:${flowId}`}
          flow={latestSummary}
          handshake={inspectorSection}
          onError={onError}
        />
      );
    }
  }

  return (
    <div className="history-view">
      <div className="history-view__body">
        {flows.length === 0 ? (
          <EmptyState
            icon={<Icon name="historyLarge" />}
            title={hasActiveFilters ? "No Results" : "No Traffic"}
            subtitle={
              hasActiveFilters
                ? "Try a different search or filter"
                : "Requests appear here while the proxy is on"
            }
          />
        ) : (
          <SplitPane
            direction="vertical"
            initialRatio={0.52}
            primaryMinPx={140}
            secondaryMinPx={160}
            primary={
              <VirtualFlowTable
                flows={flows}
                selectedFlowId={selectedFlowId}
                onSelectFlow={setSelectedFlowId}
                onOpenContextMenu={handleOpenContextMenu}
              />
            }
            secondary={
              detailLoading && detail === null ? (
                <div className="history-view__placeholder">Loading</div>
              ) : detailError !== null && detail === null ? (
                <EmptyState
                  title="Couldn’t Load Flow"
                  subtitle={detailError}
                />
              ) : inspectorSection !== null ? (
                inspectorSection
              ) : (
                <div className="history-view__placeholder">No Selection</div>
              )
            }
          />
        )}
      </div>

      <ContextMenu
        open={contextMenu !== null}
        x={contextMenu?.x ?? 0}
        y={contextMenu?.y ?? 0}
        items={contextMenuItems}
        onSelect={handleContextAction}
        onClose={() => setContextMenu(null)}
        ariaLabel="Flow actions"
      />
    </div>
  );
}
