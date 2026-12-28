import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "../lib/api";
import { errorMessage } from "../lib/types";
import type {
  GameExited,
  GameUpdate,
  GameView,
  NewGame,
  RunningGame,
} from "../lib/types";

type Status = "loading" | "ready" | "failed";

/**
 * Library state plus every action on it. Actions report failure by returning
 * false and setting `error`, so a dialog can stay open with its contents intact.
 */
export function useLibrary() {
  const [games, setGames] = useState<GameView[]>([]);
  const [running, setRunning] = useState<Record<number, RunningGame>>({});
  const [starting, setStarting] = useState<ReadonlySet<number>>(new Set());
  const [status, setStatus] = useState<Status>("loading");
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  // Avoids a state update after unmount when a slow command resolves late.
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const refresh = useCallback(async () => {
    try {
      const [library, active] = await Promise.all([
        api.listGames(true),
        api.runningGames(),
      ]);
      if (!mounted.current) return;
      setGames(library);
      setRunning(
        Object.fromEntries(
          active.filter((r) => !r.waiting).map((r) => [r.gameId, r]),
        ),
      );
      setStatus("ready");
    } catch (err) {
      if (!mounted.current) return;
      setError(errorMessage(err));
      // Keep showing a library that already loaded.
      setStatus((current) => (current === "ready" ? current : "failed"));
    }
  }, []);

  const replaceGame = useCallback((updated: GameView) => {
    setGames((current) =>
      current.map((game) => (game.id === updated.id ? updated : game)),
    );
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  // Backend events keep the UI honest even when a game exits on its own.
  useEffect(() => {
    const track = (game: RunningGame) =>
      setRunning((current) => {
        const next = { ...current, [game.gameId]: game };
        if (game.waiting) delete next[game.gameId];
        return next;
      });

    const unlisteners = [
      listen<RunningGame>("game-launched", (event) => track(event.payload)),
      listen<RunningGame>("game-updated", (event) => track(event.payload)),
      listen<GameExited>("game-exited", async (event) => {
        const { gameId, sessionId } = event.payload;
        setRunning((current) => {
          // A session that ended because the game was started again.
          if (current[gameId] && current[gameId].sessionId !== sessionId) return current;
          const next = { ...current };
          delete next[gameId];
          return next;
        });
        // Pull the one row back so playtime and last-played are current.
        try {
          const fresh = await api.getGame(gameId);
          if (mounted.current) replaceGame(fresh);
        } catch {
          void refresh();
        }
      }),
    ];
    return () => {
      void Promise.all(unlisteners).then((fns) => fns.forEach((fn) => fn()));
    };
  }, [refresh, replaceGame]);

  const attempt = useCallback(async (action: () => Promise<void>): Promise<boolean> => {
    try {
      await action();
      setError(null);
      return true;
    } catch (err) {
      setError(errorMessage(err));
      return false;
    }
  }, []);

  const launch = useCallback(
    async (gameId: number) => {
      setStarting((current) => new Set(current).add(gameId));
      await attempt(async () => {
        const started = await api.launchGame(gameId);
        setRunning((current) => ({ ...current, [gameId]: started }));
      });
      setStarting((current) => {
        const next = new Set(current);
        next.delete(gameId);
        return next;
      });
    },
    [attempt],
  );

  const addGame = useCallback(
    (game: NewGame) =>
      attempt(async () => {
        const created = await api.addGame(game);
        setGames((current) => [...current, created]);
        setNotice(`${created.title} added to your library.`);
      }),
    [attempt],
  );

  const updateGame = useCallback(
    (gameId: number, patch: GameUpdate) =>
      attempt(async () => replaceGame(await api.updateGame(gameId, patch))),
    [attempt, replaceGame],
  );

  const setExecutable = useCallback(
    (gameId: number, exePath: string) =>
      attempt(async () => replaceGame(await api.setExecutable(gameId, exePath))),
    [attempt, replaceGame],
  );

  const deleteGame = useCallback(
    (gameId: number) =>
      attempt(async () => {
        await api.deleteGame(gameId);
        setGames((current) => current.filter((game) => game.id !== gameId));
      }),
    [attempt],
  );

  const forceQuit = useCallback(
    (gameId: number) => attempt(() => api.forceQuit(gameId)),
    [attempt],
  );

  const openFolder = useCallback(
    (gameId: number) => attempt(() => api.openInstallFolder(gameId)),
    [attempt],
  );

  const dismissError = useCallback(() => setError(null), []);
  const dismissNotice = useCallback(() => setNotice(null), []);

  return {
    games,
    running,
    starting,
    status,
    error,
    notice,
    dismissError,
    dismissNotice,
    refresh,
    launch,
    forceQuit,
    addGame,
    updateGame,
    setExecutable,
    deleteGame,
    openFolder,
  };
}
