import { memo, useState } from "react";
import type { CSSProperties } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { css, mainColour, plainCover } from "../lib/colour";
import { formatPlayed, initials } from "../lib/format";
import { play } from "../lib/sound";
import type { GameView, RunningGame } from "../lib/types";
import { isAway, isFavorite, isFromLauncher } from "../lib/views";
import { HeartIcon, PlayIcon, SpinnerIcon, StopIcon, WarningIcon } from "./Icons";
import { RunningClock, useArmed } from "./playing";

interface GameCardProps {
  game: GameView;
  running?: RunningGame;
  starting: boolean;
  /** A picture is being dragged over it. */
  isDropTarget: boolean;
  onLaunch: (gameId: number) => void;
  onForceQuit: (gameId: number) => void;
  onOpenDetails: (game: GameView) => void;
  onFavorite: (game: GameView) => void;
}

export const GameCard = memo(function GameCard({
  game,
  running,
  starting,
  isDropTarget,
  onLaunch,
  onForceQuit,
  onOpenDetails,
  onFavorite,
}: GameCardProps) {
  const isPlaying = Boolean(running && !running.starting);
  const isStarting = starting || Boolean(running?.starting);
  const favorite = isFavorite(game);
  const glow = mainColour(game.coverPath);

  return (
    <article
      data-game-id={game.id}
      className="group"
      style={glow ? ({ "--glow": css(glow) } as CSSProperties) : undefined}
    >
      <div
        className={`lifts relative aspect-[2/3] overflow-hidden rounded-card ${
          isPlaying || isDropTarget
            ? "ring-2 ring-spark ring-offset-2 ring-offset-surface-0"
            : ""
        }`}
      >
        <button
          type="button"
          onClick={() => onOpenDetails(game)}
          aria-label={`Details for ${game.title}`}
          className="focusable-on-art block h-full w-full"
        >
          <Cover game={game} />
        </button>

        <button
          type="button"
          onClick={() => onFavorite(game)}
          aria-pressed={favorite}
          aria-label={`${game.title} is a favourite`}
          title={favorite ? "Remove from favourites" : "Add to favourites"}
          className={`${round} right-2 top-2 h-8 w-8 text-sm ${
            favorite ? "" : "opacity-0 focus-visible:opacity-100 group-hover:opacity-100"
          }`}
        >
          <HeartIcon filled={favorite} />
        </button>

        {isPlaying ? (
          <StopButton title={game.title} onClick={() => onForceQuit(game.id)} />
        ) : game.ready ? (
          <button
            type="button"
            onClick={() => {
              play("play");
              onLaunch(game.id);
            }}
            disabled={isStarting}
            aria-label={`Play ${game.title}`}
            title="Play"
            className={`${round} bottom-2.5 right-2.5 h-11 w-11 text-lg group-hover:bg-accent group-hover:text-on-accent focus-visible:bg-accent focus-visible:text-on-accent`}
          >
            {isStarting ? <SpinnerIcon /> : <PlayIcon />}
          </button>
        ) : (
          !isAway(game) && (
            <span className="absolute bottom-2.5 left-2.5 flex items-center gap-1.5 rounded-md bg-black/75 px-2 py-1 text-xs font-medium text-white">
              <WarningIcon className="text-[#ffb347]" /> File missing
            </span>
          )
        )}
      </div>

      <h3 className="mt-3 truncate text-[15px] font-semibold text-ink-1" title={game.title}>
        {game.title}
      </h3>
      <p className="mt-0.5 truncate text-xs text-ink-2">
        {isPlaying && running ? (
          <span className="font-semibold text-spark">
            Playing for <RunningClock startedAt={running.startedAt} />
          </span>
        ) : isStarting ? (
          `Starting${game.startsWith && !game.startDirectly ? ` in ${game.startsWith}` : ""}…`
        ) : (
          formatPlayed(game.playtimeS, game.lastPlayedAt) ?? "Still sealed"
        )}
      </p>
    </article>
  );
});

/** Dark glass, so it reads on any picture. */
const round =
  "focusable-on-art absolute flex items-center justify-center rounded-full bg-black/60 text-white backdrop-blur-sm disabled:cursor-progress";

function StopButton({ title, onClick }: { title: string; onClick: () => void }) {
  const armed = useArmed();
  return (
    <button
      type="button"
      aria-disabled={!armed}
      onClick={() => armed && onClick()}
      aria-label={`Force quit ${title}`}
      title="Force quit"
      className={`${round} bottom-2.5 right-2.5 h-11 w-11 text-lg ${
        armed ? "hover:bg-danger" : "cursor-default opacity-60"
      }`}
    >
      <StopIcon />
    </button>
  );
}

export function Cover({ game }: { game: GameView }) {
  // A copy that disappeared from disk falls back to the plain cover.
  const [broken, setBroken] = useState<string | null>(null);
  const faded = isFromLauncher(game) && !game.ready ? "opacity-45 saturate-50" : "";

  if (game.coverPath && game.coverPath !== broken) {
    const colour = mainColour(game.coverPath);
    return (
      <span
        className="block h-full w-full"
        style={{ background: colour ? css(colour) : "var(--color-surface-3)" }}
      >
        <img
          src={convertFileSrc(game.coverPath)}
          alt=""
          loading="lazy"
          decoding="async"
          onError={() => setBroken(game.coverPath)}
          className={`h-full w-full object-cover ${faded}`}
        />
      </span>
    );
  }
  return (
    <span
      className={`flex h-full w-full items-center justify-center ${faded}`}
      style={{ background: plainCover(game.title) }}
    >
      {game.iconPath ? (
        <img
          src={convertFileSrc(game.iconPath)}
          alt=""
          loading="lazy"
          className="w-[46%] drop-shadow-xl"
        />
      ) : (
        <span aria-hidden="true" className="title text-4xl text-white/85">
          {initials(game.title)}
        </span>
      )}
    </span>
  );
}
