import {
  useCallback,
  useEffect,
  useState,
  useSyncExternalStore,
  type ReactElement,
} from "react";
import { SplitPane } from "../../components/layout/SplitPane";
import {
  ContextMenu,
  type ContextMenuItem,
} from "../../components/primitives/ContextMenu";
import { EmptyState } from "../../components/primitives/EmptyState";
import { Icon } from "../../components/primitives/Icon";
import { formatCurlCommand, formatFlowUrl } from "../../domain/httpFormat";
import { assertNever, type FlowDetail, type FlowId, type FlowSummary } from "../../domain/types";
import { hasWebSocketMessages, isWebSocketFlow } from "../../domain/webSocketMessages";
import {
  deleteFlow,
  getFlowDetail,
} from "../../ipc/flows";
import { FlowInspector } from "./FlowInspector";
import type { FlowHistoryStore } from "./flowHistoryStore";
import { findFlow, findFlowIndex } from "./flowList";
import { useFlowDetail } from "./useFlowDetail";
import type { RuleKind } from "../rules/ruleDrafts";
import {
  VirtualFlowTable,
  type VirtualFlowTableContextMenuPosition,
} from "./VirtualFlowTable";
import "./HistoryView.css";

interface ContextMenuState {
  readonly flowId: FlowId;
  readonly x: number;
  readonly y: number;
}

export interface HistoryViewProps {
  readonly flowHistory: FlowHistoryStore;
  readonly hasActiveFilters: boolean;
  readonly onCreateRuleFromFlow: (kind: RuleKind, flow: FlowSummary) => void;
  readonly onSendToRepeater: (detail: FlowDetail) => void;
  readonly onError: (message: string) => void;
}

const FLOW_CONTEXT_MENU_ITEMS: readonly ContextMenuItem[] = [
  {
    kind: "item",
    id: "send-to-repeater",
    label: "Send to Repeater",
  },
  { kind: "separator", id: "separator-repeater" },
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

const HTTP_ONLY_MENU_ITEM_IDS: ReadonlySet<string> = new Set([
  "send-to-repeater",
  "separator-repeater",
  "separator-rule-actions",
  "create-rewrite",
  "create-intercept",
]);

// Rules and Repeater do not handle WebSockets.
const WEBSOCKET_CONTEXT_MENU_ITEMS = FLOW_CONTEXT_MENU_ITEMS.filter(
  (item) => !HTTP_ONLY_MENU_ITEM_IDS.has(item.id),
);

/** Null unless the response is still arriving. WebSockets load their messages on their own. */
function readLiveBytes(flow: FlowSummary | undefined): number | null {
  const isStillArriving = flow !== undefined && flow.totalMs === null && !isWebSocketFlow(flow);
  return isStillArriving ? flow.responseBytes : null;
}

export function HistoryView({
  flowHistory,
  hasActiveFilters,
  onCreateRuleFromFlow,
  onSendToRepeater,
  onError,
}: HistoryViewProps): ReactElement {
  const { flows } = useSyncExternalStore(flowHistory.subscribe, flowHistory.getHistory);
  const [selectedFlowId, setSelectedFlowId] = useState<FlowId | null>(null);
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);

  const selectedFlow = selectedFlowId === null ? undefined : findFlow(flows, selectedFlowId);
  const detailState = useFlowDetail(selectedFlowId, readLiveBytes(selectedFlow), onError);

  useEffect(() => {
    if (selectedFlowId === null) {
      return;
    }
    if (findFlowIndex(flows, selectedFlowId) === -1) {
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

  const sendFlowToRepeater = useCallback(
    async (flowId: FlowId): Promise<void> => {
      const result = await getFlowDetail(flowId);
      if (!result.ok) {
        onError(result.error.message);
        return;
      }
      onSendToRepeater(result.value);
    },
    [onError, onSendToRepeater],
  );

  const repeatableFlowId =
    selectedFlow === undefined || isWebSocketFlow(selectedFlow) ? null : selectedFlow.id;

  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent): void {
      const isRepeaterShortcut =
        (event.metaKey || event.ctrlKey) &&
        !event.altKey &&
        !event.shiftKey &&
        event.key.toLowerCase() === "r";
      if (!isRepeaterShortcut) {
        return;
      }
      event.preventDefault();
      if (repeatableFlowId !== null && !event.repeat) {
        void sendFlowToRepeater(repeatableFlowId);
      }
    }

    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [repeatableFlowId, sendFlowToRepeater]);

  async function deleteFlowAction(flow: FlowSummary): Promise<void> {
    const result = await deleteFlow(flow.id);
    if (!result.ok) {
      onError(result.error.message);
      return;
    }
    flowHistory.removeFlow(flow.id);
  }

  const handleOpenContextMenu = useCallback(
    (flow: FlowSummary, position: VirtualFlowTableContextMenuPosition): void => {
      setContextMenu({ flowId: flow.id, x: position.x, y: position.y });
    },
    [],
  );

  function handleContextAction(actionId: string): void {
    const flowId = contextMenu?.flowId;
    if (flowId === undefined) {
      return;
    }

    const flow = findFlow(flows, flowId);
    if (flow === undefined) {
      return;
    }

    switch (actionId) {
      case "send-to-repeater":
        void sendFlowToRepeater(flow.id);
        break;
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

  const contextMenuFlow =
    contextMenu === null ? undefined : findFlow(flows, contextMenu.flowId);
  const contextMenuItems =
    contextMenuFlow !== undefined && isWebSocketFlow(contextMenuFlow)
      ? WEBSOCKET_CONTEXT_MENU_ITEMS
      : FLOW_CONTEXT_MENU_ITEMS;

  const latestSummary =
    detailState.kind === "ready" && hasWebSocketMessages(detailState.detail.summary)
      ? (findFlow(flows, detailState.detail.summary.id) ?? null)
      : null;

  function renderInspectorPane(): ReactElement {
    switch (detailState.kind) {
      case "empty":
        return <div className="history-view__placeholder">No Selection</div>;
      case "loading":
        return <div className="history-view__placeholder">Loading</div>;
      case "failed":
        return <EmptyState title="Couldn’t Load Flow" subtitle={detailState.errorMessage} />;
      case "ready":
        return (
          <FlowInspector
            detail={detailState.detail}
            latestSummary={latestSummary}
            onError={onError}
          />
        );
      default:
        return assertNever(detailState);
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
                onReachOldestFlows={flowHistory.loadOlderFlows}
                selectedFlowId={selectedFlowId}
                onSelectFlow={setSelectedFlowId}
                onOpenContextMenu={handleOpenContextMenu}
              />
            }
            secondary={renderInspectorPane()}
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
