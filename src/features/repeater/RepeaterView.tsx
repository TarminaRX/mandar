import { useEffect, useMemo, useSyncExternalStore, type ReactElement } from "react";
import { CodeEditor } from "../../components/http/CodeEditor";
import {
  HttpMessageInspector,
  type InspectorMessage,
} from "../../components/http/HttpMessageInspector";
import { PaneHeader } from "../../components/layout/PaneHeader";
import { SplitPane } from "../../components/layout/SplitPane";
import { Button } from "../../components/primitives/Button";
import { EmptyState } from "../../components/primitives/EmptyState";
import { Icon } from "../../components/primitives/Icon";
import { formatByteSize } from "../../domain/httpFormat";
import type { RepeaterResponse } from "../../domain/types";
import { findUnseenBodySize, readProtocol } from "./repeaterDraft";
import {
  findActiveTab,
  readOutcome,
  type RepeaterStore,
  type RepeaterTab,
} from "./repeaterStore";
import { RepeaterTabStrip } from "./RepeaterTabStrip";
import "./RepeaterView.css";

export interface RepeaterViewProps {
  readonly repeater: RepeaterStore;
}

interface RequestPaneProps {
  readonly repeater: RepeaterStore;
  readonly tab: RepeaterTab;
}

interface ResponsePaneProps {
  readonly tab: RepeaterTab;
}

interface ReceivedResponseProps {
  readonly response: RepeaterResponse;
  readonly protocol: string;
}

function RequestPane({ repeater, tab }: RequestPaneProps): ReactElement {
  const unseenBodySize = findUnseenBodySize(tab.draft);

  return (
    <div className="repeater-view__request">
      <PaneHeader
        title="Request"
        metadata={
          unseenBodySize === null
            ? undefined
            : `Binary body, ${formatByteSize(unseenBodySize)}, sent unchanged`
        }
      />
      <CodeEditor
        key={tab.id}
        value={tab.draft.rawText}
        onChange={repeater.editRawText}
        language="http"
        ariaLabel="Raw HTTP request"
      />
    </div>
  );
}

function ReceivedResponse({ response, protocol }: ReceivedResponseProps): ReactElement {
  const message = useMemo<InspectorMessage>(
    () => ({
      ...response.message,
      protocol,
      method: null,
      url: null,
      status: response.status,
      statusText: null,
    }),
    [response, protocol],
  );

  return (
    <HttpMessageInspector
      kind="response"
      message={message}
      bodyTruncated={response.bodyTruncated}
      byteSize={response.message.sizeBytes}
      durationMs={response.totalMs}
    />
  );
}

function ResponsePane({ tab }: ResponsePaneProps): ReactElement {
  const outcome = readOutcome(tab);
  if (outcome === null) {
    return tab.activeSendId === null ? (
      <EmptyState title="No Response" subtitle="Press Cmd+Enter to send" />
    ) : (
      <EmptyState title="Waiting" />
    );
  }
  if (outcome.kind === "failed") {
    return <EmptyState title="Request Failed" subtitle={outcome.errorMessage} />;
  }

  const sentDraft = tab.exchanges[tab.exchangeIndex]?.sentDraft ?? tab.draft;
  return <ReceivedResponse response={outcome.response} protocol={readProtocol(sentDraft)} />;
}

export function RepeaterView({ repeater }: RepeaterViewProps): ReactElement {
  const workspace = useSyncExternalStore(repeater.subscribe, repeater.getWorkspace);
  const activeTab = findActiveTab(workspace);

  useEffect(() => {
    repeater.markTabsSeen();
  }, [repeater, workspace.unseenTabCount]);

  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent): void {
      if (!(event.metaKey || event.ctrlKey) || event.altKey || event.shiftKey) {
        return;
      }
      if (event.key === "Enter") {
        void repeater.send();
      } else if (event.key.toLowerCase() === "t" && event.metaKey) {
        repeater.addBlankTab();
      } else {
        return;
      }
      event.preventDefault();
      event.stopPropagation();
    }

    // Runs before the editor, which would add a blank line on Cmd+Enter.
    window.addEventListener("keydown", handleKeyDown, true);
    return () => {
      window.removeEventListener("keydown", handleKeyDown, true);
    };
  }, [repeater]);

  if (activeTab === null) {
    return (
      <EmptyState
        icon={<Icon name="repeaterLarge" />}
        title="No Requests"
        subtitle="Start one here or send one from History"
        action={<Button onClick={repeater.addBlankTab}>New Request</Button>}
      />
    );
  }

  return (
    <div className="repeater-view">
      <RepeaterTabStrip
        repeater={repeater}
        tabs={workspace.tabs}
        activeTabId={workspace.activeTabId}
      />
      <div className="repeater-view__panes">
        <SplitPane
          direction="horizontal"
          initialRatio={0.5}
          primaryMinPx={240}
          secondaryMinPx={240}
          primary={<RequestPane repeater={repeater} tab={activeTab} />}
          secondary={<ResponsePane tab={activeTab} />}
        />
      </div>
    </div>
  );
}
