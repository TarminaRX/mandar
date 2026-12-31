import { classifyStatus } from "../../domain/httpFormat";
import type { FlowFilter, FlowId, FlowSummary } from "../../domain/types";

/** Every list in this module is sorted by ID, newest first. */
export type FlowList = readonly FlowSummary[];

export function flowMatchesFilter(flow: FlowSummary, filter: FlowFilter): boolean {
  if (filter.method !== null && flow.method.toUpperCase() !== filter.method.toUpperCase()) {
    return false;
  }

  if (filter.statusClass !== null && classifyStatus(flow.status) !== filter.statusClass) {
    return false;
  }

  if (filter.modifiedOnly && !flow.autoModified && !flow.manualModified) {
    return false;
  }

  if (filter.host !== null && filter.host.trim().length > 0) {
    const hostNeedle = filter.host.trim().toLowerCase();
    if (!flow.host.toLowerCase().includes(hostNeedle)) {
      return false;
    }
  }

  if (filter.search !== null && filter.search.trim().length > 0) {
    const needle = filter.search.trim().toLowerCase();
    const searchableText = [
      flow.method,
      flow.host,
      flow.path,
      flow.query ?? "",
      flow.mimeType ?? "",
      flow.status === null ? "" : String(flow.status),
      flow.error ?? "",
    ]
      .join(" ")
      .toLowerCase();

    if (!searchableText.includes(needle)) {
      return false;
    }
  }

  return true;
}

export function findFlowIndex(flows: FlowList, flowId: FlowId): number {
  let lowIndex = 0;
  let highIndex = flows.length - 1;

  while (lowIndex <= highIndex) {
    const middleIndex = Math.floor((lowIndex + highIndex) / 2);
    const middleFlow = flows[middleIndex];
    if (middleFlow === undefined) {
      return -1;
    }
    if (middleFlow.id === flowId) {
      return middleIndex;
    }
    if (middleFlow.id > flowId) {
      lowIndex = middleIndex + 1;
    } else {
      highIndex = middleIndex - 1;
    }
  }

  return -1;
}

export function findFlow(flows: FlowList, flowId: FlowId): FlowSummary | undefined {
  return flows[findFlowIndex(flows, flowId)];
}

export function sortNewestFirst(flows: readonly FlowSummary[]): FlowSummary[] {
  return [...flows].sort((first, second) => second.id - first.id);
}

/** Where both lists hold the same flow, the one from `updates` wins. */
export function mergeFlows(flows: FlowList, updates: FlowList): FlowSummary[] {
  const mergedFlows: FlowSummary[] = [];
  let flowIndex = 0;

  for (const update of updates) {
    let flow = flows[flowIndex];
    while (flow !== undefined && flow.id > update.id) {
      mergedFlows.push(flow);
      flowIndex += 1;
      flow = flows[flowIndex];
    }
    if (flow?.id === update.id) {
      flowIndex += 1;
    }
    mergedFlows.push(update);
  }

  return mergedFlows.concat(flows.slice(flowIndex));
}

/** Picks the flows from a live batch that belong in the loaded list. */
export function selectVisibleUpdates(
  loadedFlows: FlowList,
  hasOlderFlows: boolean,
  batch: readonly FlowSummary[],
  filter: FlowFilter,
): FlowSummary[] {
  const oldestLoadedFlow = loadedFlows[loadedFlows.length - 1];
  const visibleUpdates: FlowSummary[] = [];

  for (const flow of batch) {
    // Adding a flow from a page that is not loaded yet would make the next page start too late.
    const isOnUnloadedPage =
      hasOlderFlows && oldestLoadedFlow !== undefined && flow.id < oldestLoadedFlow.id;
    if (isOnUnloadedPage) {
      continue;
    }
    // A search also matches bodies and messages, which a summary does not carry.
    if (flowMatchesFilter(flow, filter) || findFlowIndex(loadedFlows, flow.id) !== -1) {
      visibleUpdates.push(flow);
    }
  }

  return sortNewestFirst(visibleUpdates);
}
