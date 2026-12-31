import { useSyncExternalStore, type ReactElement } from "react";
import type { FlowHistory, FlowHistoryStore } from "./flowHistoryStore";

function formatFlowCount({ flows, hasOlderFlows }: FlowHistory): string | null {
  if (flows.length === 0) {
    return null;
  }
  if (hasOlderFlows) {
    return `${flows.length}+ flows`;
  }
  return flows.length === 1 ? "1 flow" : `${flows.length} flows`;
}

export interface FlowCountProps {
  readonly flowHistory: FlowHistoryStore;
}

export function FlowCount({ flowHistory }: FlowCountProps): ReactElement {
  const history = useSyncExternalStore(flowHistory.subscribe, flowHistory.getHistory);
  return <>{formatFlowCount(history)}</>;
}
