import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { errorMessage, isBackendError } from "../lib/types";
import type { StoreAsk, StoreItem, StorePage } from "../lib/types";
import { isOver } from "../lib/store";

export interface StoreList {
  items: StoreItem[];
  loading: boolean;
  /** Why there is nothing, in words for the user. */
  problem: string | null;
  /** The user switched Discover off. */
  off: boolean;
  old: boolean;
  more: boolean;
  loadMore: () => void;
  retry: () => void;
}

/** One shelf from a store. Asks again when `ask` changes; null asks nothing. */
export function useShelf(ask: StoreAsk | null): StoreList {
  const key = ask ? JSON.stringify(ask) : null;
  const [state, setState] = useState({
    key,
    items: [] as StoreItem[],
    page: 0,
    loading: key !== null,
    problem: null as string | null,
    off: false,
    old: false,
    more: false,
  });
  const latest = useRef("");

  const load = useCallback((asked: string, page: number) => {
    const ticket = `${asked} ${page} ${Math.random()}`;
    latest.current = ticket;
    setState((now) => ({
      ...now,
      key: asked,
      items: page === 0 ? [] : now.items,
      loading: true,
      problem: null,
      off: false,
    }));
    api.storeShelf(JSON.parse(asked) as StoreAsk, page).then(
      (shelf) => {
        if (latest.current !== ticket) return;
        setState((now) => {
          const known = new Set(now.items.map((item) => item.id));
          const fresh = shelf.items.filter((item) => !known.has(item.id) && !isOver(item));
          return {
            ...now,
            items: page === 0 ? shelf.items.filter((item) => !isOver(item)) : [...now.items, ...fresh],
            page,
            loading: false,
            old: shelf.old,
            more: shelf.more,
          };
        });
      },
      (err) => {
        if (latest.current !== ticket) return;
        setState((now) => ({
          ...now,
          loading: false,
          problem: errorMessage(err),
          off: isBackendError(err) && err.kind === "discover_off",
        }));
      },
    );
  }, []);

  useEffect(() => {
    if (key === null) {
      latest.current = "";
      return;
    }
    load(key, 0);
  }, [key, load]);

  const current = state.key === key;
  return {
    items: current ? state.items : [],
    loading: key !== null && (!current || state.loading),
    problem: current ? state.problem : null,
    off: current && state.off,
    old: current && state.old,
    more: current && state.more && state.problem === null,
    loadMore: () => key && !state.loading && load(key, state.page + 1),
    retry: () => key && load(key, state.items.length > 0 ? state.page + 1 : 0),
  };
}

const pages = new Map<string, Promise<StorePage>>();

/** A game's page on Steam. Kept, because its picture is asked for as well. */
export function steamPage(appId: string): Promise<StorePage> {
  const known = pages.get(appId);
  if (known) return known;
  const asked = api.storePage(appId);
  pages.set(appId, asked);
  // A failure is worth another try later.
  asked.catch(() => pages.delete(appId));
  return asked;
}

export function useSteamPage(appId: string | null) {
  const [state, setState] = useState<{ id: string | null; page: StorePage | null; problem: string | null }>({
    id: null,
    page: null,
    problem: null,
  });
  useEffect(() => {
    if (!appId) return;
    let gone = false;
    steamPage(appId).then(
      (page) => !gone && setState({ id: appId, page, problem: null }),
      (err) => !gone && setState({ id: appId, page: null, problem: errorMessage(err) }),
    );
    return () => {
      gone = true;
    };
  }, [appId]);
  const current = state.id === appId;
  return {
    page: current ? state.page : null,
    problem: current ? state.problem : null,
    loading: appId !== null && !current,
  };
}
