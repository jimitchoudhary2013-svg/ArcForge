import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { AddGameDialog } from "./components/AddGameDialog";
import { Banner } from "./components/Banner";
import { ClosingDialog } from "./components/ClosingDialog";
import { ForceQuitDialog } from "./components/ForceQuitDialog";
import { GameDetailsDialog } from "./components/GameDetailsDialog";
import { GameGrid } from "./components/GameGrid";
import { SettingsPage } from "./components/SettingsPage";
import { Sidebar } from "./components/Sidebar";
import type { Counts } from "./components/Sidebar";
import { StreamingPage } from "./components/StreamingPage";
import { Toast } from "./components/Toast";
import { TopBar } from "./components/TopBar";
import { Welcome } from "./components/Welcome";
import { ghostButton, primaryButton } from "./components/Dialog";
import { OpenIcon } from "./components/Icons";
import { useDroppedCovers } from "./hooks/useDroppedCovers";
import { useLibrary } from "./hooks/useLibrary";
import { useStreaming } from "./hooks/useStreaming";
import { api } from "./lib/api";
import { matchScore } from "./lib/search";
import { readPreference, setPreference } from "./lib/theme";
import type { ThemePreference } from "./lib/theme";
import { errorMessage } from "./lib/types";
import type { GameView, Launcher } from "./lib/types";
import { bannerGame, isInView, ownTags, sortGames } from "./lib/views";
import type { SortKey, View } from "./lib/views";

