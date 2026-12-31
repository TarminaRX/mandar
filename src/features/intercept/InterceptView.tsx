import { useEffect, useMemo, useRef, type ReactElement } from "react";
import {
  buildInspectorMessageFromPending,
  HttpMessageInspector,
  type InspectorMessage,
} from "../../components/http/HttpMessageInspector";
import { SplitPane } from "../../components/layout/SplitPane";
import { useMotionBlur } from "../../components/motion/useMotionBlur";
import { Button } from "../../components/primitives/Button";
import { classNames } from "../../components/primitives/classNames";
import { EmptyState } from "../../components/primitives/EmptyState";
import { Icon } from "../../components/primitives/Icon";
import type { PendingIntercept } from "../../domain/types";
import { pendingKeyFor } from "./pendingQueue";
import type { InterceptSession } from "./useInterceptSession";
import { useQueueRatio } from "./useQueueRatio";
import "../../components/layout/SourceList.css";
import "./InterceptView.css";

export interface InterceptToolbarActionsProps {
  readonly session: InterceptSession;
  readonly interceptEnabled: boolean;
  readonly onInterceptEnabledChange: (enabled: boolean) => void;
}

export interface InterceptViewProps {
  readonly session: InterceptSession;
  readonly interceptEnabled: boolean;
  readonly onInterceptEnabledChange: (enabled: boolean) => void;
}

interface PendingInterceptActionsProps {
  readonly session: InterceptSession;
}

interface PendingRowText {
  readonly title: string;
  readonly detail: string;
}

function describePendingLocation(url: string): { readonly host: string; readonly path: string } {
  try {
    const parsedUrl = new URL(url);
    return { host: parsedUrl.host, path: `${parsedUrl.pathname}${parsedUrl.search}` };
  } catch {
    return { host: url, path: "" };
  }
}

function describePending(pending: PendingIntercept): PendingRowText {
  const { host, path } = describePendingLocation(pending.url);
  if (pending.direction === "request") {
    return { title: host, detail: `${pending.method} ${path}` };
  }
  const statusLabel = pending.status === null ? "Response" : String(pending.status);
  return { title: host, detail: `${statusLabel} ${path}` };
}

function PendingInterceptActions({
  session,
}: PendingInterceptActionsProps): ReactElement | null {
  const activePending = session.activePending;
  if (activePending === null) {
    return null;
  }

  return (
    <>
      <Button
        variant="destructive"
        disabled={session.resolving}
        title="Drop (Cmd+Backspace)"
        onClick={() => {
          void session.drop();
        }}
      >
        Drop
      </Button>

      {activePending.direction === "request" ? (
        <Button
          disabled={session.resolving}
          title="Forward and pause the response"
          onClick={() => {
            void session.forwardAndInterceptResponse();
          }}
        >
          Forward + Response
        </Button>
      ) : null}

      <Button
        variant="prominent"
        disabled={session.resolving}
        title="Forward (Cmd+Enter)"
        onClick={() => {
          void session.forward();
        }}
      >
        Forward
      </Button>
    </>
  );
}

export function InterceptToolbarActions({
  session,
  interceptEnabled,
  onInterceptEnabledChange,
}: InterceptToolbarActionsProps): ReactElement {
  const actionLabel = interceptEnabled ? "Turn Off Intercept" : "Turn On Intercept";

  return (
    <>
      <PendingInterceptActions session={session} />
      <Button
        aria-label={actionLabel}
        title={`${actionLabel} (Cmd+I)`}
        leadingIcon={
          <span className={classNames("intercept-toggle-icon", interceptEnabled && "is-on")}>
            <Icon name="play" />
            <Icon name="pause" />
          </span>
        }
        onClick={() => onInterceptEnabledChange(!interceptEnabled)}
      />
    </>
  );
}

