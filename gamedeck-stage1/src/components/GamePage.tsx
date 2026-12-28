import { useEffect } from "react";
import type { ReactNode } from "react";
import { api } from "../lib/api";
import { useSteamPage } from "../hooks/useStore";
import { css, mainColour, mix } from "../lib/colour";
import type { Colour } from "../lib/colour";
import { formatLastPlayed, formatPlaytime, formatSize } from "../lib/format";
import { errorMessage } from "../lib/types";
import type { GameView, RunningGame } from "../lib/types";
import { isAway, isFavorite, ownTags } from "../lib/views";
import { ghostButton } from "./Dialog";
import { Cover } from "./GameCard";
import { Backdrop, PlayButton, glassButton, titleSize } from "./Home";
import {
  CheckIcon,
  FolderIcon,
  HeartIcon,
  OpenIcon,
  SlidersIcon,
  TrashIcon,
  WarningIcon,
} from "./Icons";
import { Arc } from "./Shell";
import { Details } from "./StorePage";
import { RunningClock } from "./playing";

const NIGHT: Colour = [11, 6, 22];

interface GamePageProps {
  game: GameView;
  sourceName: string | null;
  running?: RunningGame;
  starting: boolean;
  onLaunch: (gameId: number) => void;
  onForceQuit: (gameId: number) => void;
  onFavorite: (game: GameView) => void;
  onEdit: () => void;
  onOpenFolder: (gameId: number) => void;
  onInstallAgain: (game: GameView) => void;
  onError: (message: string) => void;
  onColour: (colour: Colour | null) => void;
}

/** A game that is in the library. */
export function GamePage({
  game,
  sourceName,
  running,
  starting,
  onLaunch,
  onForceQuit,
  onFavorite,
  onEdit,
  onOpenFolder,
  onInstallAgain,
  onError,
  onColour,
}: GamePageProps) {
  const isPlaying = Boolean(running && !running.starting);
  const isStarting = starting || Boolean(running?.starting);
  const away = isAway(game);
  const favorite = isFavorite(game);
  const tags = ownTags(game);
  const steam = game.source === "steam" ? game.sourceAppId : null;
  const { page } = useSteamPage(steam);

  const colour = mainColour(game.heroPath) ?? mainColour(game.coverPath);
  const key = colour?.join();
  useEffect(() => {
    onColour(colour);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, onColour]);

  const ask = (action: "store" | "check" | "uninstall") => () =>
    void api.steamAction(game.id, action).catch((err) => onError(errorMessage(err)));

  return (
    <div className="pb-32">
      <section
        className="arc-cut relative isolate flex min-h-[clamp(29rem,72vh,42rem)] items-end overflow-hidden"
        style={{ background: colour ? css(mix(NIGHT, colour, 0.25)) : css(NIGHT) }}
      >
        <Backdrop game={game} />
        <Arc />
        <div className="relative flex w-full items-end gap-9 px-9 pb-[clamp(5rem,9vw,7.5rem)] pt-28 text-white">
          <div className="page-in hidden aspect-[2/3] w-48 shrink-0 overflow-hidden rounded-2xl shadow-2xl md:block">
            <Cover game={game} />
          </div>
          <div className="page-in min-w-0 flex-1">
            <h1 className="shout text-balance" style={{ fontSize: titleSize(game.title) }}>
              {game.title}
            </h1>
            {isPlaying && running && (
              <p className="mt-4 font-semibold text-[#7df6ff]">
                Playing for <RunningClock startedAt={running.startedAt} />
              </p>
            )}
            {isStarting && !isPlaying && (
              <p className="mt-4 text-white/85">
                Starting
                {game.startsWith && !game.startDirectly ? ` in ${game.startsWith}` : ""}…
              </p>
            )}
            <div className="mt-6 flex flex-wrap items-center gap-3">
              {away ? (
                <button
                  type="button"
                  onClick={() => onInstallAgain(game)}
                  className="charged focusable-on-art inline-flex items-center gap-3 rounded-2xl px-8 py-4 text-[16px] font-bold"
                >
                  Install it again
                </button>
              ) : (
                <PlayButton
                  game={game}
                  isPlaying={isPlaying}
                  isStarting={isStarting}
                  onLaunch={onLaunch}
                  onForceQuit={onForceQuit}
                />
              )}
              <button
                type="button"
                onClick={() => onFavorite(game)}
                aria-pressed={favorite}
                aria-label="Favourite"
                title={favorite ? "Remove from favourites" : "Add to favourites"}
                className={`${glassButton} px-4! text-lg ${favorite ? "text-[#ff6acb]!" : ""}`}
              >
                <HeartIcon filled={favorite} />
              </button>
              <button type="button" onClick={onEdit} className={glassButton}>
                <SlidersIcon /> Edit
              </button>
            </div>
          </div>
        </div>
      </section>

      <div className="px-9">
        {!game.ready && !away && (
          <p className="mb-8 flex max-w-prose items-start gap-3 text-sm leading-relaxed text-ink-1">
            <WarningIcon className="mt-0.5 shrink-0 text-warn" />
            <span>
              This game's file is missing. It may have been moved or uninstalled, or its drive isn't
              connected.{" "}
              <button
                type="button"
                onClick={onEdit}
                className="focusable rounded font-semibold text-accent underline underline-offset-2"
              >
                Find the file
              </button>
            </span>
          </p>
        )}

        <dl className="flex flex-wrap gap-x-14 gap-y-6">
          <Stat name="Played" value={game.playtimeS > 0 ? formatPlaytime(game.playtimeS) : "Not yet"} />
          {game.lastPlayedAt !== null && (
            <Stat name="Last time" value={formatLastPlayed(game.lastPlayedAt)} />
          )}
          {game.sessionCount > 0 && <Stat name="Sessions" value={String(game.sessionCount)} />}
          {game.installSize !== null && <Stat name="On disk" value={formatSize(game.installSize)} />}
          {sourceName && <Stat name="From" value={sourceName} />}
        </dl>

        {tags.length > 0 && (
          <ul className="mt-7 flex flex-wrap gap-2">
            {tags.map((tag) => (
              <li key={tag} className="rounded-full bg-surface-2 px-3.5 py-1.5 text-sm text-ink-1">
                {tag}
              </li>
            ))}
          </ul>
        )}

        <div className="mt-8 flex flex-wrap gap-2.5">
          {game.installPath && (
            <button type="button" onClick={() => onOpenFolder(game.id)} className={ghostButton}>
              <FolderIcon /> Open its folder
            </button>
          )}
          {steam && !away && (
            <>
              <button type="button" onClick={ask("store")} className={ghostButton}>
                <OpenIcon /> Steam page
              </button>
              <button type="button" onClick={ask("check")} className={ghostButton}>
                <CheckIcon /> Check its files in Steam
              </button>
              <button
                type="button"
                onClick={ask("uninstall")}
                disabled={isPlaying}
                title="Steam asks you before it removes anything"
                className={ghostButton}
              >
                <TrashIcon /> Uninstall in Steam
              </button>
            </>
          )}
        </div>

        {page && (
          <>
            {page.about && (
              <p className="mb-8 mt-12 max-w-[62ch] text-lg leading-relaxed text-ink-1">{page.about}</p>
            )}
            <Details page={page} />
          </>
        )}
      </div>
    </div>
  );
}

function Stat({ name, value }: { name: string; value: ReactNode }) {
  return (
    <div>
      <dd className="title text-[1.7rem] leading-tight text-ink-1">{value}</dd>
      <dt className="mt-0.5 text-sm text-ink-2">{name}</dt>
    </div>
  );
}
