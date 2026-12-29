import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { errorMessage, isBackendError } from "../lib/types";
import type { AccountStatus } from "../lib/types";

const SIGNED_OUT: AccountStatus = {
  signedIn: false,
  offline: false,
  ended: false,
  email: null,
  suggestedName: null,
  hasGooglePicture: false,
  profile: null,
};

/** The person's own account. The library never waits for any of this. */
export function useAccount(onError: (message: string) => void) {
  /** Null until the first answer. */
  const [status, setStatus] = useState<AccountStatus | null>(null);
  const [waiting, setWaiting] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  /** Counts the tries, so an old one that ends late changes nothing. */
  const tries = useRef(0);

  const take = useCallback((next: AccountStatus) => {
    setStatus(next);
    if (next.ended) setProblem("Your sign-in has ended. Sign in again to go on.");
  }, []);

  const refresh = useCallback(async () => {
    try {
      take(await api.accountStatus());
    } catch (err) {
      onError(errorMessage(err));
      setStatus((now) => now ?? SIGNED_OUT);
    }
  }, [onError, take]);

  useEffect(() => void refresh(), [refresh]);

  // Back online: find out what is true now.
  const offline = status?.offline ?? false;
  useEffect(() => {
    if (!offline) return;
    const look = () => void refresh();
    window.addEventListener("focus", look);
    window.addEventListener("online", look);
    return () => {
      window.removeEventListener("focus", look);
      window.removeEventListener("online", look);
    };
  }, [offline, refresh]);

  /** Resolves to what came of it, or null if it didn't work out. */
  const signIn = useCallback(async (): Promise<AccountStatus | null> => {
    const mine = ++tries.current;
    setWaiting(true);
    setProblem(null);
    try {
      const next = await api.signIn();
      if (mine !== tries.current) return null;
      take(next);
      return next;
    } catch (err) {
      if (mine !== tries.current) return null;
      const cancelled = isBackendError(err) && err.kind === "sign_in_cancelled";
      if (!cancelled) setProblem(errorMessage(err));
      return null;
    } finally {
      if (mine === tries.current) setWaiting(false);
    }
  }, [take]);

  const cancel = useCallback(() => {
    tries.current += 1;
    setWaiting(false);
    void api.cancelSignIn();
  }, []);

  const openPage = useCallback(() => {
    api.openSignInPage().catch((err) => setProblem(errorMessage(err)));
  }, []);

  /** Runs one change and shows what came of it. Resolves false on failure. */
  const change = useCallback(
    async (action: () => Promise<AccountStatus>): Promise<boolean> => {
      setBusy(true);
      setProblem(null);
      try {
        take(await action());
        return true;
      } catch (err) {
        if (isBackendError(err) && err.kind === "signed_out") setStatus(SIGNED_OUT);
        setProblem(errorMessage(err));
        return false;
      } finally {
        setBusy(false);
      }
    },
    [take],
  );

  const forgive = useCallback(() => setProblem(null), []);

  return { status, waiting, busy, problem, signIn, cancel, openPage, change, forgive, refresh };
}

export type Account = ReturnType<typeof useAccount>;
