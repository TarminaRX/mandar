import { beforeEach, describe, expect, it, vi } from "vitest";
import { asFlowId, type AppResult, type FlowQuery, type FlowSummary } from "../../../domain/types";
import { queryFlows } from "../../../ipc/flows";
import {
  createFlowHistoryStore,
  EMPTY_FLOW_FILTER,
  FLOW_PAGE_SIZE,
  type FlowHistoryStore,
} from "../flowHistoryStore";
import { findFlowIndex, mergeFlows } from "../flowList";

vi.mock("../../../ipc/flows", () => ({ queryFlows: vi.fn() }));

const queryFlowsMock = vi.mocked(queryFlows);

function makeFlow(id: number, overrides: Partial<FlowSummary> = {}): FlowSummary {
  return {
    id: asFlowId(id),
    startedAtMs: id,
    method: "GET",
    scheme: "https",
    host: "api.example.com",
    port: 443,
    path: "/",
    query: null,
    protocol: "HTTP/2",
    status: 200,
    mimeType: null,
    requestBytes: 0,
    responseBytes: 0,
    ttfbMs: null,
    totalMs: null,
    autoModified: false,
    manualModified: false,
    dropped: false,
    error: null,
    ...overrides,
  };
}

function serveStoredFlows(storedCount: number): void {
  queryFlowsMock.mockImplementation(async (query: FlowQuery) => {
    const newestId = query.beforeId === null ? storedCount : query.beforeId - 1;
    const pageSize = Math.min(query.limit, newestId);
    const page = Array.from({ length: pageSize }, (_, index) => makeFlow(newestId - index));
    return { ok: true, value: page };
  });
}

function readFlowIds(store: FlowHistoryStore): number[] {
  return store.getHistory().flows.map((flow) => flow.id);
}

function descendingIds(newestId: number, oldestId: number): number[] {
  return Array.from({ length: newestId - oldestId + 1 }, (_, index) => newestId - index);
}

describe("flow list", () => {
  it("finds flows by ID in a newest-first list", () => {
    const flows = [9, 7, 4, 1].map((id) => makeFlow(id));
    expect(flows.map((flow) => findFlowIndex(flows, flow.id))).toEqual([0, 1, 2, 3]);
    expect(findFlowIndex(flows, asFlowId(5))).toBe(-1);
    expect(findFlowIndex([], asFlowId(5))).toBe(-1);
  });

  it("merges new, late and updated flows in order", () => {
    const flows = [8, 6, 3].map((id) => makeFlow(id));
    const updates = [makeFlow(9), makeFlow(7), makeFlow(6, { status: 500 }), makeFlow(1)];
    const merged = mergeFlows(flows, updates);
    expect(merged.map((flow) => flow.id)).toEqual([9, 8, 7, 6, 3, 1]);
    expect(merged[3]?.status).toBe(500);
  });
});

describe("flow history store", () => {
  const onError = vi.fn();
  let store: FlowHistoryStore;

  beforeEach(() => {
    vi.clearAllMocks();
    store = createFlowHistoryStore(onError);
  });

  it("pages back to the oldest flow without gaps while new flows arrive", async () => {
    serveStoredFlows(1200);
    await store.reload();
    store.applyBatch({ flows: [makeFlow(1201)], cleared: false });

    await store.loadOlderFlows();
    store.applyBatch({ flows: [makeFlow(1202)], cleared: false });
    expect(store.getHistory().hasOlderFlows).toBe(true);
    await store.loadOlderFlows();

    expect(readFlowIds(store)).toEqual(descendingIds(1202, 1));
    expect(store.getHistory().hasOlderFlows).toBe(false);
  });

  it("keeps flows and clears that arrive while the list is loading", async () => {
    let deliverPage: (result: AppResult<readonly FlowSummary[]>) => void = () => {};
    const startReload = (): Promise<void> => {
      queryFlowsMock.mockReturnValueOnce(
        new Promise((resolve) => {
          deliverPage = resolve;
        }),
      );
      return store.reload();
    };

    const firstReload = startReload();
    store.applyBatch({ flows: [makeFlow(3)], cleared: false });
    deliverPage({ ok: true, value: [makeFlow(2), makeFlow(1)] });
    await firstReload;
    expect(readFlowIds(store)).toEqual([3, 2, 1]);

    const secondReload = startReload();
    store.applyBatch({ flows: [makeFlow(4)], cleared: true });
    deliverPage({ ok: true, value: [makeFlow(3), makeFlow(2), makeFlow(1)] });
    await secondReload;
    expect(readFlowIds(store)).toEqual([4]);
  });

  it("asks for one older page at a time", async () => {
    serveStoredFlows(2000);
    await store.reload();
    await Promise.all([store.loadOlderFlows(), store.loadOlderFlows()]);
    expect(queryFlowsMock).toHaveBeenCalledTimes(2);
    expect(store.getHistory().flows).toHaveLength(2 * FLOW_PAGE_SIZE);
  });

  it("ignores updates to flows on pages that are not loaded yet", async () => {
    serveStoredFlows(1200);
    await store.reload();
    store.applyBatch({ flows: [makeFlow(5)], cleared: false });
    expect(readFlowIds(store)).toEqual(descendingIds(1200, 701));
  });

  it("keeps rows found by a body search but only adds new flows that match", async () => {
    store.setFilter({ ...EMPTY_FLOW_FILTER, search: "secret" });
    queryFlowsMock.mockResolvedValue({ ok: true, value: [makeFlow(3)] });
    await store.reload();
    store.applyBatch({
      flows: [makeFlow(3, { status: 404 }), makeFlow(4), makeFlow(5, { path: "/secret" })],
      cleared: false,
    });
    expect(readFlowIds(store)).toEqual([5, 3]);
    expect(store.getHistory().flows[1]?.status).toBe(404);
  });

  it("drops an older page that arrives after history was cleared", async () => {
    serveStoredFlows(1200);
    await store.reload();
    let deliverPage: (result: AppResult<readonly FlowSummary[]>) => void = () => {};
    queryFlowsMock.mockReturnValueOnce(
      new Promise((resolve) => {
        deliverPage = resolve;
      }),
    );
    const olderPage = store.loadOlderFlows();
    store.clear();
    deliverPage({ ok: true, value: [makeFlow(700)] });
    await olderPage;
    expect(readFlowIds(store)).toEqual([]);
  });

  it("does not mix an older page into a list whose filter just changed", async () => {
    serveStoredFlows(1200);
    await store.reload();
    store.setFilter({ ...EMPTY_FLOW_FILTER, method: "POST" });
    await store.loadOlderFlows();
    expect(queryFlowsMock).toHaveBeenCalledTimes(1);
  });

  it("reports a failed page and can try again", async () => {
    serveStoredFlows(1200);
    await store.reload();
    const error = { code: "storage", message: "Database is busy" };
    queryFlowsMock.mockResolvedValueOnce({ ok: false, error });
    await store.loadOlderFlows();
    expect(onError).toHaveBeenCalledWith(error);
    await store.loadOlderFlows();
    expect(store.getHistory().flows).toHaveLength(2 * FLOW_PAGE_SIZE);
  });
});
