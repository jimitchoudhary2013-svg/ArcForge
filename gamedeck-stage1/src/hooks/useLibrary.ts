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

export interface LibraryState {
  games: GameView[];
  running: Record<number, RunningGame>;
  loading: boolean;
  error: string | null;
  notice: string | null;
  dismissError: () => void;
  dismissNotice: () => void;
  refresh: () => Promise<void>;
  launch: (gameId: number) => Promise<void>;
  forceQuit: (gameId: number) => Promise<void>;
  addGame: (game: NewGame) => Promise<GameView | null>;
  updateGame: (gameId: number, patch: GameUpdate) => Promise<void>;
  deleteGame: (gameId: number) => Promise<void>;
  openFolder: (gameId: number) => Promise<void>;
}

export function useLibrary(): LibraryState {
  const [games, setGames] = useState<GameView[]>([]);
  const [running, setRunning] = useState<Record<number, RunningGame>>({});
  const [loading, setLoading] = useState(true);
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
      setRunning(Object.fromEntries(active.map((r) => [r.gameId, r])));
      setError(null);
    } catch (err) {
      if (mounted.current) setError(errorMessage(err));
    } finally {
      if (mounted.current) setLoading(false);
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
    const unlisteners = [
      listen<RunningGame>("game-launched", (event) => {
        setRunning((current) => ({ ...current, [event.payload.gameId]: event.payload }));
      }),
      listen<RunningGame>("game-updated", (event) => {
        setRunning((current) => ({ ...current, [event.payload.gameId]: event.payload }));
      }),
      listen<GameExited>("game-exited", async (event) => {
        const { gameId } = event.payload;
        setRunning((current) => {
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

  const launch = useCallback(async (gameId: number) => {
    try {
      const started = await api.launchGame(gameId);
      setRunning((current) => ({ ...current, [gameId]: started }));
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    }
  }, []);

  const forceQuit = useCallback(async (gameId: number) => {
    try {
      await api.forceQuit(gameId);
    } catch (err) {
      setError(errorMessage(err));
    }
  }, []);

  const addGame = useCallback(async (game: NewGame) => {
    try {
      const created = await api.addGame(game);
      setGames((current) =>
        [...current, created].sort((a, b) => a.sortTitle.localeCompare(b.sortTitle)),
      );
      setNotice(`${created.title} added to the library.`);
      return created;
    } catch (err) {
      setError(errorMessage(err));
      return null;
    }
  }, []);

  const updateGame = useCallback(
    async (gameId: number, patch: GameUpdate) => {
      try {
        const updated = await api.updateGame(gameId, patch);
        replaceGame(updated);
        setError(null);
      } catch (err) {
        setError(errorMessage(err));
      }
    },
    [replaceGame],
  );

  const deleteGame = useCallback(async (gameId: number) => {
    try {
      await api.deleteGame(gameId);
      setGames((current) => current.filter((game) => game.id !== gameId));
    } catch (err) {
      setError(errorMessage(err));
    }
  }, []);

  const openFolder = useCallback(async (gameId: number) => {
    try {
      await api.openInstallFolder(gameId);
    } catch (err) {
      setError(errorMessage(err));
    }
  }, []);

  return {
    games,
    running,
    loading,
    error,
    notice,
    dismissError: () => setError(null),
    dismissNotice: () => setNotice(null),
    refresh,
    launch,
    forceQuit,
    addGame,
    updateGame,
    deleteGame,
    openFolder,
  };
}
