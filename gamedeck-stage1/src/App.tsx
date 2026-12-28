import { useCallback, useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { AddGameDialog } from "./components/AddGameDialog";
import { ClosingDialog } from "./components/ClosingDialog";
import { ForceQuitDialog } from "./components/ForceQuitDialog";
import { GameDetailsDialog } from "./components/GameDetailsDialog";
import { GameGrid } from "./components/GameGrid";
import { Toast } from "./components/Toast";
import { TopBar } from "./components/TopBar";
import type { SortKey } from "./components/TopBar";
import { ControllerIcon, PlusIcon } from "./components/Icons";
import { useLibrary } from "./hooks/useLibrary";
import { api } from "./lib/api";
import { matchScore } from "./lib/search";
import { readPreference, setPreference } from "./lib/theme";
import type { ThemePreference } from "./lib/theme";
import type { GameView } from "./lib/types";

export default function App() {
  const library = useLibrary();
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<SortKey>("lastPlayed");
  const [theme, setTheme] = useState<ThemePreference>(() => readPreference());
  const [adding, setAdding] = useState(false);
  const [detailsId, setDetailsId] = useState<number | null>(null);
  const [showHidden, setShowHidden] = useState(false);
  const [closing, setClosing] = useState(false);
  const [quittingId, setQuittingId] = useState<number | null>(null);

  // The backend asks before closing while a game is running.
  useEffect(() => {
    const unlisten = listen("close-while-playing", () => setClosing(true));
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, []);

  const cancelClose = useCallback(() => {
    setClosing(false);
    void api.cancelClose();
  }, []);

  // The last game ended while the question was on screen: nothing left to ask.
  const playing = Object.values(library.running);
  const nothingRunning = playing.length === 0;
  useEffect(() => {
    if (closing && nothingRunning) cancelClose();
  }, [closing, nothingRunning, cancelClose]);

  const changeTheme = (next: ThemePreference) => {
    setPreference(next);
    setTheme(next);
  };

  const visible = useMemo(() => {
    const scored = library.games
      .filter((game) => game.hidden === showHidden)
      .map((game) => ({
        game,
        score: query ? matchScore(game.title, game.tags, query) : 0,
      }))
      .filter((entry): entry is { game: GameView; score: number } => entry.score !== null);

    if (query) {
      scored.sort((a, b) => a.score - b.score || a.game.sortTitle.localeCompare(b.game.sortTitle));
      return scored.map((entry) => entry.game);
    }

    const games = scored.map((entry) => entry.game);
    switch (sort) {
      case "title":
        return games.sort((a, b) => a.sortTitle.localeCompare(b.sortTitle));
      case "playtime":
        return games.sort((a, b) => b.playtimeS - a.playtimeS);
      case "added":
        return games.sort((a, b) => b.addedAt - a.addedAt);
      case "lastPlayed":
      default:
        return games.sort(
          (a, b) =>
            (b.lastPlayedAt ?? 0) - (a.lastPlayedAt ?? 0) ||
            a.sortTitle.localeCompare(b.sortTitle),
        );
    }
  }, [library.games, query, sort, showHidden]);

  const hiddenCount = library.games.filter((game) => game.hidden).length;

  // Gone as soon as the game stops by itself.
  const quitting = quittingId === null ? undefined : library.running[quittingId];

  // Always read the live row so the panel reflects a save immediately.
  const details = detailsId === null ? null : library.games.find((g) => g.id === detailsId) ?? null;

  return (
    <div className="flex h-full flex-col bg-surface-0 text-ink-1">
      <TopBar
        query={query}
        onQueryChange={setQuery}
        sort={sort}
        onSortChange={setSort}
        theme={theme}
        onThemeChange={changeTheme}
        gameCount={library.games.length - hiddenCount}
        hiddenCount={hiddenCount}
        showingHidden={showHidden}
        onToggleHidden={() => setShowHidden((current) => !current)}
        onAddGame={() => setAdding(true)}
      />

      <main className="flex-1 overflow-y-auto px-5 py-5">
        {library.status === "loading" ? (
          <p className="text-sm text-ink-2">Opening your library…</p>
        ) : library.status === "failed" ? (
          <LibraryFailed onRetry={() => void library.refresh()} />
        ) : library.games.length === 0 ? (
          <EmptyLibrary onAddGame={() => setAdding(true)} />
        ) : visible.length === 0 ? (
          <p className="text-sm text-ink-2">
            {query
              ? `Nothing matches “${query}”. Try part of the title or a tag.`
              : showHidden
                ? "No hidden games."
                : "Every game in your library is hidden."}
          </p>
        ) : (
          <GameGrid
            games={visible}
            running={library.running}
            starting={library.starting}
            onLaunch={(id) => void library.launch(id)}
            onForceQuit={setQuittingId}
            onOpenDetails={(game) => setDetailsId(game.id)}
          />
        )}
      </main>

      <div className="pointer-events-none fixed bottom-5 right-5 z-[60] flex flex-col items-end gap-2">
        {library.error && (
          <Toast message={library.error} tone="error" onDismiss={library.dismissError} />
        )}
        {library.notice && (
          <Toast message={library.notice} tone="info" onDismiss={library.dismissNotice} />
        )}
      </div>

      {adding && (
        <AddGameDialog onClose={() => setAdding(false)} onSubmit={library.addGame} />
      )}

      {details && (
        <GameDetailsDialog
          game={details}
          isRunning={Boolean(library.running[details.id])}
          onClose={() => setDetailsId(null)}
          onSave={library.updateGame}
          onLocate={library.setExecutable}
          onDelete={library.deleteGame}
          onOpenFolder={library.openFolder}
        />
      )}

      {quitting && (
        <ForceQuitDialog
          title={quitting.title}
          onCancel={() => setQuittingId(null)}
          onConfirm={() => {
            setQuittingId(null);
            void library.forceQuit(quitting.gameId);
          }}
        />
      )}

      {closing && !nothingRunning && (
        <ClosingDialog
          playing={playing.map((game) => game.title)}
          onCancel={cancelClose}
          onKeepCounting={() => {
            setClosing(false);
            void api.closeWhenGamesEnd();
          }}
          onQuit={() => void api.quitNow()}
        />
      )}
    </div>
  );
}

function LibraryFailed({ onRetry }: { onRetry: () => void }) {
  return (
    <div className="mx-auto mt-16 max-w-md text-center">
      <h2 className="text-lg font-semibold text-ink-1">Your library didn't load</h2>
      <p className="mt-1.5 text-sm text-ink-2">
        Your games and playtime are still saved. Try again, and restart GameDeck if it
        keeps happening.
      </p>
      <button
        type="button"
        onClick={onRetry}
        className="focusable mt-5 rounded-lg bg-accent px-3.5 py-2 text-sm font-semibold text-on-accent transition hover:brightness-110"
      >
        Try again
      </button>
    </div>
  );
}

function EmptyLibrary({ onAddGame }: { onAddGame: () => void }) {
  return (
    <div className="mx-auto mt-16 max-w-md text-center">
      <ControllerIcon className="mx-auto text-5xl text-ink-3" />
      <h2 className="mt-4 text-lg font-semibold text-ink-1">Your library is empty</h2>
      <p className="mt-1.5 text-sm text-ink-2">
        Add a game by choosing the .exe file you normally open to play it.
      </p>
      <button
        type="button"
        onClick={onAddGame}
        className="focusable mt-5 inline-flex items-center gap-1.5 rounded-lg bg-accent px-3.5 py-2 text-sm font-semibold text-on-accent transition hover:brightness-110"
      >
        <PlusIcon /> Add your first game
      </button>
    </div>
  );
}
