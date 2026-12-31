import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactElement,
} from "react";
import { Button } from "../../components/primitives/Button";
import { classNames } from "../../components/primitives/classNames";
import { ContextMenu, type ContextMenuItem } from "../../components/primitives/ContextMenu";
import { Icon } from "../../components/primitives/Icon";
import { describeDraft } from "./repeaterDraft";
import type { RepeaterStore, RepeaterTab, RepeaterTabId } from "./repeaterStore";
import "./RepeaterTabStrip.css";

export interface RepeaterTabStripProps {
  readonly repeater: RepeaterStore;
  readonly tabs: readonly RepeaterTab[];
  readonly activeTabId: RepeaterTabId | null;
}

interface TabMenuState {
  readonly tabId: RepeaterTabId;
  readonly x: number;
  readonly y: number;
}

function readTabLabel(tab: RepeaterTab): string {
  return tab.customName ?? describeDraft(tab.draft);
}

function buildMenuItems(tabCount: number): readonly ContextMenuItem[] {
  return [
    { kind: "item", id: "rename", label: "Rename" },
    { kind: "item", id: "duplicate", label: "Duplicate" },
    { kind: "separator", id: "separator-close" },
    { kind: "item", id: "close", label: "Close" },
    { kind: "item", id: "close-others", label: "Close Others", disabled: tabCount < 2 },
  ];
}

export function RepeaterTabStrip({
  repeater,
  tabs,
  activeTabId,
}: RepeaterTabStripProps): ReactElement {
  const listRef = useRef<HTMLDivElement | null>(null);
  const [renamingTabId, setRenamingTabId] = useState<RepeaterTabId | null>(null);
  const [tabMenu, setTabMenu] = useState<TabMenuState | null>(null);

  const activeTab = tabs.find((tab) => tab.id === activeTabId);
  const activeLabel = activeTab === undefined ? null : readTabLabel(activeTab);

  // A longer label can push the active tab out of view as well.
  useEffect(() => {
    const activeElement = listRef.current?.querySelector(".repeater-tab.is-active");
    activeElement?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [activeTabId, activeLabel]);

  function handleTabKeyDown(event: KeyboardEvent<HTMLButtonElement>, tabIndex: number): void {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") {
      return;
    }
    event.preventDefault();
    const nextIndex = event.key === "ArrowLeft" ? tabIndex - 1 : tabIndex + 1;
    const nextTab = tabs[nextIndex];
    if (nextTab === undefined) {
      return;
    }
    repeater.selectTab(nextTab.id);
    listRef.current?.querySelectorAll<HTMLButtonElement>('[role="tab"]')[nextIndex]?.focus();
  }

  function handleRenameKeyDown(
    event: KeyboardEvent<HTMLInputElement>,
    tabId: RepeaterTabId,
  ): void {
    if (event.key === "Enter") {
      finishRenaming(tabId, event.currentTarget.value);
    } else if (event.key === "Escape") {
      setRenamingTabId(null);
    }
  }

  function finishRenaming(tabId: RepeaterTabId, name: string): void {
    repeater.renameTab(tabId, name);
    setRenamingTabId(null);
  }

  function handleMenuAction(actionId: string): void {
    if (tabMenu === null) {
      return;
    }
    switch (actionId) {
      case "rename":
        setRenamingTabId(tabMenu.tabId);
        break;
      case "duplicate":
        repeater.duplicateTab(tabMenu.tabId);
        break;
      case "close":
        repeater.closeTab(tabMenu.tabId);
        break;
      case "close-others":
        repeater.closeOtherTabs(tabMenu.tabId);
        break;
      default:
        break;
    }
  }

  function renderTab(tab: RepeaterTab, tabIndex: number): ReactElement {
    const isActive = tab.id === activeTabId;
    const label = readTabLabel(tab);

    if (tab.id === renamingTabId) {
      return (
        <input
          key={tab.id}
          autoFocus
          className="repeater-tab__name-field"
          aria-label="Tab name"
          defaultValue={label}
          spellCheck={false}
          onFocus={(event) => event.currentTarget.select()}
          onBlur={(event) => finishRenaming(tab.id, event.currentTarget.value)}
          onKeyDown={(event) => handleRenameKeyDown(event, tab.id)}
        />
      );
    }

    return (
      <div
        key={tab.id}
        role="presentation"
        className={classNames("repeater-tab", isActive && "is-active")}
        onContextMenu={(event) => {
          event.preventDefault();
          setTabMenu({ tabId: tab.id, x: event.clientX, y: event.clientY });
        }}
      >
        <button
          type="button"
          role="tab"
          aria-selected={isActive}
          tabIndex={isActive ? 0 : -1}
          className="repeater-tab__select"
          title={`${label}\n${tab.draft.targetText}`}
          onClick={() => repeater.selectTab(tab.id)}
          onDoubleClick={() => setRenamingTabId(tab.id)}
          onKeyDown={(event) => handleTabKeyDown(event, tabIndex)}
        >
          {label}
        </button>
        <button
          type="button"
          tabIndex={-1}
          className="repeater-tab__close"
          aria-label={`Close ${label}`}
          onClick={() => repeater.closeTab(tab.id)}
        >
          <Icon name="close" />
        </button>
      </div>
    );
  }

  return (
    <div className="repeater-tabs">
      <div ref={listRef} className="repeater-tabs__list" role="tablist" aria-label="Requests">
        {tabs.map(renderTab)}
      </div>
      <Button
        variant="borderless"
        aria-label="New request"
        title="New Request (Cmd+T)"
        leadingIcon={<Icon name="plusSmall" />}
        onClick={repeater.addBlankTab}
      />
      <ContextMenu
        open={tabMenu !== null}
        x={tabMenu?.x ?? 0}
        y={tabMenu?.y ?? 0}
        items={buildMenuItems(tabs.length)}
        onSelect={handleMenuAction}
        onClose={() => setTabMenu(null)}
        ariaLabel="Request actions"
      />
    </div>
  );
}
