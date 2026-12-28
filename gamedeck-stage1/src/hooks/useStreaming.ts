import { useCallback, useEffect, useState } from "react";
import { api } from "../lib/api";
import { errorMessage } from "../lib/types";
import type { StreamingStatus } from "../lib/types";

/** Sunshine and Moonlight, and everything the window can ask of them. */
export function useStreaming(onError: (message: string | null) => void) {
  const [status, setStatus] = useState<StreamingStatus | null>(null);
  const [busy, setBusy] = useState(false);

  const refresh = useCallback(async () => {
    try {
      setStatus(await api.streamingStatus());
    } catch (err) {
      onError(errorMessage(err));
    }
  }, [onError]);

  useEffect(() => {
    void refresh();
    // Sunshine may have been started or set up in the meantime.
    window.addEventListener("focus", refresh);
    return () => window.removeEventListener("focus", refresh);
  }, [refresh]);

  /** Runs one change and shows what came of it. Resolves false on failure. */
  const change = useCallback(
    async (action: () => Promise<StreamingStatus>): Promise<boolean> => {
      setBusy(true);
      onError(null);
      try {
        setStatus(await action());
        return true;
      } catch (err) {
        onError(errorMessage(err));
        void refresh();
        return false;
      } finally {
        setBusy(false);
      }
    },
    [onError, refresh],
  );

  const open = useCallback(
    async (app: () => Promise<void>) => {
      try {
        await app();
      } catch (err) {
        onError(errorMessage(err));
      }
    },
    [onError],
  );

  return { status, busy, refresh, change, open };
}

export type Streaming = ReturnType<typeof useStreaming>;
