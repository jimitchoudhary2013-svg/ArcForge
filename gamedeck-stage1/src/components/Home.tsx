import { useEffect, useMemo, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { useShelf } from "../hooks/useStore";
import { css, mainColour, mix, plainCover } from "../lib/colour";
import type { Colour } from "../lib/colour";
import { formatPlayed } from "../lib/format";
import { play } from "../lib/sound";
import { hasStarted, until } from "../lib/store";
import type { GameView, RunningGame, StoreItem } from "../lib/types";
import { bannerGame, isAway, missed, neverPlayed } from "../lib/views";
import { Cover } from "./GameCard";
import { PlayIcon, SpinnerIcon, StopIcon } from "./Icons";
import { Arc } from "./Shell";
import { Row, StoreArt, StoreRow } from "./StoreTile";
import { RunningClock, useArmed } from "./playing";

const NIGHT: Colour = [11, 6, 22];

interface HomeProps {
  games: GameView[];
  running: Record<number, RunningGame>;
  starting: ReadonlySet<number>;
  onLaunch: (gameId: number) => void;
  onForceQuit: (gameId: number) => void;
  onOpenGame: (game: GameView) => void;
  onOpenItem: (item: StoreItem) => void;
  onDiscover: () => void;
  onColour: (colour: Colour | null) => void;
}

export function Home({
  games,
  running,
  starting,
  onLaunch,
  onForceQuit,
  onOpenGame,
  onOpenItem,
  onDiscover,
  onColour,
}: HomeProps) {
  const main = bannerGame(games, running);
  const recent = useMemo(
    () =>
      games
        .filter((game) => !game.hidden && !isAway(game) && game.lastPlayedAt !== null)
        .sort((a, b) => (b.lastPlayedAt ?? 0) - (a.lastPlayedAt ?? 0))
        .slice(0, 6),
    [games],
  );
  const fresh = useMemo(() => neverPlayed(games).slice(0, 14), [games]);
  const old = useMemo(() => missed(games).slice(0, 14), [games]);

  // Pointing at a cover brings its artwork up behind everything.
  const [pointedId, setPointedId] = useState<number | null>(null);
  const shown =
    recent.find((game) => game.id === pointedId) ?? main ?? fresh[0] ?? old[0] ?? games[0];
  const colour = mainColour(shown?.heroPath ?? null) ?? mainColour(shown?.coverPath ?? null);
  const key = colour?.join();
  useEffect(() => {
    onColour(colour);
    // The colour is a new list every time; its text says whether it changed.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, onColour]);

  const trending = useShelf({ kind: "trending" });
  const epic = useShelf({ kind: "epicFree" });
  const owned = useMemo(() => steamIds(games), [games]);

  const now = epic.items.filter((item) => hasStarted(item));
  const next = epic.items.filter((item) => !hasStarted(item));

  return (
    <div className="pb-32">
      {shown && (
        <Hero
          game={shown}
          colour={colour}
          running={running[shown.id]}
          starting={starting.has(shown.id)}
          onLaunch={onLaunch}
          onForceQuit={onForceQuit}
          onOpen={onOpenGame}
        >
          {recent.length > 1 && (
            <div className="hidden items-end gap-3 lg:flex" onMouseLeave={() => setPointedId(null)}>
              {recent.slice(0, 5).map((game, at) => (
                <button
                  key={game.id}
                  type="button"
                  onMouseEnter={() => setPointedId(game.id)}
                  onFocus={() => setPointedId(game.id)}
                  onClick={() => onOpenGame(game)}
                  aria-label={`Details for ${game.title}`}
                  title={game.title}
                  style={{ width: `${8.6 - at * 0.95}rem` }}
                  className={`lifts focusable-on-art aspect-[2/3] shrink-0 overflow-hidden rounded-xl shadow-2xl ${
                    game.id === shown.id ? "ring-2 ring-white/90" : ""
                  }`}
                >
                  <Cover game={game} />
                </button>
              ))}
            </div>
          )}
        </Hero>
      )}

      {(now.length > 0 || next.length > 0) && (
        <section className="mt-8 grid gap-x-7 gap-y-8 px-9 lg:grid-cols-[1.75fr_1fr]">
          {[...now, ...next].slice(0, 2).map((item, at) => (
            <Giveaway key={item.id} item={item} big={at === 0} onOpen={onOpenItem} />
          ))}
        </section>
      )}

      <StoreRow
        title="Trending on Steam"
        note="Top sellers, straight from the store."
        list={trending}
        ranked
        ownedIds={owned}
        onOpen={onOpenItem}
        action={
          <button
            type="button"
            onClick={onDiscover}
            className="focusable rounded-lg px-2 py-1 text-sm font-semibold text-accent hover:underline"
          >
            See more
          </button>
        }
      />

      {fresh.length > 0 && (
        <CoverRow
          title="Still sealed"
          note="Installed and never played. Tonight?"
          games={fresh}
          onOpen={onOpenGame}
        />
      )}
      {old.length > 0 && (
        <CoverRow
          title="Been a minute"
          note="You put real hours into these. They miss you."
          games={old}
          onOpen={onOpenGame}
        />
      )}
    </div>
  );
}

export function steamIds(games: GameView[]): Set<string> {
  return new Set(
    games
      .filter((game) => game.source === "steam" && game.sourceAppId && !isAway(game))
      .map((game) => game.sourceAppId as string),
  );
}

interface HeroProps {
  game: GameView;
  colour: Colour | null;
  running?: RunningGame;
  starting: boolean;
  onLaunch: (gameId: number) => void;
  onForceQuit: (gameId: number) => void;
  onOpen: (game: GameView) => void;
  children?: React.ReactNode;
}

function Hero({ game, colour, running, starting, onLaunch, onForceQuit, onOpen, children }: HeroProps) {
  const isPlaying = Boolean(running && !running.starting);
  const isStarting = starting || Boolean(running?.starting);
  const played = formatPlayed(game.playtimeS, game.lastPlayedAt);
  return (
    <section
      aria-label={isPlaying ? "Playing now" : "Jump back in"}
      className="arc-cut relative isolate flex h-[clamp(30rem,78vh,46rem)] items-end overflow-hidden"
      style={{ background: colour ? css(mix(NIGHT, colour, 0.25)) : css(NIGHT) }}
    >
      <Backdrop game={game} />
      <Arc />
      <div className="relative flex w-full items-end gap-8 px-9 pb-[clamp(5.5rem,10vw,8.5rem)] text-white">
        <div key={game.id} className="page-in min-w-0 flex-1">
          <h1
            className="shout line-clamp-3 max-w-[15ch] text-balance [text-shadow:0_4px_40px_rgb(0_0_0/0.45)]"
            style={{ fontSize: titleSize(game.title) }}
          >
            {game.title}
          </h1>
          <p className="mt-4 text-base text-white/85">
            {isPlaying && running ? (
              <span className="font-semibold text-[#7df6ff]">
                Playing for <RunningClock startedAt={running.startedAt} />
              </span>
            ) : isStarting ? (
              `Starting${game.startsWith && !game.startDirectly ? ` in ${game.startsWith}` : ""}…`
            ) : (
              (played ?? "Never played. Fix that?")
            )}
          </p>
          <div className="mt-6 flex items-center gap-3">
            <PlayButton
              game={game}
              isPlaying={isPlaying}
              isStarting={isStarting}
              onLaunch={onLaunch}
              onForceQuit={onForceQuit}
            />
            <button type="button" onClick={() => onOpen(game)} className={glassButton}>
              Game page
            </button>
          </div>
        </div>
        {children}
      </div>
    </section>
  );
}

/** Long names have to fit as well. */
export function titleSize(title: string): string {
  const longest = Math.max(...title.split(/\s+/).map((word) => word.length));
  if (title.length > 34 || longest > 13) return "clamp(2.2rem, 4.2vw, 3.9rem)";
  if (title.length > 18 || longest > 10) return "clamp(2.6rem, 5.4vw, 5rem)";
  return "clamp(3rem, 7.2vw, 6.8rem)";
}

export const glassButton =
  "glass focusable-on-art inline-flex items-center gap-2 rounded-2xl px-6 py-4 text-[15px] font-semibold disabled:opacity-60";

export function PlayButton({
  game,
  isPlaying,
  isStarting,
  onLaunch,
  onForceQuit,
}: {
  game: GameView;
  isPlaying: boolean;
  isStarting: boolean;
  onLaunch: (gameId: number) => void;
  onForceQuit: (gameId: number) => void;
}) {
  if (isPlaying) return <StopButton onClick={() => onForceQuit(game.id)} />;
  return (
    <button
      type="button"
      disabled={isStarting || !game.ready}
      onClick={() => {
        play("play");
        onLaunch(game.id);
      }}
      className="charged focusable-on-art inline-flex items-center gap-3 rounded-2xl px-9 py-4 text-[17px] font-bold disabled:opacity-60"
    >
      {isStarting ? <SpinnerIcon /> : <PlayIcon />} {isStarting ? "Starting" : "Play now"}
    </button>
  );
}

function StopButton({ onClick }: { onClick: () => void }) {
  const armed = useArmed();
  return (
    <button
      type="button"
      aria-disabled={!armed}
      onClick={() => armed && onClick()}
      className={`${glassButton} ${armed ? "" : "cursor-default opacity-60"}`}
    >
      <StopIcon /> Force quit
    </button>
  );
}

/** The game's own artwork, edge to edge, dark enough on the left to read on. */
export function Backdrop({ game }: { game: GameView }) {
  return (
    <div key={game.id} className="hero-in absolute inset-0 -z-10">
      {game.heroPath ? (
        <img
          src={convertFileSrc(game.heroPath)}
          alt=""
          className="h-full w-full object-cover object-[center_22%]"
        />
      ) : game.coverPath ? (
        <img
          src={convertFileSrc(game.coverPath)}
          alt=""
          className="h-full w-full scale-125 object-cover opacity-70 blur-2xl"
        />
      ) : (
        <div className="h-full w-full" style={{ background: plainCover(game.title) }} />
      )}
      <Scrim />
    </div>
  );
}

export function Scrim() {
  return (
    <>
      <div className="absolute inset-0 bg-[linear-gradient(78deg,rgb(11_6_22/0.9)_4%,rgb(11_6_22/0.55)_36%,transparent_68%)]" />
      <div className="absolute inset-x-0 bottom-0 h-2/5 bg-gradient-to-t from-[rgb(11_6_22/0.8)] to-transparent" />
      <div className="absolute inset-x-0 top-0 h-28 bg-gradient-to-b from-[rgb(11_6_22/0.6)] to-transparent" />
    </>
  );
}

function CoverRow({
  title,
  note,
  games,
  onOpen,
}: {
  title: string;
  note: string;
  games: GameView[];
  onOpen: (game: GameView) => void;
}) {
  return (
    <Row title={title} note={note} className="mt-11">
      {games.map((game) => {
        const colour = mainColour(game.coverPath);
        return (
          <button
            key={game.id}
            type="button"
            onClick={() => onOpen(game)}
            aria-label={`Details for ${game.title}`}
            className="focusable group w-[9.5rem] rounded-card text-left"
            style={colour ? ({ "--glow": css(colour) } as React.CSSProperties) : undefined}
          >
            <span className="lifts block aspect-[2/3] overflow-hidden rounded-card">
              <Cover game={game} />
            </span>
            <span className="mt-2.5 block truncate text-sm font-semibold text-ink-1">{game.title}</span>
          </button>
        );
      })}
    </Row>
  );
}

function Giveaway({
  item,
  big,
  onOpen,
}: {
  item: StoreItem;
  big: boolean;
  onOpen: (item: StoreItem) => void;
}) {
  const live = hasStarted(item);
  return (
    <button
      type="button"
      onClick={() => onOpen(item)}
      aria-label={`Look at ${item.title}`}
      className={`focusable group rounded-[1.4rem] text-left ${big ? "" : "lg:mt-16"}`}
    >
      <span className="lifts relative block overflow-hidden rounded-[1.4rem]">
        <StoreArt item={item} className={big ? "aspect-[2.2/1]" : "aspect-[16/9]"} />
        <span className="absolute inset-0 bg-gradient-to-t from-[rgb(11_6_22/0.92)] via-[rgb(11_6_22/0.25)] to-transparent" />
        <span className="absolute inset-x-0 bottom-0 block p-6 text-white">
          <span className={`title block ${big ? "text-[2rem] leading-none" : "text-xl leading-tight"}`}>
            {live ? "Free right now" : "Next drop"}
          </span>
          <span className="mt-2 block text-[15px] text-white/90">
            {item.title}
            {live
              ? until(item.endsAt) && `. ${until(item.endsAt)} left to claim it on Epic.`
              : until(item.startsAt) && `. Free on Epic in ${until(item.startsAt)}.`}
          </span>
        </span>
        {live && <span className="current absolute inset-x-0 bottom-0 h-1" />}
      </span>
    </button>
  );
}
