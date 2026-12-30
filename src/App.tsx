import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import { LiquidGlassContext } from "./components/glass/LiquidGlassContext";
import { AppShell } from "./components/layout/AppShell";
import { Button } from "./components/primitives/Button";
import { Icon } from "./components/primitives/Icon";
import { classifyStatus } from "./domain/httpFormat";
import {
  assertNever,
  type CaInfo,
  type FlowBatchEvent,
  type FlowId,
  type FlowQuery,
  type FlowSummary,
  type IpcError,
  type InterceptEvent,
  type PendingIntercept,
  type ProxyConfig,
  type ProxyStatus,
  type ThemePreference,
  type WorkspaceView,
} from "./domain/types";
import {
  InterceptToolbarActions,
  InterceptView,
} from "./features/intercept/InterceptView";
import { InterceptTitleSwitch } from "./features/intercept/InterceptTitleSwitch";
import { useInterceptSession } from "./features/intercept/useInterceptSession";
import { HistoryToolbarActions } from "./features/history/HistoryToolbarActions";
import { HistoryView } from "./features/history/HistoryView";
import { RulesToolbarActions } from "./features/rules/RulesToolbarActions";
import { RulesView } from "./features/rules/RulesView";
import {
  buildInterceptRuleDraftFromFlow,
  buildRewriteRuleDraftFromFlow,
  type RuleDraftRequest,
  type RuleKind,
} from "./features/rules/ruleDrafts";
import { useRulesWorkspace } from "./features/rules/useRulesWorkspace";
import { SettingsView } from "./features/settings/SettingsView";
import { isTauriRuntime } from "./ipc/client";
import {
  subscribeFlows,
  queryFlows,
  type FlowSubscription,
} from "./ipc/flows";
import {
  listPendingIntercepts,
  subscribeIntercepts,
  type InterceptSubscription,
} from "./ipc/intercept";
import {
  getCaInfo,
  getProxyConfig,
  getProxyStatus,
  setInterceptEnabled as setInterceptEnabledIpc,
  startProxy,
  stopProxy,
} from "./ipc/proxy";
import { applyWindowGlass, applyWindowTheme } from "./ipc/windowAppearance";
import "./App.css";

const VIEW_TITLES: Record<WorkspaceView, string> = {
  intercept: "Intercept",
  history: "History",
  rules: "Rules",
  settings: "Settings",
};

const VIEW_ORDER: readonly WorkspaceView[] = ["intercept", "history", "rules", "settings"];

const DEFAULT_PROXY_CONFIG: ProxyConfig = {
  listenHost: "127.0.0.1",
  listenPort: 8080,
  maxBodyCaptureBytes: 10 * 1024 * 1024,
  allowInsecureUpstreamTls: false,
  tlsPassthroughHosts: [],
  interceptEnabled: false,
  impersonation: { enabled: false, browser: { kind: "matchClient" } },
};

const DEFAULT_FLOW_QUERY: FlowQuery = {
  host: null,
  method: null,
  statusClass: null,
  search: null,
  modifiedOnly: false,
  limit: 500,
  offset: 0,
};

const THEME_STORAGE_KEY = "mandar.theme";
const LIQUID_GLASS_STORAGE_KEY = "mandar.liquidGlass";
const RUNTIME_UNAVAILABLE_MESSAGE =
  "Tauri runtime is unavailable. Run Mandar inside the desktop shell.";

function isThemePreference(value: unknown): value is ThemePreference {
  return value === "system" || value === "light" || value === "dark";
}

function readStoredTheme(): ThemePreference {
  try {
    const storedValue = window.localStorage.getItem(THEME_STORAGE_KEY);
    if (isThemePreference(storedValue)) {
      return storedValue;
    }
  } catch {
    return "system";
  }
  return "system";
}

function writeStoredTheme(theme: ThemePreference): void {
  try {
    window.localStorage.setItem(THEME_STORAGE_KEY, theme);
  } catch {
    return;
  }
}

function readStoredLiquidGlass(): boolean {
  try {
    return window.localStorage.getItem(LIQUID_GLASS_STORAGE_KEY) === "on";
  } catch {
    return false;
  }
}

function writeStoredLiquidGlass(enabled: boolean): void {
  try {
    window.localStorage.setItem(LIQUID_GLASS_STORAGE_KEY, enabled ? "on" : "off");
  } catch {
    return;
  }
}

function isEditableShortcutTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) {
    return false;
  }
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    return true;
  }
  if (target.isContentEditable) {
    return true;
  }
  return target.closest('[contenteditable="true"]') !== null;
}

