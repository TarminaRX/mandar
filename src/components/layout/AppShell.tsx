import { useEffect, useRef, useState, type ReactElement, type ReactNode } from "react";
import { RELEASE_LABEL } from "../../domain/release";
import type { WorkspaceView } from "../../domain/types";
import { useMotionBlur } from "../motion/useMotionBlur";
import { Button } from "../primitives/Button";
import { classNames } from "../primitives/classNames";
import { Icon, type IconName } from "../primitives/Icon";
import { Toggle } from "../primitives/Toggle";
import "./AppShell.css";

export interface AppShellProps {
  readonly activeView: WorkspaceView;
  readonly onSelectView: (view: WorkspaceView) => void;
  readonly viewTitle: string;
  readonly viewSubtitle: ReactNode;
  readonly titleControl?: ReactNode;
  readonly sidebarCollapsed: boolean;
  readonly onToggleSidebar: () => void;
  readonly navigationCounts: Partial<Record<WorkspaceView, number>>;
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
  readonly activeIcon: IconName;
}

const NAVIGATION_ITEMS: readonly NavigationItem[] = [
  { view: "intercept", label: "Intercept", icon: "intercept", activeIcon: "interceptSolid" },
  { view: "history", label: "History", icon: "history", activeIcon: "historySolid" },
  { view: "repeater", label: "Repeater", icon: "repeater", activeIcon: "repeaterSolid" },
  { view: "rules", label: "Rules", icon: "rules", activeIcon: "rules" },
  { view: "settings", label: "Settings", icon: "settings", activeIcon: "settingsSolid" },
];

export function AppShell({
  activeView,
  onSelectView,
  viewTitle,
  viewSubtitle,
  titleControl,
  sidebarCollapsed,
  onToggleSidebar,
  navigationCounts,
  proxyRunning,
  listenAddress,
  onStartProxy,
  onStopProxy,
  toolbarActions,
  children,
}: AppShellProps): ReactElement {
  const [windowFocused, setWindowFocused] = useState(true);
  const toolbarActionsRef = useRef<HTMLDivElement | null>(null);
  useMotionBlur(toolbarActionsRef, activeView, "content");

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
      <Button
        variant="borderless"
        className="app-shell__sidebar-toggle"
        aria-label={sidebarCollapsed ? "Show sidebar" : "Hide sidebar"}
        title="Toggle sidebar (Cmd+\)"
        leadingIcon={<Icon name={sidebarCollapsed ? "sidebar" : "sidebarSolid"} />}
        onClick={onToggleSidebar}
      />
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
            const itemCount = navigationCounts[item.view] ?? 0;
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
                <Icon name={isActive ? item.activeIcon : item.icon} className="app-shell__nav-icon" />
                <span className="app-shell__nav-label">{item.label}</span>
                {itemCount > 0 ? (
                  <span className="app-shell__nav-count tabular-nums">{itemCount}</span>
                ) : null}
              </button>
            );
          })}
        </nav>

        <span className="app-shell__release tabular-nums" title="Release channel">
          {RELEASE_LABEL}
        </span>
      </aside>

      <div className="app-shell__main">
        <header className="app-shell__toolbar" data-tauri-drag-region="deep">
          <div className="app-shell__toolbar-left">
            <div className="app-shell__heading">
              <h1 className="app-shell__title">{titleControl ?? viewTitle}</h1>
              <span className="app-shell__subtitle tabular-nums">{viewSubtitle}</span>
            </div>
          </div>
          {toolbarActions !== undefined && toolbarActions !== null ? (
            <div ref={toolbarActionsRef} className="app-shell__toolbar-actions">
              {toolbarActions}
            </div>
          ) : null}
        </header>

        <main className="app-shell__viewport">{children}</main>
      </div>
    </div>
  );
}
