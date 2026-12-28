import { useEffect, useState } from "react";
import { formatElapsed } from "../lib/format";

/** Ticks once a second; only mounted while a game is actually running. */
export function RunningClock({ startedAt }: { startedAt: number }) {
  const [now, setNow] = useState(() => Date.now() / 1000);

  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now() / 1000), 1000);
    return () => window.clearInterval(id);
  }, []);

  return <span className="tabular-nums">{formatElapsed(now - startedAt)}</span>;
}

/**
 * A stop button appears under the pointer the moment a game starts, so it
 * ignores clicks for a while: a double click on Play must not go on to stop the
 * game it just started.
 */
export function useArmed(): boolean {
  const [armed, setArmed] = useState(false);
  useEffect(() => {
    const id = window.setTimeout(() => setArmed(true), 1500);
    return () => window.clearTimeout(id);
  }, []);
  return armed;
}
