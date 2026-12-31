import {
  asRepeaterSendId,
  type AppResult,
  type FlowDetail,
  type RepeaterResponse,
  type RepeaterSendId,
} from "../../domain/types";
import { cancelRepeaterRequest, sendRepeaterRequest } from "../../ipc/repeater";
import {
  buildDraftFromFlow,
  buildRedirectDraft,
  commitTarget,
  createBlankDraft,
  prepareRequest,
  type RepeaterDraft,
} from "./repeaterDraft";

export const MAX_EXCHANGES_PER_TAB = 20;

export type RepeaterTabId = number & { readonly __brand: "RepeaterTabId" };

export type RepeaterOutcome =
  | { readonly kind: "received"; readonly response: RepeaterResponse }
  | { readonly kind: "failed"; readonly errorMessage: string };

export interface RepeaterExchange {
  readonly sentDraft: RepeaterDraft;
  /** The request as last left in the editor, so stepping through history loses no edits. */
  readonly editedDraft: RepeaterDraft;
  readonly outcome: RepeaterOutcome;
}

export interface RepeaterTab {
  readonly id: RepeaterTabId;
  readonly customName: string | null;
  readonly draft: RepeaterDraft;
  readonly exchanges: readonly RepeaterExchange[];
  /** The exchange on screen, or -1 before the first one. */
  readonly exchangeIndex: number;
  /** Why the last attempt never left Mandar. */
  readonly draftError: string | null;
  readonly activeSendId: RepeaterSendId | null;
}

export interface RepeaterWorkspace {
  readonly tabs: readonly RepeaterTab[];
  readonly activeTabId: RepeaterTabId | null;
  /** Tabs added from History since Repeater was last on screen. */
  readonly unseenTabCount: number;
}

export interface RepeaterStore {
  readonly subscribe: (onChange: () => void) => () => void;
  readonly getWorkspace: () => RepeaterWorkspace;
  readonly getUnseenTabCount: () => number;
  readonly markTabsSeen: () => void;
  readonly addBlankTab: () => void;
  readonly addTabFromFlow: (detail: FlowDetail) => AppResult<void, string>;
  readonly duplicateTab: (tabId: RepeaterTabId) => void;
  readonly selectTab: (tabId: RepeaterTabId) => void;
  readonly renameTab: (tabId: RepeaterTabId, name: string) => void;
  readonly closeTab: (tabId: RepeaterTabId) => void;
  readonly closeOtherTabs: (tabId: RepeaterTabId) => void;
  readonly editTarget: (targetText: string) => void;
  readonly commitTarget: () => void;
  readonly editRawText: (rawText: string) => void;
  readonly send: () => Promise<void>;
  readonly cancel: () => void;
  readonly followRedirect: () => Promise<void>;
  readonly stepHistory: (step: -1 | 1) => void;
}

const EMPTY_WORKSPACE: RepeaterWorkspace = { tabs: [], activeTabId: null, unseenTabCount: 0 };

export function findActiveTab(workspace: RepeaterWorkspace): RepeaterTab | null {
  return workspace.tabs.find((tab) => tab.id === workspace.activeTabId) ?? null;
}

export function readOutcome(tab: RepeaterTab): RepeaterOutcome | null {
  if (tab.draftError !== null) {
    return { kind: "failed", errorMessage: tab.draftError };
  }
  return tab.exchanges[tab.exchangeIndex]?.outcome ?? null;
}

export function findRedirectDraft(
  tab: Pick<RepeaterTab, "exchanges" | "exchangeIndex" | "draftError">,
): RepeaterDraft | null {
  const exchange = tab.exchanges[tab.exchangeIndex];
  const isShown = tab.draftError === null;
  if (!isShown || exchange === undefined || exchange.outcome.kind !== "received") {
    return null;
  }
  const { status, message } = exchange.outcome.response;
  return buildRedirectDraft(exchange.sentDraft, status, message.headers);
}

function stepThroughExchanges(tab: RepeaterTab, step: -1 | 1): RepeaterTab {
  const nextIndex = tab.exchangeIndex + step;
  const nextExchange = tab.exchanges[nextIndex];
  if (nextExchange === undefined || tab.activeSendId !== null) {
    return tab;
  }

  const exchanges = tab.exchanges.map((exchange, index) =>
    index === tab.exchangeIndex ? { ...exchange, editedDraft: tab.draft } : exchange,
  );
  return {
    ...tab,
    exchanges,
    exchangeIndex: nextIndex,
    draft: nextExchange.editedDraft,
    draftError: null,
  };
}

function appendExchange(tab: RepeaterTab, exchange: RepeaterExchange): RepeaterTab {
  const exchanges = [...tab.exchanges, exchange].slice(-MAX_EXCHANGES_PER_TAB);
  return {
    ...tab,
    exchanges,
    exchangeIndex: exchanges.length - 1,
    draftError: null,
    activeSendId: null,
  };
}

