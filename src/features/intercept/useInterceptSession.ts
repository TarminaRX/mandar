import { useCallback, useMemo, useRef, useState } from "react";
import type {
  FlowId,
  HttpHeader,
  InterceptDecision,
  PendingIntercept,
} from "../../domain/types";
import { resolveIntercept } from "../../ipc/intercept";

export interface InterceptSessionOptions {
  readonly pendingIntercepts: readonly PendingIntercept[];
  readonly onError: (message: string) => void;
  readonly onResolved: (flowId: FlowId) => void;
}

export interface InterceptSession {
  readonly pendingIntercepts: readonly PendingIntercept[];
  readonly activePending: PendingIntercept | null;
  readonly editedHeaders: readonly HttpHeader[];
  readonly editedBodyText: string;
  readonly hasEdits: boolean;
  readonly resolving: boolean;
  readonly selectPending: (flowId: FlowId) => void;
  readonly setDraftHeaders: (headers: readonly HttpHeader[]) => void;
  readonly setDraftBody: (body: string) => void;
  readonly forward: () => Promise<void>;
  readonly forwardAndInterceptResponse: () => Promise<void>;
  readonly drop: () => Promise<void>;
}

interface InterceptDraft {
  readonly key: string;
  readonly headers: readonly HttpHeader[];
  readonly bodyText: string;
}

interface EditedPayload {
  readonly headers: readonly HttpHeader[];
  readonly bodyText: string | null;
  readonly bodyBase64: string | null;
}

const EMPTY_HEADERS: readonly HttpHeader[] = [];

function buildDraftKey(pending: PendingIntercept): string {
  return `${pending.flowId}:${pending.direction}`;
}

function areHeadersEqual(first: readonly HttpHeader[], second: readonly HttpHeader[]): boolean {
  if (first.length !== second.length) {
    return false;
  }

  for (let index = 0; index < first.length; index += 1) {
    const firstHeader = first[index];
    const secondHeader = second[index];
    if (
      firstHeader === undefined ||
      secondHeader === undefined ||
      firstHeader.name !== secondHeader.name ||
      firstHeader.value !== secondHeader.value
    ) {
      return false;
    }
  }

  return true;
}

function buildEditedPayload(
  pending: PendingIntercept,
  headers: readonly HttpHeader[],
  bodyText: string,
): EditedPayload {
  if (pending.isBinary) {
    return {
      headers,
      bodyText: pending.bodyText,
      bodyBase64: pending.bodyBase64,
    };
  }

  return {
    headers,
    bodyText,
    bodyBase64: null,
  };
}

export function useInterceptSession(options: InterceptSessionOptions): InterceptSession {
  const { pendingIntercepts, onError, onResolved } = options;

  const onErrorRef = useRef(onError);
  onErrorRef.current = onError;

  const onResolvedRef = useRef(onResolved);
  onResolvedRef.current = onResolved;

  const [selectedFlowId, setSelectedFlowId] = useState<FlowId | null>(null);
  const [draft, setDraft] = useState<InterceptDraft | null>(null);
  const [resolving, setResolving] = useState(false);
  const resolvingRef = useRef(false);

  const activePending = useMemo<PendingIntercept | null>(() => {
    if (selectedFlowId !== null) {
      const selected = pendingIntercepts.find((pending) => pending.flowId === selectedFlowId);
      if (selected !== undefined) {
        return selected;
      }
    }
    return pendingIntercepts[0] ?? null;
  }, [pendingIntercepts, selectedFlowId]);

  const activeKey = activePending === null ? null : buildDraftKey(activePending);

  let editedHeaders: readonly HttpHeader[] = EMPTY_HEADERS;
  let editedBodyText = "";

  if (activePending !== null && activeKey !== null) {
    if (draft !== null && draft.key === activeKey) {
      editedHeaders = draft.headers;
      editedBodyText = draft.bodyText;
    } else {
      editedHeaders = activePending.headers;
      editedBodyText = activePending.bodyText ?? "";
    }
  }

  const hasEdits =
    activePending !== null &&
    (editedBodyText !== (activePending.bodyText ?? "") ||
      !areHeadersEqual(editedHeaders, activePending.headers));

  const selectPending = useCallback((flowId: FlowId): void => {
    setSelectedFlowId(flowId);
  }, []);

  const setDraftHeaders = useCallback(
    (headers: readonly HttpHeader[]): void => {
      if (activePending === null || activeKey === null) {
        return;
      }

      setDraft((previous) => {
        if (previous !== null && previous.key === activeKey) {
          return { key: activeKey, headers, bodyText: previous.bodyText };
        }
        return {
          key: activeKey,
          headers,
          bodyText: activePending.bodyText ?? "",
        };
      });
    },
    [activeKey, activePending],
  );

  const setDraftBody = useCallback(
    (body: string): void => {
      if (activePending === null || activeKey === null) {
        return;
      }

      setDraft((previous) => {
        if (previous !== null && previous.key === activeKey) {
          return { key: activeKey, headers: previous.headers, bodyText: body };
        }
        return {
          key: activeKey,
          headers: activePending.headers,
          bodyText: body,
        };
      });
    },
    [activeKey, activePending],
  );

  const resolveWithDecision = useCallback(
    async (flowId: FlowId, decision: InterceptDecision): Promise<void> => {
      if (resolvingRef.current) {
        return;
      }

      resolvingRef.current = true;
      setResolving(true);

      const result = await resolveIntercept(flowId, decision);

      resolvingRef.current = false;
      setResolving(false);

      if (!result.ok) {
        onErrorRef.current(result.error.message);
        return;
      }

      onResolvedRef.current(flowId);
    },
    [],
  );

  const forward = useCallback(async (): Promise<void> => {
    if (activePending === null) {
      return;
    }

    let decision: InterceptDecision;
    if (hasEdits) {
      const payload = buildEditedPayload(activePending, editedHeaders, editedBodyText);
      decision = {
        kind: "forwardModified",
        method: null,
        url: null,
        status: null,
        headers: payload.headers,
        bodyText: payload.bodyText,
        bodyBase64: payload.bodyBase64,
      };
    } else {
      decision = { kind: "forwardOriginal" };
    }

    await resolveWithDecision(activePending.flowId, decision);
  }, [activePending, editedBodyText, editedHeaders, hasEdits, resolveWithDecision]);

  const forwardAndInterceptResponse = useCallback(async (): Promise<void> => {
    if (activePending === null || activePending.direction !== "request") {
      return;
    }

    const payload = buildEditedPayload(activePending, editedHeaders, editedBodyText);
    await resolveWithDecision(activePending.flowId, {
      kind: "forwardAndInterceptResponse",
      method: null,
      url: null,
      headers: payload.headers,
      bodyText: payload.bodyText,
      bodyBase64: payload.bodyBase64,
    });
  }, [activePending, editedBodyText, editedHeaders, resolveWithDecision]);

  const drop = useCallback(async (): Promise<void> => {
    if (activePending === null) {
      return;
    }

    await resolveWithDecision(activePending.flowId, { kind: "drop" });
  }, [activePending, resolveWithDecision]);

  return {
    pendingIntercepts,
    activePending,
    editedHeaders,
    editedBodyText,
    hasEdits,
    resolving,
    selectPending,
    setDraftHeaders,
    setDraftBody,
    forward,
    forwardAndInterceptResponse,
    drop,
  };
}