function hasActiveFlowFilters(query: FlowQuery): boolean {
  return (
    query.method !== null ||
    query.statusClass !== null ||
    query.modifiedOnly ||
    (query.search !== null && query.search.trim().length > 0)
  );
}

function formatFlowCount(flowCount: number): string {
  return flowCount === 1 ? "1 flow" : `${flowCount} flows`;
}

function flowMatchesQuery(flow: FlowSummary, query: FlowQuery): boolean {
  if (query.method !== null && flow.method.toUpperCase() !== query.method.toUpperCase()) {
    return false;
  }

  if (query.statusClass !== null && classifyStatus(flow.status) !== query.statusClass) {
    return false;
  }

  if (query.modifiedOnly && !flow.autoModified && !flow.manualModified) {
    return false;
  }

  if (query.host !== null && query.host.trim().length > 0) {
    const hostNeedle = query.host.trim().toLowerCase();
    if (!flow.host.toLowerCase().includes(hostNeedle)) {
      return false;
    }
  }

  if (query.search !== null && query.search.trim().length > 0) {
    const needle = query.search.trim().toLowerCase();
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

function collectFlowsForQuery(
  flows: readonly FlowSummary[],
  query: FlowQuery,
): FlowSummary[] {
  const limit = Math.max(1, query.limit);
  return flows
    .filter((flow) => flowMatchesQuery(flow, query))
    .sort((first, second) => second.id - first.id)
    .slice(0, limit);
}

function mergeFlowBatch(
  existingFlows: readonly FlowSummary[],
  incomingFlows: readonly FlowSummary[],
  query: FlowQuery,
): FlowSummary[] {
  const flowsById = new Map<FlowId, FlowSummary>();
  for (const flow of existingFlows) {
    flowsById.set(flow.id, flow);
  }

  for (const flow of incomingFlows) {
    // A search also matches bodies and messages, which a summary does not carry.
    if (flowsById.has(flow.id) || flowMatchesQuery(flow, query)) {
      flowsById.set(flow.id, flow);
    }
  }

  const limit = Math.max(1, query.limit);
  return Array.from(flowsById.values())
    .sort((first, second) => second.id - first.id)
    .slice(0, limit);
}

function upsertPendingIntercept(
  pendingIntercepts: readonly PendingIntercept[],
  nextPending: PendingIntercept,
): PendingIntercept[] {
  const withoutCurrent = pendingIntercepts.filter(
    (pending) => pending.flowId !== nextPending.flowId,
  );
  return [...withoutCurrent, nextPending].sort(
    (first, second) => first.flowId - second.flowId,
  );
}

export function App(): ReactElement {
  const [activeView, setActiveView] = useState<WorkspaceView>("intercept");
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [pendingIntercepts, setPendingIntercepts] = useState<readonly PendingIntercept[]>([]);
  const [proxyStatus, setProxyStatus] = useState<ProxyStatus | null>(null);
  const [proxyConfig, setProxyConfig] = useState<ProxyConfig>(DEFAULT_PROXY_CONFIG);
  const [caInfo, setCaInfo] = useState<CaInfo | null>(null);
  const [interceptEnabled, setInterceptEnabled] = useState(false);
  const [flows, setFlows] = useState<readonly FlowSummary[]>([]);
  const [historyQuery, setHistoryQuery] = useState<FlowQuery>(DEFAULT_FLOW_QUERY);
  const [flowsRefreshToken, setFlowsRefreshToken] = useState(0);
  const [searchFocusSignal, setSearchFocusSignal] = useState(0);
  const [theme, setTheme] = useState<ThemePreference>(() => readStoredTheme());
  const [liquidGlass, setLiquidGlass] = useState<boolean>(() => readStoredLiquidGlass());
  const [statusNotice, setStatusNotice] = useState<string | null>(null);
  const [ruleDraftRequest, setRuleDraftRequest] = useState<RuleDraftRequest | null>(null);

  const interceptEnabledRef = useRef(interceptEnabled);
  interceptEnabledRef.current = interceptEnabled;

  const historyQueryRef = useRef(historyQuery);
  historyQueryRef.current = historyQuery;

  const queryRequestCounterRef = useRef(0);
  const proxyStatusRequestCounterRef = useRef(0);
  const draftTokenRef = useRef(0);
  const flowSubscriptionRef = useRef<FlowSubscription | null>(null);
  const interceptSubscriptionRef = useRef<InterceptSubscription | null>(null);

  const reportError = useCallback((message: string): void => {
    setStatusNotice(message);
  }, []);

  const reportIpcError = useCallback((error: IpcError): void => {
    setStatusNotice(error.message);
  }, []);

  const handleInterceptResolved = useCallback((flowId: FlowId): void => {
    setPendingIntercepts((previous) =>
      previous.filter((pending) => pending.flowId !== flowId),
    );
  }, []);

  const interceptSession = useInterceptSession({
    pendingIntercepts,
    onError: reportError,
    onResolved: handleInterceptResolved,
  });

  const handleRuleDraftConsumed = useCallback((): void => {
    setRuleDraftRequest(null);
  }, []);

  const rulesWorkspace = useRulesWorkspace({
    onError: reportError,
    draftRequest: ruleDraftRequest,
    onDraftConsumed: handleRuleDraftConsumed,
  });

  const handleThemeChange = useCallback((nextTheme: ThemePreference): void => {
    setTheme(nextTheme);
  }, []);

  const handleProxyConfigUpdated = useCallback(
    (config: ProxyConfig): void => {
      setProxyConfig(config);
      setInterceptEnabled(config.interceptEnabled);
      setProxyStatus((previous) =>
        previous === null
          ? previous
          : {
              ...previous,
              listenHost: config.listenHost,
              listenPort: config.listenPort,
            },
      );

      if (!isTauriRuntime()) {
        return;
      }

      proxyStatusRequestCounterRef.current += 1;
      const requestId = proxyStatusRequestCounterRef.current;

      void getProxyStatus().then((result) => {
        if (requestId !== proxyStatusRequestCounterRef.current) {
          return;
        }
        if (!result.ok) {
          reportIpcError(result.error);
          return;
        }
        setProxyStatus(result.value);
      });
    },
    [reportIpcError],
  );

  const handleCaInfoUpdated = useCallback((info: CaInfo): void => {
    setCaInfo(info);
    setProxyStatus((previous) =>
      previous === null ? previous : { ...previous, caInfo: info },
    );
  }, []);

  const handleSetIntercept = useCallback(
    async (nextEnabled: boolean): Promise<void> => {
      const previousEnabled = interceptEnabledRef.current;
      interceptEnabledRef.current = nextEnabled;
      setInterceptEnabled(nextEnabled);
      setProxyConfig((previous) => ({
        ...previous,
        interceptEnabled: nextEnabled,
      }));

      if (!isTauriRuntime()) {
        return;
      }

      const result = await setInterceptEnabledIpc(nextEnabled);
      if (result.ok) {
        return;
      }

      interceptEnabledRef.current = previousEnabled;
      setInterceptEnabled(previousEnabled);
      setProxyConfig((previous) => ({
        ...previous,
        interceptEnabled: previousEnabled,
      }));
      reportError(result.error.message);
    },
    [reportError],
  );

  const handleStartProxy = useCallback(async (): Promise<void> => {
    if (!isTauriRuntime()) {
      reportError(RUNTIME_UNAVAILABLE_MESSAGE);
      return;
    }

    const result = await startProxy();
    if (!result.ok) {
      reportError(result.error.message);
      return;
    }

    setProxyStatus(result.value);
    if (result.value.caInfo !== null) {
      setCaInfo(result.value.caInfo);
    }
  }, [reportError]);

  const handleStopProxy = useCallback(async (): Promise<void> => {
    if (!isTauriRuntime()) {
      reportError(RUNTIME_UNAVAILABLE_MESSAGE);
      return;
    }

    const result = await stopProxy();
    if (!result.ok) {
      reportError(result.error.message);
      return;
    }

    setProxyStatus(result.value);
    setPendingIntercepts([]);
  }, [reportError]);

  const handleSearchFocusHandled = useCallback((): void => {
    setSearchFocusSignal(0);
  }, []);

  const handleFlowsCleared = useCallback((): void => {
    setFlows([]);
  }, []);

  const handleFlowDeleted = useCallback((flowId: FlowId): void => {
    setFlows((previous) => previous.filter((flow) => flow.id !== flowId));
  }, []);

  const refreshFlows = useCallback((): void => {
    setFlowsRefreshToken((token) => token + 1);
  }, []);

  const handleCreateRuleFromFlow = useCallback((kind: RuleKind, flow: FlowSummary): void => {
    draftTokenRef.current += 1;
    const draft =
      kind === "intercept"
        ? buildInterceptRuleDraftFromFlow(flow)
        : buildRewriteRuleDraftFromFlow(flow);
    setRuleDraftRequest({ token: draftTokenRef.current, draft });
    setActiveView("rules");
  }, []);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    writeStoredTheme(theme);
    void applyWindowTheme(theme).then((result) => {
      if (!result.ok) {
        reportIpcError(result.error);
      }
    });
  }, [theme, reportIpcError]);

  useEffect(() => {
    let cancelled = false;
    const rootDataset = document.documentElement.dataset;
    writeStoredLiquidGlass(liquidGlass);
    if (!liquidGlass) {
      rootDataset["glass"] = "off";
    }

    // The page turns see-through only once the native glass is behind it.
    void applyWindowGlass(liquidGlass).then((result) => {
      if (cancelled) {
        return;
      }
      if (!result.ok) {
        setLiquidGlass(false);
        reportIpcError(result.error);
        return;
      }
      rootDataset["glass"] = liquidGlass ? "on" : "off";
    });

    return () => {
      cancelled = true;
    };
  }, [liquidGlass, reportIpcError]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }

    let cancelled = false;

    async function hydrate(): Promise<void> {
      const [statusResult, configResult, caResult, pendingResult] = await Promise.all([
        getProxyStatus(),
        getProxyConfig(),
        getCaInfo(),
        listPendingIntercepts(),
      ]);

      if (cancelled) {
        return;
      }

      if (statusResult.ok) {
        setProxyStatus(statusResult.value);
      } else {
        reportIpcError(statusResult.error);
      }

      if (configResult.ok) {
        setProxyConfig(configResult.value);
        setInterceptEnabled(configResult.value.interceptEnabled);
      } else {
        reportIpcError(configResult.error);
      }

      if (caResult.ok) {
        setCaInfo(caResult.value);
      } else if (statusResult.ok && statusResult.value.caInfo !== null) {
        setCaInfo(statusResult.value.caInfo);
      }

      if (pendingResult.ok) {
        setPendingIntercepts(pendingResult.value);
      } else {
        reportIpcError(pendingResult.error);
      }
    }

    void hydrate();

    return () => {
      cancelled = true;
    };
  }, [reportIpcError]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }

    queryRequestCounterRef.current += 1;
    const requestId = queryRequestCounterRef.current;

    const timer = window.setTimeout(() => {
      void queryFlows(historyQuery).then((result) => {
        if (requestId !== queryRequestCounterRef.current) {
          return;
        }

        if (!result.ok) {
          reportIpcError(result.error);
          return;
        }

        setFlows(result.value);
      });
    }, 140);

    return () => {
      window.clearTimeout(timer);
      queryRequestCounterRef.current += 1;
    };
  }, [flowsRefreshToken, historyQuery, reportIpcError]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }

    let cancelled = false;

    void subscribeIntercepts((event: InterceptEvent) => {
      if (cancelled) {
        return;
      }

      if (event.kind === "queued") {
        setPendingIntercepts((previous) =>
          upsertPendingIntercept(previous, event.intercept),
        );
        return;
      }

      setPendingIntercepts((previous) =>
        previous.filter((pending) => pending.flowId !== event.flowId),
      );
    }).then((result) => {
      if (cancelled) {
        return;
      }
      if (!result.ok) {
        reportIpcError(result.error);
        return;
      }
      interceptSubscriptionRef.current = result.value;
    });

    return () => {
      cancelled = true;
      interceptSubscriptionRef.current = null;
    };
  }, [reportIpcError]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }

    let cancelled = false;

    void subscribeFlows((event: FlowBatchEvent) => {
      if (cancelled) {
        return;
      }

      const currentQuery = historyQueryRef.current;
      if (event.cleared) {
        setFlows(collectFlowsForQuery(event.flows, currentQuery));
        return;
      }

      setFlows((previous) => mergeFlowBatch(previous, event.flows, currentQuery));
    }).then((result) => {
      if (cancelled) {
        return;
      }
      if (!result.ok) {
        reportIpcError(result.error);
        return;
      }
      flowSubscriptionRef.current = result.value;
    });

    return () => {
      cancelled = true;
      flowSubscriptionRef.current = null;
    };
  }, [reportIpcError]);

  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent): void {
      const modifierPressed = event.metaKey || event.ctrlKey;
      if (!modifierPressed || event.altKey) {
        return;
      }

      const key = event.key;

      if (key === "1" || key === "2" || key === "3" || key === "4") {
        event.preventDefault();
        const nextView = VIEW_ORDER[Number(key) - 1];
        if (nextView !== undefined) {
          setActiveView(nextView);
        }
        return;
      }

      if (key === "\\") {
        event.preventDefault();
        setSidebarCollapsed((previous) => !previous);
        return;
      }

      if (key.toLowerCase() === "k") {
        event.preventDefault();
        setActiveView("history");
        setSearchFocusSignal((signal) => signal + 1);
        return;
      }

      if (key.toLowerCase() === "i") {
        event.preventDefault();
        void handleSetIntercept(!interceptEnabledRef.current);
        return;
      }

      if (key === "Enter") {
        if (activeView === "intercept" && interceptSession.activePending !== null) {
          event.preventDefault();
          void interceptSession.forward();
        }
        return;
      }

      if (key === "Backspace") {
        if (
          activeView === "intercept" &&
          interceptSession.activePending !== null &&
          !isEditableShortcutTarget(event.target)
        ) {
          event.preventDefault();
          void interceptSession.drop();
        }
      }
    }

    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [activeView, handleSetIntercept, interceptSession]);

  const listenHost = proxyStatus?.listenHost ?? proxyConfig.listenHost;
  const listenPort = proxyStatus?.listenPort ?? proxyConfig.listenPort;
  const listenAddress = `${listenHost}:${listenPort}`;
  const proxyRunning = proxyStatus?.running ?? false;

  let toolbarActions: ReactNode = null;
  let titleControl: ReactNode = null;
  if (activeView === "intercept") {
    toolbarActions = (
      <InterceptToolbarActions
        session={interceptSession}
        interceptEnabled={interceptEnabled}
        onInterceptEnabledChange={(enabled) => {
          void handleSetIntercept(enabled);
        }}
      />
    );
    // Remounting once the saved state loads keeps the title from shimmering at launch.
    titleControl = (
      <InterceptTitleSwitch
        key={proxyStatus === null ? "loading" : "loaded"}
        checked={interceptEnabled}
        onCheckedChange={(enabled) => {
          void handleSetIntercept(enabled);
        }}
      />
    );
  } else if (activeView === "history") {
    toolbarActions = (
      <HistoryToolbarActions
        flowCount={flows.length}
        query={historyQuery}
        onQueryChange={setHistoryQuery}
        onRefreshFlows={refreshFlows}
        onFlowsCleared={handleFlowsCleared}
        onError={reportError}
        searchFocusSignal={searchFocusSignal}
        onSearchFocusHandled={handleSearchFocusHandled}
      />
    );
  } else if (activeView === "rules") {
    toolbarActions = <RulesToolbarActions workspace={rulesWorkspace} />;
  }

  function renderActiveView(): ReactElement {
    switch (activeView) {
      case "intercept":
        return (
          <InterceptView
            session={interceptSession}
            interceptEnabled={interceptEnabled}
            onInterceptEnabledChange={(enabled) => {
              void handleSetIntercept(enabled);
            }}
          />
        );
      case "history":
        return (
          <HistoryView
            flows={flows}
            hasActiveFilters={hasActiveFlowFilters(historyQuery)}
            onFlowDeleted={handleFlowDeleted}
            onCreateRuleFromFlow={handleCreateRuleFromFlow}
            onError={reportError}
          />
        );
      case "rules":
        return <RulesView workspace={rulesWorkspace} onError={reportError} />;
      case "settings":
        return (
          <SettingsView
            proxyConfig={proxyConfig}
            caInfo={caInfo}
            theme={theme}
            onThemeChange={handleThemeChange}
            liquidGlass={liquidGlass}
            onLiquidGlassChange={setLiquidGlass}
            onProxyConfigUpdated={handleProxyConfigUpdated}
            onCaInfoUpdated={handleCaInfoUpdated}
            onError={reportError}
          />
        );
      default:
        return assertNever(activeView);
    }
  }

  return (
    <LiquidGlassContext.Provider value={liquidGlass}>
      <AppShell
        activeView={activeView}
        onSelectView={setActiveView}
        viewTitle={VIEW_TITLES[activeView]}
        viewSubtitle={activeView === "history" && flows.length > 0 ? formatFlowCount(flows.length) : null}
        titleControl={titleControl}
        sidebarCollapsed={sidebarCollapsed}
        onToggleSidebar={() => setSidebarCollapsed((previous) => !previous)}
        pendingInterceptCount={pendingIntercepts.length}
        proxyRunning={proxyRunning}
        listenAddress={listenAddress}
        onStartProxy={() => {
          void handleStartProxy();
        }}
        onStopProxy={() => {
          void handleStopProxy();
        }}
        toolbarActions={toolbarActions}
      >
        <div className="app-main">
          {statusNotice !== null ? (
            <div className="app-status-line" role="status">
              <span className="app-status-line__text">{statusNotice}</span>
              <Button
                variant="borderless"
                aria-label="Dismiss message"
                leadingIcon={<Icon name="close" />}
                onClick={() => setStatusNotice(null)}
              />
            </div>
          ) : null}
          <div className="app-view">{renderActiveView()}</div>
        </div>
      </AppShell>
    </LiquidGlassContext.Provider>
  );
}