export function InterceptView({
  session,
  interceptEnabled,
  onInterceptEnabledChange,
}: InterceptViewProps): ReactElement {
  const { activePending, activeDraft, forward } = session;
  const editorKey = activePending === null ? null : pendingKeyFor(activePending);
  const viewRef = useRef<HTMLDivElement | null>(null);
  const { ratio: queueRatio, saveRatio } = useQueueRatio(viewRef);
  const editorRef = useRef<HTMLDivElement | null>(null);
  useMotionBlur(editorRef, editorKey, "content");

  const hasPausedMessage = activePending !== null;
  useEffect(() => {
    if (!hasPausedMessage) {
      return;
    }

    function handleKeyDown(event: KeyboardEvent): void {
      const isForwardShortcut =
        event.key === "Enter" && (event.metaKey || event.ctrlKey) && !event.altKey;
      if (!isForwardShortcut) {
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      if (!event.repeat) {
        void forward();
      }
    }

    // Runs before the editor, which would add a blank line on Cmd+Enter.
    window.addEventListener("keydown", handleKeyDown, true);
    return () => {
      window.removeEventListener("keydown", handleKeyDown, true);
    };
  }, [forward, hasPausedMessage]);

  const inspectorMessage = useMemo<InspectorMessage | null>(() => {
    if (activePending === null || activeDraft === null) {
      return null;
    }
    const isRequest = activePending.direction === "request";
    const editedMessage: InspectorMessage = {
      ...buildInspectorMessageFromPending(activePending),
      method: isRequest ? activeDraft.method : null,
      url: isRequest ? activeDraft.url : null,
      status: isRequest ? null : activeDraft.status,
      headers: activeDraft.headers,
    };
    if (activePending.isBinary) {
      return editedMessage;
    }
    return {
      ...editedMessage,
      bodyText: activeDraft.bodyText,
      sizeBytes: new TextEncoder().encode(activeDraft.bodyText).length,
    };
  }, [activeDraft, activePending]);

  const editor = (
    <div ref={editorRef} className="intercept-view__editor">
      {activePending !== null && activeDraft !== null && inspectorMessage !== null ? (
        <HttpMessageInspector
          key={editorKey}
          kind={activePending.direction}
          message={inspectorMessage}
          editable
          bodyTruncated={activePending.bodyTruncated}
          rawText={activeDraft.rawText}
          rawProblem={activeDraft.rawProblem}
          onRawTextChange={session.setDraftRawText}
          onHeadersChange={session.setDraftHeaders}
          onBodyChange={session.setDraftBody}
        />
      ) : (
        <EmptyState
          icon={<Icon name="interceptLarge" />}
          title={interceptEnabled ? "Nothing Paused" : "Intercept Is Off"}
          subtitle={
            interceptEnabled
              ? "Matching requests will stop here"
              : "Turn it on to pause and edit requests"
          }
          action={
            <Button onClick={() => onInterceptEnabledChange(!interceptEnabled)}>
              {interceptEnabled ? "Turn Off" : "Turn On"}
            </Button>
          }
        />
      )}
    </div>
  );

  if (session.pendingIntercepts.length === 0 || queueRatio === null) {
    return (
      <div ref={viewRef} className="intercept-view">
        {editor}
      </div>
    );
  }

  const queue = (
    <div className="intercept-view__queue">
      <div className="source-list" role="listbox" aria-label="Paused flows">
        {session.pendingIntercepts.map((pending) => {
          const pendingKey = pendingKeyFor(pending);
          const isActive = pendingKey === editorKey;
          const rowText = describePending(pending);
          return (
            <button
              key={pendingKey}
              type="button"
              role="option"
              aria-selected={isActive}
              className={classNames("source-list__row", isActive && "is-selected")}
              onClick={() => session.selectPending(pendingKey)}
            >
              <span className="source-list__text">
                <span className="source-list__title">{rowText.title}</span>
                <span className="source-list__detail">{rowText.detail}</span>
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );

  return (
    <div ref={viewRef} className="intercept-view">
      <SplitPane
        direction="horizontal"
        initialRatio={queueRatio}
        onResized={saveRatio}
        primaryMinPx={160}
        secondaryMinPx={360}
        primary={queue}
        secondary={editor}
      />
    </div>
  );
}
