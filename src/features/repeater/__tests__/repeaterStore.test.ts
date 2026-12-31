import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AppResult, RepeaterResponse } from "../../../domain/types";
import { cancelRepeaterRequest, sendRepeaterRequest } from "../../../ipc/repeater";
import {
  createRepeaterStore,
  findActiveTab,
  findRedirectDraft,
  MAX_EXCHANGES_PER_TAB,
  readOutcome,
  type RepeaterStore,
  type RepeaterTab,
} from "../repeaterStore";
import { makeFlowDetail, makeSnapshot } from "./flowDetailFixture";

vi.mock("../../../ipc/repeater", () => ({
  sendRepeaterRequest: vi.fn(),
  cancelRepeaterRequest: vi.fn(async () => ({ ok: true, value: undefined })),
}));

const sendMock = vi.mocked(sendRepeaterRequest);
const cancelMock = vi.mocked(cancelRepeaterRequest);

function makeResponse(status: number, location?: string): AppResult<RepeaterResponse> {
  const headers = location === undefined ? [] : [{ name: "Location", value: location }];
  return {
    ok: true,
    value: { status, message: makeSnapshot({ headers }), bodyTruncated: false, totalMs: 5 },
  };
}

function activeTab(store: RepeaterStore): RepeaterTab {
  const tab = findActiveTab(store.getWorkspace());
  if (tab === null) {
    throw new Error("No active tab");
  }
  return tab;
}

function shownStatus(store: RepeaterStore): number | null {
  const outcome = readOutcome(activeTab(store));
  return outcome?.kind === "received" ? outcome.response.status : null;
}

function storeWithFlow(): RepeaterStore {
  const store = createRepeaterStore();
  store.addTabFromFlow(makeFlowDetail());
  return store;
}

beforeEach(() => {
  vi.clearAllMocks();
  sendMock.mockResolvedValue(makeResponse(200));
});

describe("sending", () => {
  it("shows a problem instead of sending an unfinished request", async () => {
    const store = createRepeaterStore();
    store.addBlankTab();
    await store.send();

    expect(sendMock).not.toHaveBeenCalled();
    expect(readOutcome(activeTab(store))?.kind).toBe("failed");
  });

  it("keeps edits made while waiting for the response", async () => {
    const store = storeWithFlow();
    const sending = store.send();
    store.editRawText("GET /edited HTTP/1.1\n\n");
    await sending;

    expect(shownStatus(store)).toBe(200);
    expect(activeTab(store).draft.rawText).toBe("GET /edited HTTP/1.1\n\n");
  });

  it("ignores the reply to a cancelled request", async () => {
    const store = storeWithFlow();
    const sending = store.send();
    const sendId = activeTab(store).activeSendId;
    store.cancel();
    await sending;

    expect(cancelMock).toHaveBeenCalledWith(sendId);
    expect(readOutcome(activeTab(store))).toBeNull();
    expect(activeTab(store).activeSendId).toBeNull();
  });

  it("delivers a response to the tab that asked for it", async () => {
    const store = storeWithFlow();
    const askingTabId = activeTab(store).id;
    const sending = store.send();
    store.addBlankTab();
    await sending;

    expect(readOutcome(activeTab(store))).toBeNull();
    store.selectTab(askingTabId);
    expect(shownStatus(store)).toBe(200);
  });

  it("follows a redirect as a new request", async () => {
    const store = storeWithFlow();
    sendMock.mockResolvedValueOnce(makeResponse(302, "/next"));
    await store.send();
    expect(findRedirectDraft(activeTab(store))).not.toBeNull();
    await store.followRedirect();

    expect(sendMock.mock.lastCall?.[1].url).toBe("https://api.example.com/next");
    expect(activeTab(store).exchanges).toHaveLength(2);
    expect(findRedirectDraft(activeTab(store))).toBeNull();
  });
});

describe("history", () => {
  it("steps back and forth without losing edits", async () => {
    const store = storeWithFlow();
    await store.send();
    store.editRawText("GET /second HTTP/1.1\n\n");
    sendMock.mockResolvedValueOnce(makeResponse(404));
    await store.send();
    store.editRawText("GET /unsent HTTP/1.1\n\n");

    store.stepHistory(-1);
    expect(shownStatus(store)).toBe(200);
    expect(activeTab(store).draft.rawText).toContain("GET /users?page=2");

    store.stepHistory(1);
    expect(shownStatus(store)).toBe(404);
    expect(activeTab(store).draft.rawText).toBe("GET /unsent HTTP/1.1\n\n");
  });

  it("keeps a limited number of responses", async () => {
    const store = storeWithFlow();
    for (let count = 0; count < MAX_EXCHANGES_PER_TAB + 3; count += 1) {
      await store.send();
    }
    expect(activeTab(store).exchanges).toHaveLength(MAX_EXCHANGES_PER_TAB);
    expect(activeTab(store).exchangeIndex).toBe(MAX_EXCHANGES_PER_TAB - 1);
  });
});

describe("tabs", () => {
  it("counts tabs from History until Repeater is opened", () => {
    const store = storeWithFlow();
    store.addTabFromFlow(makeFlowDetail());
    expect(store.getUnseenTabCount()).toBe(2);
    store.markTabsSeen();
    expect(store.getUnseenTabCount()).toBe(0);
  });

  it("selects a neighbor and cancels its request when a tab closes", () => {
    const store = storeWithFlow();
    const firstTabId = activeTab(store).id;
    store.addBlankTab();
    store.selectTab(firstTabId);
    void store.send();
    const sendId = activeTab(store).activeSendId;
    store.closeTab(firstTabId);

    expect(cancelMock).toHaveBeenCalledWith(sendId);
    expect(activeTab(store).id).not.toBe(firstTabId);
    store.closeTab(activeTab(store).id);
    expect(store.getWorkspace().activeTabId).toBeNull();
  });
});
