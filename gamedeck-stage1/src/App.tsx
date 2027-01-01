import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { AccountPage } from "./components/AccountPage";
import { AddGameDialog } from "./components/AddGameDialog";
import { CallCard } from "./components/CallCard";
import { ClipsPage } from "./components/ClipsPage";
import { ClosingDialog } from "./components/ClosingDialog";
import { primaryButton } from "./components/Dialog";
import { Browse, Discover } from "./components/Discover";
import { DownloadsPage } from "./components/DownloadsPage";
import { ForceQuitDialog } from "./components/ForceQuitDialog";
import { FriendsPage } from "./components/FriendsPage";
import { GameDetailsDialog } from "./components/GameDetailsDialog";
import { GamePage } from "./components/GamePage";
import { Home, steamIds } from "./components/Home";
import { Library } from "./components/Library";
import { SearchPage } from "./components/SearchPage";
import { SettingsPage } from "./components/SettingsPage";
import { Ambient, Dock, TopStrip } from "./components/Shell";
import { StorePage } from "./components/StorePage";
import { StreamingPage } from "./components/StreamingPage";
import { Toast } from "./components/Toast";
import { Welcome } from "./components/Welcome";
import { useAccount } from "./hooks/useAccount";
import { useDownloads } from "./hooks/useDownloads";
import { useDroppedCovers } from "./hooks/useDroppedCovers";
import { useFriends } from "./hooks/useFriends";
import { useLibrary } from "./hooks/useLibrary";
import { useStreaming } from "./hooks/useStreaming";
import { rememberAsked, wasAsked } from "./lib/account";
import { api } from "./lib/api";
import type { Colour } from "./lib/colour";
import { matchScore } from "./lib/search";
import { play } from "./lib/sound";
import { readPreference, setPreference } from "./lib/theme";
import type { ThemePreference } from "./lib/theme";
import { errorMessage } from "./lib/types";
import type { GameView, StoreItem } from "./lib/types";
import { isInView, ownTags, sortGames } from "./lib/views";
import type { Place, SortKey, View } from "./lib/views";

/** A page the user can come back to, at the height they left it. */
interface Visit {
  place: Place;
  height: number;
}

