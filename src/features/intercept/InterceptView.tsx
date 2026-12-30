import type { ReactElement } from "react";
import {
  buildInspectorMessageFromPending,
  HttpMessageInspector,
  type InspectorMessage,
} from "../../components/http/HttpMessageInspector";
import { Button } from "../../components/primitives/Button";
import { classNames } from "../../components/primitives/classNames";
import { EmptyState } from "../../components/primitives/EmptyState";
import { Icon } from "../../components/primitives/Icon";
import type { PendingIntercept } from "../../domain/types";
import type { InterceptSession } from "./useInterceptSession";
import "../../components/layout/SourceList.css";
import "./InterceptView.css";

export interface InterceptToolbarActionsProps {
  readonly session: InterceptSession;
}

export interface InterceptViewProps {
  readonly session: InterceptSession;
  readonly interceptEnabled: boolean;
  readonly onEnableIntercept: () => void;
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
    return { host: "", path: url };
  }
}

function describePending(pending: PendingIntercept): PendingRowText {
  const { host, path } = describePendingLocation(pending.url);
  if (pending.direction === "request") {
    return { title: path, detail: `${pending.method} ${host}` };
  }
  const statusLabel = pending.status === null ? "Response" : String(pending.status);
  return { title: path, detail: `${statusLabel} from ${host}` };
}

export function InterceptToolbarActions({
  session,
}: InterceptToolbarActionsProps): ReactElement | null {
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

export function InterceptView({
  session,
  interceptEnabled,
  onEnableIntercept,
}: InterceptViewProps): ReactElement {
  const activePending = session.activePending;

  let inspectorMessage: InspectorMessage | null = null;
  if (activePending !== null) {
    const baseMessage = buildInspectorMessageFromPending(activePending);
    if (activePending.isBinary) {
      inspectorMessage = {
        ...baseMessage,
        headers: session.editedHeaders,
      };
    } else {
      inspectorMessage = {
        ...baseMessage,
        headers: session.editedHeaders,
        bodyText: session.editedBodyText,
        sizeBytes: new TextEncoder().encode(session.editedBodyText).length,
      };
    }
  }

  return (
    <div className="intercept-view">
      {session.pendingIntercepts.length > 0 ? (
        <div className="intercept-view__queue">
          <div className="source-list" role="listbox" aria-label="Paused flows">
            {session.pendingIntercepts.map((pending) => {
              const isActive =
                activePending !== null &&
                pending.flowId === activePending.flowId &&
                pending.direction === activePending.direction;
              const rowText = describePending(pending);
              return (
                <button
                  key={`${pending.flowId}:${pending.direction}`}
                  type="button"
                  role="option"
                  aria-selected={isActive}
                  className={classNames("source-list__row", isActive && "is-selected")}
                  onClick={() => session.selectPending(pending.flowId)}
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
      ) : null}

      <div className="intercept-view__editor">
        {activePending !== null && inspectorMessage !== null ? (
          <HttpMessageInspector
            key={`${activePending.flowId}:${activePending.direction}`}
            kind={activePending.direction}
            message={inspectorMessage}
            editable
            onHeadersChange={session.setDraftHeaders}
            onBodyChange={session.setDraftBody}
          />
        ) : (
          <EmptyState
            icon={<Icon name="intercept" size={40} strokeWidth={1.3} />}
            title={interceptEnabled ? "Nothing Paused" : "Intercept Is Off"}
            subtitle={
              interceptEnabled
                ? "Matching requests will stop here"
                : "Turn it on to pause and edit requests"
            }
            action={
              !interceptEnabled ? (
                <Button onClick={onEnableIntercept}>Turn On</Button>
              ) : null
            }
          />
        )}
      </div>
    </div>
  );
}
