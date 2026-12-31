import { useCallback, useLayoutEffect, useState, type RefObject } from "react";

const STORAGE_KEY = "mandar.interceptQueueRatio";
const DEFAULT_QUEUE_WIDTH = 240;

export interface QueueRatio {
  /** Null until the view has been measured. */
  readonly ratio: number | null;
  readonly saveRatio: (ratio: number) => void;
}

function readStoredRatio(): number | null {
  try {
    const storedRatio = Number(window.localStorage.getItem(STORAGE_KEY));
    return storedRatio > 0 && storedRatio < 1 ? storedRatio : null;
  } catch {
    return null;
  }
}

/** Kept outside the split pane, which goes away whenever nothing is paused. */
export function useQueueRatio(viewRef: RefObject<HTMLElement | null>): QueueRatio {
  const [ratio, setRatio] = useState<number | null>(readStoredRatio);

  useLayoutEffect(() => {
    const viewWidth = viewRef.current?.clientWidth ?? 0;
    if (viewWidth > 0) {
      setRatio((current) => current ?? DEFAULT_QUEUE_WIDTH / viewWidth);
    }
  }, [viewRef]);

  const saveRatio = useCallback((nextRatio: number): void => {
    setRatio(nextRatio);
    try {
      window.localStorage.setItem(STORAGE_KEY, String(nextRatio));
    } catch {
      return;
    }
  }, []);

  return { ratio, saveRatio };
}
