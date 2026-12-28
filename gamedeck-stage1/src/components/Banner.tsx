import { convertFileSrc } from "@tauri-apps/api/core";
import { css, mainColour, mix, plainCover, tint } from "../lib/colour";
import type { Colour } from "../lib/colour";
import { formatPlayed } from "../lib/format";
import type { GameView, RunningGame } from "../lib/types";
import { isFavorite } from "../lib/views";
import { HeartIcon, PlayIcon, SlidersIcon, SpinnerIcon, StopIcon } from "./Icons";
import { RunningClock, useArmed } from "./playing";

interface BannerProps {
  game: GameView;
  running?: RunningGame;
  starting: boolean;
  onLaunch: (gameId: number) => void;
  onForceQuit: (gameId: number) => void;
  onOpenDetails: (game: GameView) => void;
  onFavorite: (game: GameView) => void;
}

const NIGHT: Colour = [12, 14, 20];

/**
 * Picks up where the user left off, in the game's own artwork and colour. Dark
 * in both themes, because artwork is made to glow.
 */
export function Banner({
  game,
  running,
  starting,
  onLaunch,
  onForceQuit,
  onOpenDetails,
  onFavorite,
}: BannerProps) {
  const colour = mainColour(game.heroPath) ?? mainColour(game.coverPath);
  const favorite = isFavorite(game);
  const played = formatPlayed(game.playtimeS, game.lastPlayedAt);
  const isStarting = starting || running?.starting;

  return (
    <section
      aria-label={running ? "Playing now" : "Continue playing"}
      className="relative isolate mb-8 flex h-[clamp(15rem,36vh,21rem)] items-end overflow-hidden rounded-2xl"
      style={{ background: colour ? css(mix(NIGHT, colour, 0.28)) : plainCover(game.title) }}
    >
      {game.heroPath ? (
        <img
          key={game.heroPath}
          src={convertFileSrc(game.heroPath)}
          alt=""
          className="absolute inset-0 -z-10 h-full w-full object-cover object-[center_22%]"
        />
      ) : game.coverPath ? (
        <>
          <img
            src={convertFileSrc(game.coverPath)}
            alt=""
            className="absolute inset-0 -z-10 h-full w-full scale-125 object-cover opacity-50 blur-2xl"
          />
          <img
            src={convertFileSrc(game.coverPath)}
            alt=""
            className="absolute right-10 top-6 -z-10 hidden aspect-[2/3] h-[calc(100%-3rem)] rounded-lg object-cover shadow-2xl md:block"
          />
        </>
      ) : null}
      <div className="absolute inset-0 -z-10 bg-[linear-gradient(80deg,rgb(8_10_15/0.88)_8%,rgb(8_10_15/0.55)_42%,transparent_72%)]" />

      <div className="max-w-[min(38rem,72%)] p-8 text-white">
        <h1 className="title text-balance text-[clamp(1.75rem,3.4vw,2.9rem)] leading-[1.04]">
          {game.title}
        </h1>
        <p className="mt-2.5 text-[15px] text-white/80">
          {running && !running.starting ? (
            <>
              Playing for <RunningClock startedAt={running.startedAt} />
            </>
          ) : isStarting ? (
            game.startsWith && !game.startDirectly ? `Starting in ${game.startsWith}…` : "Starting…"
          ) : (
            played
          )}
        </p>
        <div className="mt-5 flex flex-wrap items-center gap-2.5">
          {running && !running.starting ? (
            <StopButton onClick={() => onForceQuit(game.id)} />
          ) : (
            <button
              type="button"
              onClick={() => onLaunch(game.id)}
              disabled={isStarting}
              style={colour ? tint(colour) : { background: "#fff", color: "#0a0d14" }}
              className="focusable-on-art inline-flex items-center gap-2.5 rounded-xl px-6 py-3 text-[15px] font-semibold hover:brightness-110 disabled:opacity-70"
            >
              {isStarting ? <SpinnerIcon /> : <PlayIcon />} Play
            </button>
          )}
          <button type="button" onClick={() => onOpenDetails(game)} className={glass}>
            <SlidersIcon /> Details
          </button>
          <button
            type="button"
            onClick={() => onFavorite(game)}
            aria-pressed={favorite}
            aria-label="Favourite"
            title={favorite ? "Remove from favourites" : "Add to favourites"}
            className={`${glass} px-3.5`}
          >
            <HeartIcon filled={favorite} />
          </button>
        </div>
      </div>
    </section>
  );
}

const glass =
  "focusable-on-art inline-flex items-center gap-2 rounded-xl bg-white/15 px-4 py-3 text-[15px] font-medium text-white backdrop-blur-md hover:bg-white/25";

function StopButton({ onClick }: { onClick: () => void }) {
  const armed = useArmed();
  return (
    <button
      type="button"
      aria-disabled={!armed}
      onClick={() => armed && onClick()}
      className={`${glass} ${armed ? "" : "cursor-default opacity-60"}`}
    >
      <StopIcon /> Force quit
    </button>
  );
}