/** Lives outside React state so typing only redraws Repeater, and tabs outlive the page. */
export function createRepeaterStore(): RepeaterStore {
  const listeners = new Set<() => void>();
  let workspace = EMPTY_WORKSPACE;
  let lastTabId = 0;
  let lastSendNumber = 0;

  function publish(nextWorkspace: RepeaterWorkspace): void {
    if (nextWorkspace === workspace) {
      return;
    }
    workspace = nextWorkspace;
    for (const listener of listeners) {
      listener();
    }
  }

  function updateTab(tabId: RepeaterTabId, update: (tab: RepeaterTab) => RepeaterTab): void {
    publish({
      ...workspace,
      tabs: workspace.tabs.map((tab) => (tab.id === tabId ? update(tab) : tab)),
    });
  }

  function updateActiveTab(update: (tab: RepeaterTab) => RepeaterTab): void {
    if (workspace.activeTabId !== null) {
      updateTab(workspace.activeTabId, update);
    }
  }

  function createTab(draft: RepeaterDraft, customName: string | null): RepeaterTab {
    lastTabId += 1;
    return {
      id: lastTabId as RepeaterTabId,
      customName,
      draft,
      exchanges: [],
      exchangeIndex: -1,
      draftError: null,
      activeSendId: null,
    };
  }

  function addTab(tab: RepeaterTab, unseenTabCount: number): void {
    publish({ tabs: [...workspace.tabs, tab], activeTabId: tab.id, unseenTabCount });
  }

  function cancelSend(tab: RepeaterTab): void {
    if (tab.activeSendId !== null) {
      // Nothing waits for this reply, and a send that already ended has nothing to cancel.
      void cancelRepeaterRequest(tab.activeSendId);
    }
  }

  function keepTabs(tabs: readonly RepeaterTab[], activeTabId: RepeaterTabId | null): void {
    for (const tab of workspace.tabs) {
      if (!tabs.includes(tab)) {
        cancelSend(tab);
      }
    }
    publish({ ...workspace, tabs, activeTabId });
  }

  function closeTab(tabId: RepeaterTabId): void {
    const closedIndex = workspace.tabs.findIndex((tab) => tab.id === tabId);
    if (closedIndex === -1) {
      return;
    }
    const tabs = workspace.tabs.filter((tab) => tab.id !== tabId);
    if (tabId !== workspace.activeTabId) {
      keepTabs(tabs, workspace.activeTabId);
      return;
    }
    const neighbor = tabs[closedIndex] ?? tabs[closedIndex - 1];
    keepTabs(tabs, neighbor?.id ?? null);
  }

  async function sendDraft(tab: RepeaterTab, draft: RepeaterDraft): Promise<void> {
    if (tab.activeSendId !== null) {
      return;
    }

    const prepared = prepareRequest(draft);
    if (!prepared.ok) {
      updateTab(tab.id, (current) => ({ ...current, draft, draftError: prepared.error }));
      return;
    }

    const sentDraft = prepared.value.draft;
    lastSendNumber += 1;
    const sendId = asRepeaterSendId(`send-${lastSendNumber}`);
    updateTab(tab.id, (current) => ({ ...current, draft: sentDraft, activeSendId: sendId }));

    const result = await sendRepeaterRequest(sendId, prepared.value.request);
    const outcome: RepeaterOutcome = result.ok
      ? { kind: "received", response: result.value }
      : { kind: "failed", errorMessage: result.error.message };
    updateTab(tab.id, (current) => {
      const wasCancelled = current.activeSendId !== sendId;
      if (wasCancelled) {
        return current;
      }
      return appendExchange(current, { sentDraft, editedDraft: sentDraft, outcome });
    });
  }

  return {
    subscribe(onChange) {
      listeners.add(onChange);
      return () => {
        listeners.delete(onChange);
      };
    },
    getWorkspace: () => workspace,
    getUnseenTabCount: () => workspace.unseenTabCount,
    markTabsSeen() {
      if (workspace.unseenTabCount > 0) {
        publish({ ...workspace, unseenTabCount: 0 });
      }
    },
    addBlankTab() {
      addTab(createTab(createBlankDraft(), null), workspace.unseenTabCount);
    },
    addTabFromFlow(detail) {
      const draft = buildDraftFromFlow(detail);
      if (!draft.ok) {
        return draft;
      }
      addTab(createTab(draft.value, null), workspace.unseenTabCount + 1);
      return { ok: true, value: undefined };
    },
    duplicateTab(tabId) {
      const tab = workspace.tabs.find((candidate) => candidate.id === tabId);
      if (tab !== undefined) {
        addTab(createTab(tab.draft, tab.customName), workspace.unseenTabCount);
      }
    },
    selectTab(tabId) {
      publish({ ...workspace, activeTabId: tabId });
    },
    renameTab(tabId, name) {
      const trimmedName = name.trim();
      updateTab(tabId, (tab) => ({
        ...tab,
        customName: trimmedName === "" ? null : trimmedName,
      }));
    },
    closeTab,
    closeOtherTabs(tabId) {
      keepTabs(
        workspace.tabs.filter((tab) => tab.id === tabId),
        tabId,
      );
    },
    editTarget(targetText) {
      updateActiveTab((tab) => ({ ...tab, draft: { ...tab.draft, targetText } }));
    },
    commitTarget() {
      updateActiveTab((tab) => ({ ...tab, draft: commitTarget(tab.draft) }));
    },
    editRawText(rawText) {
      updateActiveTab((tab) => ({ ...tab, draft: { ...tab.draft, rawText } }));
    },
    async send() {
      const tab = findActiveTab(workspace);
      if (tab !== null) {
        await sendDraft(tab, tab.draft);
      }
    },
    cancel() {
      const tab = findActiveTab(workspace);
      if (tab !== null) {
        cancelSend(tab);
        updateTab(tab.id, (current) => ({ ...current, activeSendId: null }));
      }
    },
    async followRedirect() {
      const tab = findActiveTab(workspace);
      const redirectDraft = tab === null ? null : findRedirectDraft(tab);
      if (tab !== null && redirectDraft !== null) {
        await sendDraft(tab, redirectDraft);
      }
    },
    stepHistory(step) {
      updateActiveTab((tab) => stepThroughExchanges(tab, step));
    },
  };
}
