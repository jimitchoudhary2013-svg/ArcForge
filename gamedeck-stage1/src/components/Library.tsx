import type { ReactNode } from "react";
import { play } from "../lib/sound";
import type { GameView, Launcher, RunningGame, SearchProgress } from "../lib/types";
import { isInView } from "../lib/views";
import type { SortKey, View } from "../lib/views";
import { ghostButton, primaryButton } from "./Dialog";
import { GameGrid } from "./GameGrid";
import { CloseIcon, HeartIcon, OpenIcon, PlusIcon, RefreshIcon, SpinnerIcon } from "./Icons";
import { LauncherIcon } from "./LauncherIcon";

interface LibraryProps {
  games: GameView[];
  visible: GameView[];
  view: View;
  onView: (view: View) => void;
  sort: SortKey;
  onSort: (sort: SortKey) => void;
  launchers: Launcher[];
  onOpenLauncher: (launcher: Launcher) => void;
  progress: SearchProgress;
  onFindGames: () => void;
  onStopFinding: () => void;
  onAddGame: () => void;
  running: Record<number, RunningGame>;
  starting: ReadonlySet<number>;
  dropTargetId: number | null;
  onLaunch: (gameId: number) => void;
  onForceQuit: (gameId: number) => void;
  onOpenDetails: (game: GameView) => void;
  onFavorite: (game: GameView) => void;
}

export function Library(props: LibraryProps) {
  const { games, visible, view, onView, sort, onSort, launchers, progress } = props;
  const count = (one: View) => games.filter((game) => isInView(game, one)).length;
  const openable =
    view.kind === "launcher"
      ? launchers.find((launcher) => launcher.id === view.id && launcher.installed)
      : undefined;

  const filters: { view: View; label: string; icon?: ReactNode; always?: boolean }[] = [
    { view: { kind: "library" }, label: "All games", always: true },
    { view: { kind: "favorites" }, label: "Favourites", icon: <HeartIcon />, always: true },
    { view: { kind: "recent" }, label: "Recently played", always: true },
    ...launchers.map((launcher) => ({
      view: { kind: "launcher" as const, id: launcher.id },
      label: launcher.name,
      icon: <LauncherIcon launcher={launcher} />,
      always: launcher.installed,
    })),
    { view: { kind: "own" }, label: "Added by you" },
    { view: { kind: "away" }, label: "Not installed" },
    { view: { kind: "hidden" }, label: "Hidden" },
  ];
  const same = (one: View) =>
    one.kind === view.kind && (one.kind !== "launcher" || view.kind !== "launcher" || one.id === view.id);

  return (
    <div className="px-9 pb-32 pt-28">
      <div className="flex flex-wrap items-end gap-x-6 gap-y-4">
        <h1 className="shout mr-auto text-[clamp(2.8rem,7vw,6rem)] text-ink-1">Your Library</h1>
        <div className="mb-1.5 flex min-w-0 items-center gap-2">
          {progress.running ? (
            <div className="flex min-w-0 items-center gap-2 text-sm text-ink-2" role="status">
              <SpinnerIcon className="shrink-0 text-accent" />
              <span className="truncate">{progress.label}</span>
              <button
                type="button"
                onClick={props.onStopFinding}
                aria-label="Stop looking for games"
                title="Stop"
                className="focusable shrink-0 rounded-md p-1.5 hover:bg-surface-2 hover:text-ink-1"
              >
                <CloseIcon />
              </button>
            </div>
          ) : (
            <button type="button" onClick={props.onFindGames} className={ghostButton}>
              <RefreshIcon /> Find games
            </button>
          )}
          <button type="button" onClick={props.onAddGame} className={`${primaryButton} shrink-0`}>
            <PlusIcon /> Add a game
          </button>
        </div>
      </div>

      <div role="group" aria-label="Show" className="mt-7 flex flex-wrap gap-2">
        {filters.map((filter) => {
          const active = same(filter.view);
          const number = count(filter.view);
          if (!filter.always && number === 0 && !active) return null;
          return (
            <button
              key={filter.label}
              type="button"
              aria-pressed={active}
              onClick={() => {
                play("tap");
                onView(filter.view);
              }}
              className={`focusable inline-flex items-center gap-2 rounded-full px-4 py-2 text-sm font-medium transition-colors ${
                active
                  ? "bg-ink-1 text-surface-0"
                  : "bg-surface-2/80 text-ink-1 hover:bg-surface-3"
              }`}
            >
              {filter.icon}
              {filter.label}
              <span className={`text-xs tabular-nums ${active ? "opacity-70" : "text-ink-3"}`}>
                {number}
              </span>
            </button>
          );
        })}
      </div>

      <div className="mb-5 mt-6 flex min-h-9 items-center justify-end gap-3">
        {openable && (
          <button
            type="button"
            onClick={() => props.onOpenLauncher(openable)}
            className={`${ghostButton} mr-auto`}
          >
            <OpenIcon /> Open {openable.name}
          </button>
        )}
        {view.kind !== "recent" && visible.length > 1 && (
          <label className="flex items-center gap-2 text-sm text-ink-2">
            Sort by
            <select
              value={sort}
              onChange={(event) => onSort(event.target.value as SortKey)}
              className="focusable select rounded-full bg-surface-2 px-3.5 py-1.5 text-sm text-ink-1"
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
        <p className="max-w-prose text-[15px] leading-relaxed text-ink-2">{nothing(view)}</p>
      ) : (
        <GameGrid
          games={visible}
          list={`${view.kind === "launcher" ? view.id : view.kind} ${sort}`}
          running={props.running}
          starting={props.starting}
          dropTargetId={props.dropTargetId}
          onLaunch={props.onLaunch}
          onForceQuit={props.onForceQuit}
          onOpenDetails={props.onOpenDetails}
          onFavorite={props.onFavorite}
        />
      )}
    </div>
  );
}

function nothing(view: View): string {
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
