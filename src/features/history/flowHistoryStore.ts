import type { FlowBatchEvent, FlowFilter, FlowId, IpcError } from "../../domain/types";
import { queryFlows } from "../../ipc/flows";
import {
  flowMatchesFilter,
  mergeFlows,
  selectVisibleUpdates,
  sortNewestFirst,
  type FlowList,
} from "./flowList";

export const FLOW_PAGE_SIZE = 500;
export const MAX_LOADED_FLOWS = 100_000;

export const EMPTY_FLOW_FILTER: FlowFilter = {
  host: null,
  method: null,
  statusClass: null,
  search: null,
  modifiedOnly: false,
};

export interface FlowHistory {
  readonly flows: FlowList;
  readonly hasOlderFlows: boolean;
}

export interface FlowHistoryStore {
  readonly subscribe: (onChange: () => void) => () => void;
  readonly getHistory: () => FlowHistory;
  readonly setFilter: (filter: FlowFilter) => void;
  readonly reload: () => Promise<void>;
  readonly loadOlderFlows: () => Promise<void>;
  readonly applyBatch: (batch: FlowBatchEvent) => void;
  readonly removeFlow: (flowId: FlowId) => void;
  readonly clear: () => void;
}

const EMPTY_HISTORY: FlowHistory = { flows: [], hasOlderFlows: false };

/** Lives outside React state so live traffic only redraws what shows it. */
export function createFlowHistoryStore(onError: (error: IpcError) => void): FlowHistoryStore {
  const listeners = new Set<() => void>();
  let history = EMPTY_HISTORY;
  let activeFilter = EMPTY_FLOW_FILTER;
  let reloadRequestId = 0;
  let listGeneration = 0;
  let loadingOlderFlows = false;
  let reloadPending = false;
  let batchesDuringReload: FlowBatchEvent[] = [];

  function publish(nextHistory: FlowHistory): void {
    history = nextHistory;
    for (const listener of listeners) {
      listener();
    }
  }

  function replaceList(nextHistory: FlowHistory): void {
    listGeneration += 1;
    loadingOlderFlows = false;
    publish(nextHistory);
  }

  function setFilter(filter: FlowFilter): void {
    activeFilter = filter;
    reloadPending = true;
    reloadRequestId += 1;
    listGeneration += 1;
    loadingOlderFlows = false;
  }

  async function reload(): Promise<void> {
    reloadPending = true;
    reloadRequestId += 1;
    batchesDuringReload = [];
    const requestId = reloadRequestId;
    const result = await queryFlows({ ...activeFilter, limit: FLOW_PAGE_SIZE, beforeId: null });
    if (requestId !== reloadRequestId) {
      return;
    }
    reloadPending = false;
    if (!result.ok) {
      onError(result.error);
      return;
    }
    replaceList({
      flows: result.value,
      hasOlderFlows: result.value.length === FLOW_PAGE_SIZE,
    });

    // The query may have run before these flows were stored, or before History was cleared.
    const missedBatches = batchesDuringReload;
    batchesDuringReload = [];
    for (const batch of missedBatches) {
      applyBatch(batch);
    }
  }

  async function loadOlderFlows(): Promise<void> {
    const oldestFlow = history.flows[history.flows.length - 1];
    if (
      loadingOlderFlows ||
      reloadPending ||
      !history.hasOlderFlows ||
      oldestFlow === undefined ||
      history.flows.length >= MAX_LOADED_FLOWS
    ) {
      return;
    }

    loadingOlderFlows = true;
    const generation = listGeneration;
    const result = await queryFlows({
      ...activeFilter,
      limit: FLOW_PAGE_SIZE,
      beforeId: oldestFlow.id,
    });
    if (generation !== listGeneration) {
      return;
    }

    loadingOlderFlows = false;
    if (!result.ok) {
      onError(result.error);
      return;
    }
    publish({
      flows: mergeFlows(history.flows, result.value),
      hasOlderFlows: result.value.length === FLOW_PAGE_SIZE,
    });
  }

  function applyBatch(batch: FlowBatchEvent): void {
    if (reloadPending) {
      batchesDuringReload.push(batch);
    }

    if (batch.cleared) {
      const matchingFlows = batch.flows.filter((flow) => flowMatchesFilter(flow, activeFilter));
      replaceList({ flows: sortNewestFirst(matchingFlows), hasOlderFlows: false });
      return;
    }

    const updates = selectVisibleUpdates(
      history.flows,
      history.hasOlderFlows,
      batch.flows,
      activeFilter,
    );
    if (updates.length === 0) {
      return;
    }

    const mergedFlows = mergeFlows(history.flows, updates);
    if (mergedFlows.length > MAX_LOADED_FLOWS) {
      publish({ flows: mergedFlows.slice(0, MAX_LOADED_FLOWS), hasOlderFlows: true });
      return;
    }
    publish({ flows: mergedFlows, hasOlderFlows: history.hasOlderFlows });
  }

  function removeFlow(flowId: FlowId): void {
    publish({ ...history, flows: history.flows.filter((flow) => flow.id !== flowId) });
  }

  return {
    subscribe(onChange) {
      listeners.add(onChange);
      return () => {
        listeners.delete(onChange);
      };
    },
    getHistory: () => history,
    setFilter,
    reload,
    loadOlderFlows,
    applyBatch,
    removeFlow,
    clear: () => replaceList(EMPTY_HISTORY),
  };
}