export default function App() {
  const library = useLibrary();
  const streaming = useStreaming(library.showError);
  const account = useAccount(library.showError);
  const friends = useFriends(
    Boolean(account.status?.signedIn && account.status.profile),
    library.showError,
    library.showNotice,
  );
  const [history, setHistory] = useState<Visit[]>([{ place: { kind: "home" }, height: 0 }]);
  const [view, setView] = useState<View>({ kind: "library" });
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<SortKey>("lastPlayed");
  const [theme, setTheme] = useState<ThemePreference>(() => readPreference());
  const [adding, setAdding] = useState(false);
  const [editingId, setEditingId] = useState<number | null>(null);
  const [closing, setClosing] = useState(false);
  const [quittingId, setQuittingId] = useState<number | null>(null);
  const [colour, setColour] = useState<Colour | null>(null);
  const [over, setOver] = useState(false);
  const [onArt, setOnArt] = useState(false);
  const page = useRef<HTMLElement>(null);

  const visit = history[history.length - 1];
  const { place } = visit;
  const searching = query.trim() !== "";

  // The backend asks before closing while a game is running.
  useEffect(() => {
    const unlisten = listen("close-while-playing", () => setClosing(true));
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, []);

  // A saved clip is announced wherever the user happens to be.
  const { showError: clipFailed, showNotice: clipSaved } = library;
  useEffect(() => {
    const listeners = [
      listen<{ name: string }>("clip-saved", (event) => clipSaved(`Clip saved: ${event.payload.name}`)),
      listen<string>("clip-failed", (event) => clipFailed(event.payload)),
    ];
    return () => listeners.forEach((listener) => void listener.then((stop) => stop()));
  }, [clipFailed, clipSaved]);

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

  const { launch, setCover, toggleFavorite, showError, showNotice, refresh } = library;
  const dropTargetId = useDroppedCovers((id, picture) => void setCover(id, picture), showError);

  const installs = useDownloads(place.kind === "downloads", showError, (download) => {
    showNotice(`${download.title} is installed.`);
    // It should be in the library right away, not at the next look round.
    void api.findGames().then(() => refresh(), () => undefined);
  });

  // ---------------------------------------------------------------- moving

  const go = useCallback((next: Place) => {
    const height = page.current?.scrollTop ?? 0;
    setQuery("");
    setHistory((now) => {
      const here = { ...now[now.length - 1], height };
      const top = !["game", "store", "browse"].includes(next.kind);
      // The dock's own pages start over; anything opened from a page goes on top.
      return [...(top ? [] : [...now.slice(0, -1), here]), { place: next, height: 0 }].slice(-30);
    });
  }, []);

  const back = useCallback(() => {
    if (query) {
      setQuery("");
      return;
    }
    setHistory((now) => (now.length > 1 ? now.slice(0, -1) : now));
  }, [query]);

  // Offered once, by itself. After that only when asked for.
  const signedOut = account.status !== null && !account.status.signedIn;
  useEffect(() => {
    if (!signedOut || wasAsked()) return;
    rememberAsked();
    go({ kind: "account" });
  }, [signedOut, go]);

  const { signIn, forgive } = account;
  const startSignIn = async () => {
    const status = await signIn();
    if (!status) return;
    rememberAsked();
    if (!status.profile) go({ kind: "account" });
    else {
      setHistory([{ place: { kind: "home" }, height: 0 }]);
      showNotice(`Welcome back, ${status.profile.displayName}.`);
    }
  };

  // What went wrong last time is old news on the next visit.
  const onAccountPage = place.kind === "account";
  useEffect(() => {
    if (!onAccountPage) forgive();
  }, [onAccountPage, forgive]);
  /** Signing in has the window to itself. */
  const alone =
    onAccountPage &&
    !searching &&
    (!account.status?.signedIn || (!account.status.profile && !account.status.offline));

  useEffect(() => {
    if (place.kind === "streaming") void streaming.refresh();
    // Only on arrival.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [place.kind]);

  // The mouse's back button, Alt+Left, and Escape when no dialog wants it.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (document.querySelector('[role="dialog"]')) return;
      const typing = (event.target as HTMLElement | null)?.tagName === "INPUT";
      if ((event.key === "ArrowLeft" && event.altKey) || (event.key === "Escape" && !typing)) {
        event.preventDefault();
        back();
      }
    };
    const onMouse = (event: MouseEvent) => {
      if (event.button !== 3) return;
      event.preventDefault();
      if (!document.querySelector('[role="dialog"]')) back();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("mouseup", onMouse);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mouseup", onMouse);
    };
  }, [back]);

  const where = searching ? `search ${query.trim()}` : JSON.stringify(place);
  const height = searching ? 0 : visit.height;
  useEffect(() => {
    // The braces matter: scrollTo returns a promise in Chromium, and React
    // would take that for something to call when cleaning up.
    page.current?.scrollTo(0, height);
  }, [where, height]);

  // Whether a page opens with a picture depends on what it found, so look.
  useEffect(() => setOnArt(Boolean(page.current?.querySelector(".arc-cut"))));

  // ---------------------------------------------------------------- games

  const onLaunch = useCallback((id: number) => void launch(id), [launch]);
  const onFavorite = useCallback((game: GameView) => void toggleFavorite(game), [toggleFavorite]);
  const openGame = useCallback((id: number) => {
    play("open");
    go({ kind: "game", id });
  }, [go]);
  const onOpenDetails = useCallback((game: GameView) => openGame(game.id), [openGame]);
  const onOpenItem = useCallback((item: StoreItem) => {
    play("open");
    go({ kind: "store", item });
  }, [go]);

  const { games } = library;
  const owned = useMemo(() => steamIds(games), [games]);
  const ownId = useCallback(
    (appId: string) =>
      games.find((game) => game.source === "steam" && game.sourceAppId === appId && game.ready)?.id ??
      null,
    [games],
  );
  const visible = useMemo(() => {
    if (!searching) {
      const order = view.kind === "recent" ? "lastPlayed" : sort;
      return sortGames(games.filter((game) => isInView(game, view)), order);
    }
    // Searching looks everywhere, whatever is open.
    return games
      .filter((game) => !game.hidden)
      .map((game) => ({ game, score: matchScore(game.title, ownTags(game), query) }))
      .filter((entry): entry is { game: GameView; score: number } => entry.score !== null)
      .sort((a, b) => a.score - b.score || a.game.sortTitle.localeCompare(b.game.sortTitle))
      .map((entry) => entry.game);
  }, [games, query, searching, sort, view]);

  // Gone as soon as the game stops by itself.
  const quitting = quittingId === null ? undefined : library.running[quittingId];
  // Always read the live row so the panel reflects a save immediately.
  const editing = editingId === null ? null : (games.find((g) => g.id === editingId) ?? null);
  const current = place.kind === "game" ? games.find((game) => game.id === place.id) : undefined;

  // Its page has nothing to show any more once a game was removed.
  const removed = place.kind === "game" && library.status === "ready" && !current;
  useEffect(() => {
    if (removed) setHistory((now) => (now.length > 1 ? now.slice(0, -1) : [{ place: { kind: "library" }, height: 0 }]));
  }, [removed]);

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

  const getSteam = () =>
    void api.getLauncher("steam").catch((err) => showError(errorMessage(err)));

  const installAgain = (game: GameView) => {
    if (game.source === "steam" && game.sourceAppId) {
      void installs.install(game.sourceAppId, game.title).then((asked) => {
        if (asked) go({ kind: "downloads" });
      });
      return;
    }
    const launcher = library.launchers.find((one) => one.id === game.source);
    if (launcher) void library.openLauncher(launcher);
  };

  const sunshine = streaming.status?.sunshine;
  const active = installs.overview?.downloads.find((one) =>
    ["downloading", "finishing"].includes(one.state),
  );
  const waiting =
    installs.overview?.downloads.filter((one) => ["askingInSteam", "notStarted"].includes(one.state))
      .length ?? 0;

  const shelf = {
    running: library.running,
    starting: library.starting,
    dropTargetId,
    onLaunch,
    onForceQuit: setQuittingId,
    onOpenDetails,
    onFavorite,
  };

  return (
    <div className="relative h-full bg-surface-0 text-ink-1">
      <Ambient colour={colour} still={!nothingRunning} />
      {!alone && (
        <TopStrip
          query={query}
          onQueryChange={setQuery}
          canGoBack={history.length > 1 && !searching}
          onBack={() => {
            play("tap");
            back();
          }}
          onHome={() => go({ kind: "home" })}
          account={account.status}
          onAccount={() => {
            play("tap");
            go({ kind: "account" });
          }}
          over={over}
          onArt={onArt && !over}
        />
      )}

      <main
        ref={page}
        onScroll={(event) => setOver(event.currentTarget.scrollTop > 24)}
        className="relative h-full overflow-y-auto overflow-x-hidden"
      >
        <div key={searching ? "search" : where} className="page-in min-h-full">
          {searching ? (
            <SearchPage
              query={query.trim()}
              found={visible}
              owned={owned}
              onOpenItem={onOpenItem}
              {...shelf}
            />
          ) : place.kind === "discover" ? (
            <Discover owned={owned} onOpen={onOpenItem} onGo={go} />
          ) : place.kind === "browse" ? (
            <Browse title={place.title} ask={place.ask} owned={owned} onOpen={onOpenItem} />
          ) : place.kind === "store" ? (
            <StorePage
              item={place.item}
              installs={installs}
              ownId={place.item.store === "steam" ? ownId(place.item.id) : null}
              onOpenOwn={openGame}
              onDownloads={() => go({ kind: "downloads" })}
              onError={showError}
            />
          ) : place.kind === "downloads" ? (
            <DownloadsPage
              installs={installs}
              ownId={ownId}
              onOpenOwn={openGame}
              onDiscover={() => go({ kind: "discover" })}
              onGetSteam={getSteam}
            />
          ) : place.kind === "account" ? (
            <AccountPage
              account={account}
              games={games}
              onSignIn={() => void startSignIn()}
              onLeave={() => go({ kind: "home" })}
            />
          ) : place.kind === "clips" ? (
            <Plain>
              <ClipsPage onError={showError} />
            </Plain>
          ) : place.kind === "friends" ? (
            <Plain>
              <FriendsPage
                state={friends}
                signedIn={Boolean(account.status?.signedIn && account.status.profile)}
                onSignIn={() => go({ kind: "account" })}
                onError={showError}
              />
            </Plain>
          ) : place.kind === "streaming" ? (
            <Plain>
              <StreamingPage streaming={streaming} onError={showError} />
            </Plain>
          ) : place.kind === "settings" ? (
            <Plain>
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
            </Plain>
          ) : library.status === "loading" ? (
            <Plain>
              <p className="text-sm text-ink-2">Opening your library…</p>
            </Plain>
          ) : library.status === "failed" ? (
            <Plain>
              <LibraryFailed onRetry={() => void library.refresh()} />
            </Plain>
          ) : place.kind === "game" ? (
            current && (
              <GamePage
                game={current}
                sourceName={
                  library.launchers.find((one) => one.id === current.source)?.name ?? null
                }
                running={library.running[current.id]}
                starting={library.starting.has(current.id)}
                onLaunch={onLaunch}
                onForceQuit={setQuittingId}
                onFavorite={onFavorite}
                onEdit={() => setEditingId(current.id)}
                onOpenFolder={(id) => void library.openFolder(id)}
                onInstallAgain={installAgain}
                onError={showError}
                onColour={setColour}
              />
            )
          ) : games.length === 0 ? (
            <Welcome
              progress={library.progress}
              launchers={library.launchers}
              onChooseFolder={() => void chooseFolder()}
              onAddGame={() => setAdding(true)}
              onDiscover={() => go({ kind: "discover" })}
            />
          ) : place.kind === "library" ? (
            <Library
              games={games}
              visible={visible}
              view={view}
              onView={setView}
              sort={sort}
              onSort={setSort}
              launchers={library.launchers}
              onOpenLauncher={(launcher) => void library.openLauncher(launcher)}
              progress={library.progress}
              onFindGames={() => void library.findGames()}
              onStopFinding={() => void library.stopFinding()}
              onAddGame={() => setAdding(true)}
              {...shelf}
            />
          ) : (
            <Home
              games={games}
              running={library.running}
              starting={library.starting}
              onLaunch={onLaunch}
              onForceQuit={setQuittingId}
              onOpenGame={onOpenDetails}
              onOpenItem={onOpenItem}
              onDiscover={() => go({ kind: "discover" })}
              onColour={setColour}
            />
          )}
        </div>
      </main>

      {!alone && (
        <Dock
          place={place}
          onGo={go}
          downloading={active ? (active.total > 0 ? active.done / active.total : 0) : null}
          waiting={waiting}
          requests={friends.all?.askedMe.length ?? 0}
          streamingNeedsYou={Boolean(
            sunshine && (sunshine.problem || sunshine.waiting > 0 || sunshine.needsRestart),
          )}
        />
      )}

      <CallCard state={friends} />

      <div className="pointer-events-none fixed bottom-24 right-6 z-[60] flex flex-col items-end gap-2">
        {library.error && (
          <Toast message={library.error} tone="error" onDismiss={library.dismissError} />
        )}
        {library.notice && (
          <Toast message={library.notice} tone="info" onDismiss={library.dismissNotice} />
        )}
      </div>

      {adding && <AddGameDialog onClose={() => setAdding(false)} onSubmit={library.addGame} />}

      {editing && (
        <GameDetailsDialog
          key={editing.id}
          game={editing}
          isRunning={Boolean(library.running[editing.id])}
          canStream={Boolean(sunshine)}
          onClose={() => setEditingId(null)}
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

function Plain({ children }: { children: React.ReactNode }) {
  return <div className="px-9 pb-32 pt-28">{children}</div>;
}

function LibraryFailed({ onRetry }: { onRetry: () => void }) {
  return (
    <div className="max-w-md">
      <h1 className="title text-2xl text-ink-1">Your library didn't load</h1>
      <p className="mt-2 text-sm leading-relaxed text-ink-2">
        Your games and playtime are still saved. Try again, and restart Radium if it keeps
        happening.
      </p>
      <button type="button" onClick={onRetry} className={`${primaryButton} mt-5`}>
        Try again
      </button>
    </div>
  );
}