export default function App() {
  const library = useLibrary();
  const streaming = useStreaming(library.showError);
  const [view, setView] = useState<View>({ kind: "library" });
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<SortKey>("lastPlayed");
  const [theme, setTheme] = useState<ThemePreference>(() => readPreference());
  const [adding, setAdding] = useState(false);
  const [detailsId, setDetailsId] = useState<number | null>(null);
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

  const { launch, setCover, toggleFavorite, showError } = library;
  const dropTargetId = useDroppedCovers((id, picture) => void setCover(id, picture), showError);

  const onLaunch = useCallback((id: number) => void launch(id), [launch]);
  const onFavorite = useCallback((game: GameView) => void toggleFavorite(game), [toggleFavorite]);
  const onOpenDetails = useCallback((game: GameView) => setDetailsId(game.id), []);

  const counts = useMemo(() => count(library.games), [library.games]);
  const visible = useMemo(() => {
    if (!query.trim()) {
      const order = view.kind === "recent" ? "lastPlayed" : sort;
      return sortGames(library.games.filter((game) => isInView(game, view)), order);
    }
    // Searching looks everywhere, whatever is open.
    return library.games
      .filter((game) => !game.hidden || view.kind === "hidden")
      .map((game) => ({ game, score: matchScore(game.title, ownTags(game), query) }))
      .filter((entry): entry is { game: GameView; score: number } => entry.score !== null)
      .sort((a, b) => a.score - b.score || a.game.sortTitle.localeCompare(b.game.sortTitle))
      .map((entry) => entry.game);
  }, [library.games, query, sort, view]);

  const banner =
    view.kind === "library" && !query.trim() ? bannerGame(library.games, library.running) : null;

  // Gone as soon as the game stops by itself.
  const quitting = quittingId === null ? undefined : library.running[quittingId];
  // Always read the live row so the panel reflects a save immediately.
  const details = detailsId === null ? null : library.games.find((g) => g.id === detailsId) ?? null;

  const show = (next: View) => {
    setView(next);
    setQuery("");
    if (next.kind === "streaming") void streaming.refresh();
  };

  const search = (next: string) => {
    setQuery(next);
    if (next && (view.kind === "streaming" || view.kind === "settings")) {
      setView({ kind: "library" });
    }
  };

  const chooseFolder = async () => {
    const picked = await open({
      multiple: false,
      directory: true,
      title: "Choose a folder with games in it",
    });
    if (typeof picked !== "string") return;
    try {
      await api.addScanFolder(picked);
      void library.findGames();
    } catch (err) {
      showError(errorMessage(err));
    }
  };

  const sunshine = streaming.status?.sunshine;
  const openable =
    view.kind === "launcher" && !query.trim()
      ? library.launchers.find((launcher) => launcher.id === view.id && launcher.installed)
      : undefined;

  // A different list starts at its top.
  const page = useRef<HTMLElement>(null);
  const place = view.kind === "launcher" ? `launcher ${view.id}` : view.kind;
  const list = `${place} ${sort} ${query.trim()}`;
  useEffect(() => {
    // The braces matter: scrollTo returns a promise in Chromium, and React
    // would take that for something to call when cleaning up.
    page.current?.scrollTo(0, 0);
  }, [list]);

  return (
    <div className="flex h-full bg-surface-0 text-ink-1">
      <Sidebar
        view={view}
        onView={show}
        counts={counts}
        launchers={library.launchers}
        onOpenLauncher={(launcher) => void library.openLauncher(launcher)}
        streamingNeedsYou={Boolean(
          sunshine && (sunshine.problem || sunshine.waiting > 0 || sunshine.needsRestart),
        )}
      />

      <div className="flex min-w-0 flex-1 flex-col">
        <TopBar
          query={query}
          onQueryChange={search}
          progress={library.progress}
          onFindGames={() => void library.findGames()}
          onStopFinding={() => void library.stopFinding()}
          onAddGame={() => setAdding(true)}
        />

        <main ref={page} className="min-h-0 flex-1 overflow-y-auto px-7 pb-10 pt-2">
          {view.kind === "streaming" ? (
            <StreamingPage streaming={streaming} onError={showError} />
          ) : view.kind === "settings" ? (
            <SettingsPage
              launchers={library.launchers}
              problems={library.problems}
              theme={theme}
              onThemeChange={(next) => {
                setPreference(next);
                setTheme(next);
              }}
              onIncludeLauncher={library.includeLauncher}
              onFindGames={() => void library.findGames()}
              onError={showError}
            />
          ) : library.status === "loading" ? (
            <p className="text-sm text-ink-2">Opening your library…</p>
          ) : library.status === "failed" ? (
            <LibraryFailed onRetry={() => void library.refresh()} />
          ) : library.games.length === 0 ? (
            <Welcome
              progress={library.progress}
              launchers={library.launchers}
              onChooseFolder={() => void chooseFolder()}
              onAddGame={() => setAdding(true)}
            />
          ) : (
            <>
              {banner && (
                <Banner
                  game={banner}
                  running={library.running[banner.id]}
                  starting={library.starting.has(banner.id)}
                  onLaunch={onLaunch}
                  onForceQuit={setQuittingId}
                  onOpenDetails={onOpenDetails}
                  onFavorite={onFavorite}
                />
              )}
              <div className="mb-5 flex flex-wrap items-center gap-x-4 gap-y-2">
                <h2 className="title text-xl text-ink-1">
                  {heading(view, query, library.launchers)}
                </h2>
                <span className="mr-auto pt-0.5 text-sm tabular-nums text-ink-3">
                  {visible.length}
                </span>
                {openable && (
                  <button
                    type="button"
                    onClick={() => void library.openLauncher(openable)}
                    className={ghostButton}
                  >
                    <OpenIcon /> Open {openable.name}
                  </button>
                )}
                {!query.trim() && view.kind !== "recent" && visible.length > 1 && (
                  <label className="flex items-center gap-2 text-sm text-ink-2">
                    Sort by
                    <select
                      value={sort}
                      onChange={(event) => setSort(event.target.value as SortKey)}
                      className="focusable select rounded-lg border border-line bg-surface-1 px-2.5 py-1.5 text-sm text-ink-1"
                    >
                      <option value="lastPlayed">Last played</option>
                      <option value="title">Name</option>
                      <option value="playtime">Playtime</option>
                      <option value="size">Size</option>
                      <option value="added">Date added</option>
                    </select>
                  </label>
                )}
              </div>
              {visible.length === 0 ? (
                <p className="max-w-prose text-sm leading-relaxed text-ink-2">
                  {nothing(view, query)}
                </p>
              ) : (
                <GameGrid
                  games={visible}
                  list={list}
                  running={library.running}
                  starting={library.starting}
                  dropTargetId={dropTargetId}
                  onLaunch={onLaunch}
                  onForceQuit={setQuittingId}
                  onOpenDetails={onOpenDetails}
                  onFavorite={onFavorite}
                />
              )}
            </>
          )}
        </main>
      </div>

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
          key={details.id}
          game={details}
          isRunning={Boolean(library.running[details.id])}
          canStream={Boolean(sunshine)}
          onClose={() => setDetailsId(null)}
          onSave={library.updateGame}
          onLocate={library.setExecutable}
          onCover={library.setCover}
          onStartDirectly={library.setStartDirectly}
          onStream={(id, on) => streaming.change(() => api.setStreamed(id, on))}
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

function count(games: GameView[]): Counts {
  const inView = (view: View) => games.filter((game) => isInView(game, view)).length;
  const launchers: Record<string, number> = {};
  for (const game of games) {
    if (isInView(game, { kind: "launcher", id: game.source })) {
      launchers[game.source] = (launchers[game.source] ?? 0) + 1;
    }
  }
  return {
    library: inView({ kind: "library" }),
    favorites: inView({ kind: "favorites" }),
    recent: inView({ kind: "recent" }),
    own: inView({ kind: "own" }),
    away: inView({ kind: "away" }),
    hidden: inView({ kind: "hidden" }),
    launchers,
  };
}

function heading(view: View, query: string, launchers: Launcher[]): string {
  if (query.trim()) return `Results for “${query.trim()}”`;
  switch (view.kind) {
    case "favorites":
      return "Favourites";
    case "recent":
      return "Recently played";
    case "launcher":
      return launchers.find((launcher) => launcher.id === view.id)?.name ?? "Games";
    case "own":
      return "Added by you";
    case "away":
      return "Not installed";
    case "hidden":
      return "Hidden";
    default:
      return "All games";
  }
}

function nothing(view: View, query: string): string {
  if (query.trim()) return "Nothing matches. Try part of the title or a tag.";
  switch (view.kind) {
    case "favorites":
      return "Press the heart on a game and it shows up here.";
    case "recent":
      return "Games you play appear here for a month.";
    case "launcher":
      return "No games from here are installed. Install one and it shows up by itself.";
    case "away":
      return "Everything in your library is installed.";
    case "hidden":
      return "No hidden games.";
    default:
      return "Every game in your library is hidden or not installed.";
  }
}

function LibraryFailed({ onRetry }: { onRetry: () => void }) {
  return (
    <div className="max-w-md">
      <h2 className="title text-2xl text-ink-1">Your library didn't load</h2>
      <p className="mt-2 text-sm leading-relaxed text-ink-2">
        Your games and playtime are still saved. Try again, and restart GameDeck if it
        keeps happening.
      </p>
      <button type="button" onClick={onRetry} className={`${primaryButton} mt-5`}>
        Try again
      </button>
    </div>
  );
}
