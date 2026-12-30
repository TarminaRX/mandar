import { useEffect, useState, type ReactElement, type ReactNode } from "react";
import type { WorkspaceView } from "../../domain/types";
import { Button } from "../primitives/Button";
import { classNames } from "../primitives/classNames";
import { Icon, type IconName } from "../primitives/Icon";
import { Toggle } from "../primitives/Toggle";
import "./AppShell.css";

export interface AppShellProps {
  readonly activeView: WorkspaceView;
  readonly onSelectView: (view: WorkspaceView) => void;
  readonly viewTitle: string;
  readonly viewSubtitle: string | null;
  readonly titleAccessory?: ReactNode;
  readonly sidebarCollapsed: boolean;
  readonly onToggleSidebar: () => void;
  readonly pendingInterceptCount: number;
  readonly proxyRunning: boolean;
  readonly listenAddress: string;
  readonly onStartProxy: () => void;
  readonly onStopProxy: () => void;
  readonly toolbarActions?: ReactNode;
  readonly children: ReactNode;
}

interface NavigationItem {
  readonly view: WorkspaceView;
  readonly label: string;
  readonly icon: IconName;
}

const NAVIGATION_ITEMS: readonly NavigationItem[] = [
  { view: "intercept", label: "Intercept", icon: "intercept" },
  { view: "history", label: "History", icon: "history" },
  { view: "rules", label: "Rules", icon: "rules" },
  { view: "settings", label: "Settings", icon: "settings" },
];

export function AppShell({
  activeView,
  onSelectView,
  viewTitle,
  viewSubtitle,
  titleAccessory,
  sidebarCollapsed,
  onToggleSidebar,
  pendingInterceptCount,
  proxyRunning,
  listenAddress,
  onStartProxy,
  onStopProxy,
  toolbarActions,
  children,
}: AppShellProps): ReactElement {
  const [windowFocused, setWindowFocused] = useState(true);

  useEffect(() => {
    function handleFocus(): void {
      setWindowFocused(true);
    }

    function handleBlur(): void {
      setWindowFocused(false);
    }

    window.addEventListener("focus", handleFocus);
    window.addEventListener("blur", handleBlur);

    return () => {
      window.removeEventListener("focus", handleFocus);
      window.removeEventListener("blur", handleBlur);
    };
  }, []);

  return (
    <div
      className={classNames(
        "app-shell",
        sidebarCollapsed && "app-shell--sidebar-collapsed",
        !windowFocused && "app-shell--inactive",
      )}
    >
      <aside
        className="app-shell__sidebar"
        aria-label="Workspace navigation"
        aria-hidden={sidebarCollapsed}
        inert={sidebarCollapsed}
      >
        <div className="app-shell__sidebar-drag" data-tauri-drag-region />

        <div className="app-shell__proxy">
          <div className="app-shell__proxy-text">
            <span className="app-shell__proxy-name">Proxy</span>
            <span className="app-shell__proxy-address tabular-nums" title={listenAddress}>
              {listenAddress}
            </span>
          </div>
          <Toggle
            checked={proxyRunning}
            onCheckedChange={(shouldRun) => {
              if (shouldRun) {
                onStartProxy();
              } else {
                onStopProxy();
              }
            }}
            label="Proxy"
          />
        </div>

        <nav className="app-shell__nav" aria-label="Primary">
          {NAVIGATION_ITEMS.map((item) => {
            const isActive = item.view === activeView;
            return (
              <button
                key={item.view}
                type="button"
                className={classNames(
                  "app-shell__nav-item",
                  `app-shell__nav-item--${item.view}`,
                  isActive && "is-active",
                )}
                aria-current={isActive ? "page" : undefined}
                onClick={() => onSelectView(item.view)}
              >
                <span
                  className={classNames(
                    "app-shell__nav-badge",
                    `app-shell__nav-badge--${item.view}`,
                  )}
                  aria-hidden="true"
                >
                  <Icon name={item.icon} size={14} strokeWidth={2.2} />
                </span>
                <span className="app-shell__nav-label">{item.label}</span>
                {item.view === "intercept" && pendingInterceptCount > 0 ? (
                  <span className="app-shell__nav-count tabular-nums">
                    {pendingInterceptCount}
                  </span>
                ) : null}
              </button>
            );
          })}
        </nav>
      </aside>

      <div className="app-shell__main">
        <header className="app-shell__toolbar" data-tauri-drag-region>
          <div className="app-shell__toolbar-left" data-tauri-drag-region>
            <Button
              aria-label={sidebarCollapsed ? "Show sidebar" : "Hide sidebar"}
              title="Toggle sidebar (Cmd+\)"
              leadingIcon={<Icon name="sidebar" size={17} strokeWidth={1.7} />}
              onClick={onToggleSidebar}
            />
            <div className="app-shell__heading" data-tauri-drag-region>
              <h1 className="app-shell__title" data-tauri-drag-region>
                {viewTitle}
              </h1>
              {viewSubtitle !== null ? (
                <span className="app-shell__subtitle tabular-nums" data-tauri-drag-region>
                  {viewSubtitle}
                </span>
              ) : null}
            </div>
            {titleAccessory}
          </div>
          {toolbarActions !== undefined && toolbarActions !== null ? (
            <div className="app-shell__toolbar-actions">{toolbarActions}</div>
          ) : null}
        </header>

        <main className="app-shell__viewport">{children}</main>
      </div>
    </div>
  );
}
