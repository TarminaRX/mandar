import { useEffect, useRef, useState } from "react";
import type { FlowDetail, FlowId } from "../../domain/types";
import { getFlowDetail } from "../../ipc/flows";

const RAPID_SELECTION_WINDOW_MS = 120;
const RAPID_SELECTION_DELAY_MS = 80;

export type FlowDetailState =
  | { readonly kind: "empty" }
  | { readonly kind: "loading" }
  | { readonly kind: "ready"; readonly detail: FlowDetail }
  | { readonly kind: "failed"; readonly errorMessage: string };

/**
 * Keeps the previous flow on screen until the next one arrives, so the inspector never blinks.
 * A new `liveBytes` loads the same flow again, because its response has grown.
 */
export function useFlowDetail(
  flowId: FlowId | null,
  liveBytes: number | null,
  onError: (message: string) => void,
): FlowDetailState {
  const [detailState, setDetailState] = useState<FlowDetailState>({ kind: "empty" });
  const lastSelectionTimeRef = useRef(Number.NEGATIVE_INFINITY);

  const onErrorRef = useRef(onError);
  onErrorRef.current = onError;

  useEffect(() => {
    if (flowId === null) {
      setDetailState({ kind: "empty" });
      return;
    }

    const selectedFlowId = flowId;
    let active = true;

    async function loadDetail(): Promise<void> {
      const result = await getFlowDetail(selectedFlowId);
      if (!active) {
        return;
      }
      if (!result.ok) {
        setDetailState({ kind: "failed", errorMessage: result.error.message });
        onErrorRef.current(result.error.message);
        return;
      }
      setDetailState({ kind: "ready", detail: result.value });
    }

    setDetailState((previous) => (previous.kind === "ready" ? previous : { kind: "loading" }));

    // A held arrow key passes many rows, and only the one it stops on needs its bodies.
    const selectionTime = performance.now();
    const isRapidSelection =
      selectionTime - lastSelectionTimeRef.current < RAPID_SELECTION_WINDOW_MS;
    lastSelectionTimeRef.current = selectionTime;

    if (!isRapidSelection) {
      void loadDetail();
      return () => {
        active = false;
      };
    }

    const timer = window.setTimeout(() => {
      void loadDetail();
    }, RAPID_SELECTION_DELAY_MS);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [flowId, liveBytes]);

  return detailState;
}
