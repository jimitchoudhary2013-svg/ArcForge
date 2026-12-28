import { useEffect, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import {
  formatElapsed,
  formatLastPlayed,
  formatPlaytime,
  initials,
  titleHue,
} from "../lib/format";
import type { GameView, RunningGame } from "../lib/types";
import { PlayIcon, StopIcon, WarningIcon } from "./Icons";

interface GameCardProps {
  game: GameView;
  running?: RunningGame;
  starting: boolean;
  onLaunch: (gameId: number) => void;
  onForceQuit: (gameId: number) => void;
  onOpenDetails: (game: GameView) => void;
}

export function GameCard({
  game,
  running,
  starting,
  onLaunch,
  onForceQuit,
  onOpenDetails,
}: GameCardProps) {
  const hue = titleHue(game.title);
  const isRunning = Boolean(running);

  return (
    <div
      className={`group relative flex flex-col overflow-hidden rounded-card border bg-surface-1 transition ${
        isRunning
          ? "border-accent shadow-[0_0_0_1px_var(--color-accent)]"
          : "border-line hover:border-ink-3"
      }`}
    >
      <button
        type="button"
        onClick={() => onOpenDetails(game)}
        aria-label={`Details for ${game.title}`}
        className="focusable relative block aspect-[3/4] w-full overflow-hidden"
      >
        {game.coverPath ? (
          <img
            src={convertFileSrc(game.coverPath)}
            alt=""
            className="h-full w-full object-cover transition duration-300 group-hover:scale-[1.03]"
          />
        ) : (
          <div
            className="flex h-full w-full items-center justify-center transition duration-300 group-hover:scale-[1.03]"
            style={{
              background: `linear-gradient(145deg, hsl(${hue} 46% 34%), hsl(${
                (hue + 48) % 360
              } 52% 17%))`,
            }}
          >
            <span className="text-4xl font-semibold tracking-wide text-white/85">
              {initials(game.title)}
            </span>
          </div>
        )}

        {!game.exeExists && (
          <span
            title="The executable for this game was not found"
            className="absolute left-2 top-2 flex items-center gap-1 rounded-md bg-black/70 px-1.5 py-1 text-[11px] font-medium text-danger"
          >
            <WarningIcon /> Missing
          </span>
        )}

        {isRunning && (
          <span className="absolute right-2 top-2 rounded-md bg-accent px-1.5 py-1 text-[11px] font-semibold text-on-accent">
            Running
          </span>
        )}
      </button>

      <div className="flex flex-1 flex-col gap-1 px-3 py-2.5">
        <h3 className="truncate text-sm font-semibold text-ink-1" title={game.title}>
          {game.title}
        </h3>
        <p className="text-xs text-ink-2">
          {isRunning && running ? (
            <RunningClock startedAt={running.startedAt} />
          ) : game.lastPlayedAt === null ? (
            "Never played"
          ) : (
            `${formatPlaytime(game.playtimeS)} · ${formatLastPlayed(game.lastPlayedAt)}`
          )}
        </p>
      </div>

      <div className="px-3 pb-3">
        {isRunning ? (
          <ForceQuitButton onClick={() => onForceQuit(game.id)} />
        ) : (
          <button
            type="button"
            onClick={() => onLaunch(game.id)}
            disabled={!game.exeExists || starting}
            title={
              game.exeExists
                ? undefined
                : "The game's file is missing. Click its cover to locate it."
            }
            className="focusable w-full rounded-lg bg-accent px-3 py-1.5 text-xs font-semibold text-on-accent transition hover:brightness-110 disabled:cursor-not-allowed disabled:bg-surface-3 disabled:text-ink-2"
          >
            <span className="inline-flex items-center gap-1.5">
              <PlayIcon /> {starting ? "Starting…" : "Play"}
            </span>
          </button>
        )}
      </div>
    </div>
  );
}

/**
 * Replaces Play under the pointer, so it ignores clicks for a moment: a double
 * click on Play must not go on to stop the game it just started.
 */
function ForceQuitButton({ onClick }: { onClick: () => void }) {
  const [armed, setArmed] = useState(false);

  useEffect(() => {
    const id = window.setTimeout(() => setArmed(true), 1500);
    return () => window.clearTimeout(id);
  }, []);

  return (
    <button
      type="button"
      aria-disabled={!armed}
      onClick={() => armed && onClick()}
      className={`focusable w-full rounded-lg border border-line px-3 py-1.5 text-xs font-semibold transition ${
        armed ? "text-danger hover:bg-surface-2" : "cursor-default text-ink-2"
      }`}
    >
      <span className="inline-flex items-center gap-1.5">
        <StopIcon /> Force quit
      </span>
    </button>
  );
}

/** Ticks once a second; only mounted while a game is actually running. */
function RunningClock({ startedAt }: { startedAt: number }) {
  const [now, setNow] = useState(() => Date.now() / 1000);

  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now() / 1000), 1000);
    return () => window.clearInterval(id);
  }, []);

  return (
    <span className="font-medium text-accent">
      {formatElapsed(now - startedAt)} elapsed
    </span>
  );
}
