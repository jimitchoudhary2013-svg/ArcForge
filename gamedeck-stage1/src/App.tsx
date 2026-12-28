import { useMemo, useState } from "react";
import { AddGameDialog } from "./components/AddGameDialog";
import { GameDetailsDialog } from "./components/GameDetailsDialog";
import { GameGrid } from "./components/GameGrid";
import { Toast } from "./components/Toast";
import { TopBar } from "./components/TopBar";
import type { SortKey } from "./components/TopBar";
import { ControllerIcon, PlusIcon } from "./components/Icons";
import { useLibrary } from "./hooks/useLibrary";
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

  const changeTheme = (next: ThemePreference) => {
    setPreference(next);
    setTheme(next);
  };

  const visible = useMemo(() => {
    const scored = library.games
      .filter((game) => !game.hidden)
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
  }, [library.games, query, sort]);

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
        gameCount={library.games.filter((game) => !game.hidden).length}
        onAddGame={() => setAdding(true)}
      />

      <main className="flex-1 overflow-y-auto px-5 py-5">
        {library.loading ? (
          <p className="text-sm text-ink-2">Opening your library…</p>
        ) : library.games.length === 0 ? (
          <EmptyLibrary onAddGame={() => setAdding(true)} />
        ) : visible.length === 0 ? (
          <p className="text-sm text-ink-2">
            Nothing matches “{query}”. Try part of the title or a tag.
          </p>
        ) : (
          <GameGrid
            games={visible}
            running={library.running}
            onLaunch={(id) => void library.launch(id)}
            onForceQuit={(id) => void library.forceQuit(id)}
            onOpenDetails={(game) => setDetailsId(game.id)}
          />
        )}
      </main>

      <div className="pointer-events-none fixed bottom-5 right-5 z-50 flex flex-col items-end gap-2">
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
          onDelete={library.deleteGame}
          onOpenFolder={library.openFolder}
        />
      )}
    </div>
  );
}

function EmptyLibrary({ onAddGame }: { onAddGame: () => void }) {
  return (
    <div className="mx-auto mt-16 max-w-md text-center">
      <ControllerIcon className="mx-auto h-12 w-12 text-ink-3" />
      <h2 className="mt-4 text-lg font-semibold text-ink-1">Your library is empty</h2>
      <p className="mt-1.5 text-sm text-ink-2">
        Add a game by pointing GameDeck at its executable. Folder scanning and
        storefront detection arrive in the next stage.
      </p>
      <button
        type="button"
        onClick={onAddGame}
        className="focusable mt-5 inline-flex items-center gap-1.5 rounded-lg bg-accent px-3.5 py-2 text-sm font-semibold text-white transition hover:brightness-110"
      >
        <PlusIcon /> Add your first game
      </button>
    </div>
  );
}
