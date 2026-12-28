import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "../lib/api";
import { errorMessage } from "../lib/types";
import type {
  GameExited,
  GameUpdate,
  GameView,
  Launcher,
  NewGame,
  RunningGame,
  SearchProgress,
  SearchReport,
} from "../lib/types";
import { isFavorite, withFavorite } from "../lib/views";

/** Nobody plays for less than this. The game failed to start. */
const CLOSED_AT_ONCE_S = 5;

const IDLE: SearchProgress = { running: false, label: "", done: 0, total: 0 };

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
  const [progress, setProgress] = useState<SearchProgress>(IDLE);
  const [launchers, setLaunchers] = useState<Launcher[]>([]);
  /** What the last search could not do. */
  const [problems, setProblems] = useState<string[]>([]);

  // Avoids a state update after unmount when a slow command resolves late.
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  // While games trickle in, one reload at a time is plenty: a request that
  // comes in during another is answered by one more afterwards.
  const loading = useRef(false);
  const again = useRef(false);

  const refresh = useCallback(async () => {
    if (loading.current) {
      again.current = true;
      return;
    }
    loading.current = true;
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
    } finally {
      loading.current = false;
      if (again.current) {
        again.current = false;
        void refresh();
      }
    }
  }, []);

  const refreshLaunchers = useCallback(async () => {
    try {
      const found = await api.listLaunchers();
      if (mounted.current) setLaunchers(found);
    } catch {
      // The library works without the list; the next search tries again.
    }
  }, []);

  const replaceGame = useCallback((updated: GameView) => {
    setGames((current) =>
      current.map((game) => (game.id === updated.id ? updated : game)),
    );
  }, []);

  useEffect(() => {
    void refresh();
    void refreshLaunchers();
    void api.findingProgress().then(setProgress, () => undefined);
  }, [refresh, refreshLaunchers]);

  // Backend events keep the UI honest even when a game exits on its own.
  useEffect(() => {
    const track = (game: RunningGame) =>
      setRunning((current) => {
        const next = { ...current, [game.gameId]: game };
        if (game.waiting) delete next[game.gameId];
        return next;
      });

    const unlisteners = [
      listen("library-changed", () => void refresh()),
      listen<SearchProgress>("search-progress", (event) => setProgress(event.payload)),
      listen<SearchReport>("search-finished", (event) => {
        const { added } = event.payload;
        setProblems(event.payload.problems);
        if (added > 0) {
          setNotice(`${added} ${added === 1 ? "game" : "games"} added to your library.`);
        }
        void refreshLaunchers();
      }),
      listen<RunningGame>("game-launched", (event) => track(event.payload)),
      listen<RunningGame>("game-updated", (event) => track(event.payload)),
      listen<GameExited>("game-exited", async (event) => {
        const { gameId, sessionId, durationS, endedReason } = event.payload;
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
          if (!mounted.current) return;
          replaceGame(fresh);
          if (endedReason === "exited" && durationS < CLOSED_AT_ONCE_S) {
            setError(closedAtOnce(fresh));
          }
        } catch {
          void refresh();
        }
      }),
    ];
    return () => {
      void Promise.all(unlisteners).then((fns) => fns.forEach((fn) => fn()));
    };
  }, [refresh, refreshLaunchers, replaceGame]);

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

  const setCover = useCallback(
    (gameId: number, picture: string) =>
      attempt(async () => replaceGame(await api.setCover(gameId, picture))),
    [attempt, replaceGame],
  );

  const setStartDirectly = useCallback(
    (gameId: number, direct: boolean) =>
      attempt(async () => replaceGame(await api.setStartDirectly(gameId, direct))),
    [attempt, replaceGame],
  );

  const toggleFavorite = useCallback(
    (game: GameView) =>
      attempt(async () => {
        const tags = withFavorite(game.tags, !isFavorite(game));
        replaceGame(await api.updateGame(game.id, { tags }));
      }),
    [attempt, replaceGame],
  );

  const findGames = useCallback(
    () =>
      attempt(async () => {
        const report = await api.findGames();
        if (report.problems.length > 0) throw new Error(report.problems[0]);
        if (report.added === 0 && !report.stopped) setNotice("No new games. Your library is up to date.");
      }),
    [attempt],
  );

  const stopFinding = useCallback(() => attempt(() => api.stopFinding()), [attempt]);

  const openLauncher = useCallback(
    (launcher: Launcher) => attempt(() => api.openLauncher(launcher.id)),
    [attempt],
  );

  const includeLauncher = useCallback(
    (launcher: Launcher, included: boolean) =>
      attempt(async () => setLaunchers(await api.includeLauncher(launcher.id, included))),
    [attempt],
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
    progress,
    launchers,
    problems,
    dismissError,
    dismissNotice,
    showError: setError,
    showNotice: setNotice,
    refresh,
    launch,
    forceQuit,
    addGame,
    updateGame,
    setExecutable,
    setCover,
    setStartDirectly,
    toggleFavorite,
    findGames,
    stopFinding,
    openLauncher,
    includeLauncher,
    deleteGame,
    openFolder,
  };
}

function closedAtOnce({ title, startsWith, startDirectly }: GameView): string {
  const what = `${title} closed right after it started.`;
  if (!startsWith) return `${what} Check its file and launch options under Edit on its page.`;
  return startDirectly
    ? `${what} It may need ${startsWith}. Turn off “Start without ${startsWith}” under Edit on its page.`
    : `${what} Start it in ${startsWith} to see why.`;
}
