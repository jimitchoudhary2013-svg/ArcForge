import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { play } from "../lib/sound";
import { errorMessage } from "../lib/types";
import type { Download, Downloads } from "../lib/types";

const OFTEN_MS = 3_000;
const SELDOM_MS = 30_000;

/** What Steam is installing, as Steam wrote it down. */
export function useDownloads(
  watching: boolean,
  onError: (message: string) => void,
  onInstalled: (download: Download) => void,
) {
  const [overview, setOverview] = useState<Downloads | null>(null);
  const before = useRef(new Map<string, Download["state"]>());
  const installed = useRef(onInstalled);
  installed.current = onInstalled;

  const take = useCallback((next: Downloads) => {
    for (const download of next.downloads) {
      const was = before.current.get(download.appId);
      if (was && was !== "installed" && download.state === "installed") {
        play("done");
        installed.current(download);
      }
    }
    before.current = new Map(next.downloads.map((one) => [one.appId, one.state]));
    setOverview(next);
  }, []);

  const busy = Boolean(
    overview?.downloads.some((one) => !["installed", "notStarted"].includes(one.state)),
  );
  useEffect(() => {
    let gone = false;
    const look = () =>
      void api.listDownloads().then(
        (next) => !gone && take(next),
        () => undefined, // The next look tries again.
      );
    look();
    const id = window.setInterval(
      () => !document.hidden && look(),
      watching || busy ? OFTEN_MS : SELDOM_MS,
    );
    return () => {
      gone = true;
      window.clearInterval(id);
    };
  }, [watching, busy, take]);

  const attempt = useCallback(
    async (action: () => Promise<Downloads | void>): Promise<boolean> => {
      try {
        const next = await action();
        if (next) take(next);
        return true;
      } catch (err) {
        play("problem");
        onError(errorMessage(err));
        return false;
      }
    },
    [onError, take],
  );

  return {
    overview,
    install: (appId: string, title: string) =>
      attempt(() => api.installFromSteam(appId, title)),
    forget: (appId: string) => attempt(() => api.forgetDownload(appId)),
    manage: () => attempt(() => api.openSteamDownloads()),
  };
}

export type Installs = ReturnType<typeof useDownloads>;
