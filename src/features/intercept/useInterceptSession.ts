import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { HttpHeader, InterceptDecision, PendingIntercept } from "../../domain/types";
import { resolveIntercept } from "../../ipc/intercept";
import {
  buildForwardDecision,
  createInterceptDraft,
  editDraftBody,
  editDraftHeaders,
  editDraftRawText,
  type InterceptDraft,
} from "./interceptEdits";
import { pendingKeyFor, type PendingKey } from "./pendingQueue";

export interface InterceptSessionOptions {
  readonly pendingIntercepts: readonly PendingIntercept[];
  readonly onError: (message: string) => void;
  readonly onResolved: (resolvedKey: PendingKey) => void;
}

export interface InterceptSession {
  readonly pendingIntercepts: readonly PendingIntercept[];
  readonly activePending: PendingIntercept | null;
  readonly activeDraft: InterceptDraft | null;
  readonly resolving: boolean;
  readonly selectPending: (key: PendingKey) => void;
  readonly setDraftHeaders: (headers: readonly HttpHeader[]) => void;
  readonly setDraftBody: (body: string) => void;
  readonly setDraftRawText: (rawText: string) => void;
  readonly forward: () => Promise<void>;
  readonly forwardAndInterceptResponse: () => Promise<void>;
  readonly drop: () => Promise<void>;
}

type InterceptDrafts = ReadonlyMap<PendingKey, InterceptDraft>;

const NO_DRAFTS: InterceptDrafts = new Map();

export function useInterceptSession(options: InterceptSessionOptions): InterceptSession {
  const { pendingIntercepts, onError, onResolved } = options;

  const onErrorRef = useRef(onError);
  onErrorRef.current = onError;

  const onResolvedRef = useRef(onResolved);
  onResolvedRef.current = onResolved;

  const [selectedKey, setSelectedKey] = useState<PendingKey | null>(null);
  const [drafts, setDrafts] = useState<InterceptDrafts>(NO_DRAFTS);
  const [resolving, setResolving] = useState(false);
  const resolvingRef = useRef(false);

  const activePending =
    pendingIntercepts.find((pending) => pendingKeyFor(pending) === selectedKey) ??
    pendingIntercepts[0] ??
    null;
  const activeKey = activePending === null ? null : pendingKeyFor(activePending);

  // Without this, an older flow's response would take the place of the message being edited.
  useEffect(() => {
    setSelectedKey(activeKey);
  }, [activeKey]);

  useEffect(() => {
    const pausedKeys = new Set(pendingIntercepts.map(pendingKeyFor));
    setDrafts((previous) => {
      const keptDrafts = [...previous].filter(([key]) => pausedKeys.has(key));
      return keptDrafts.length === previous.size ? previous : new Map(keptDrafts);
    });
  }, [pendingIntercepts]);

  const activeDraft = useMemo<InterceptDraft | null>(() => {
    if (activePending === null || activeKey === null) {
      return null;
    }
    return drafts.get(activeKey) ?? createInterceptDraft(activePending);
  }, [activeKey, activePending, drafts]);

  const updateDraft = useCallback(
    (edit: (pending: PendingIntercept, draft: InterceptDraft) => InterceptDraft): void => {
      if (activePending === null) {
        return;
      }
      const editedKey = pendingKeyFor(activePending);
      setDrafts((previous) => {
        const currentDraft = previous.get(editedKey) ?? createInterceptDraft(activePending);
        return new Map(previous).set(editedKey, edit(activePending, currentDraft));
      });
    },
    [activePending],
  );

  const setDraftHeaders = useCallback(
    (headers: readonly HttpHeader[]): void => {
      updateDraft((_pending, draft) => editDraftHeaders(draft, headers));
    },
    [updateDraft],
  );

  const setDraftBody = useCallback(
    (body: string): void => {
      updateDraft((pending, draft) => editDraftBody(pending, draft, body));
    },
    [updateDraft],
  );

  const setDraftRawText = useCallback(
    (rawText: string): void => {
      updateDraft((pending, draft) => editDraftRawText(pending, draft, rawText));
    },
    [updateDraft],
  );

  const resolveWithDecision = useCallback(
    async (pending: PendingIntercept, decision: InterceptDecision): Promise<void> => {
      if (resolvingRef.current) {
        return;
      }

      resolvingRef.current = true;
      setResolving(true);

      const result = await resolveIntercept(pending.flowId, decision);

      resolvingRef.current = false;
      setResolving(false);

      if (!result.ok) {
        onErrorRef.current(result.error.message);
        return;
      }

      onResolvedRef.current(pendingKeyFor(pending));
    },
    [],
  );

  const forwardDraft = useCallback(
    async (pausesResponse: boolean): Promise<void> => {
      if (activePending === null || activeDraft === null) {
        return;
      }

      const decision = buildForwardDecision(activePending, activeDraft, pausesResponse);
      if (!decision.ok) {
        onErrorRef.current(decision.error);
        return;
      }
      await resolveWithDecision(activePending, decision.value);
    },
    [activeDraft, activePending, resolveWithDecision],
  );

  const forward = useCallback((): Promise<void> => forwardDraft(false), [forwardDraft]);

  const forwardAndInterceptResponse = useCallback(async (): Promise<void> => {
    if (activePending?.direction === "request") {
      await forwardDraft(true);
    }
  }, [activePending, forwardDraft]);

  const drop = useCallback(async (): Promise<void> => {
    if (activePending !== null) {
      await resolveWithDecision(activePending, { kind: "drop" });
    }
  }, [activePending, resolveWithDecision]);

  return {
    pendingIntercepts,
    activePending,
    activeDraft,
    resolving,
    selectPending: setSelectedKey,
    setDraftHeaders,
    setDraftBody,
    setDraftRawText,
    forward,
    forwardAndInterceptResponse,
    drop,
  };
}
