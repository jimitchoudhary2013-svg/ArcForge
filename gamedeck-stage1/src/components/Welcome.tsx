import type { Launcher, SearchProgress } from "../lib/types";
import { ghostButton, primaryButton } from "./Dialog";
import { CompassIcon, FolderIcon, PlusIcon, SpinnerIcon } from "./Icons";
import { LauncherIcon } from "./LauncherIcon";

interface WelcomeProps {
  progress: SearchProgress;
  launchers: Launcher[];
  onChooseFolder: () => void;
  onAddGame: () => void;
  onDiscover: () => void;
}

/** An empty library: either still being filled, or in need of a hint. */
export function Welcome({ progress, launchers, onChooseFolder, onAddGame, onDiscover }: WelcomeProps) {
  const found = launchers.filter((launcher) => launcher.installed);

  return (
    <div className="flex min-h-screen max-w-3xl flex-col justify-center px-9 pb-32 pt-24">
      <h1 className="shout text-balance text-[clamp(3rem,7.5vw,6.5rem)] text-ink-1">
        {progress.running ? "Finding your games" : "Let's get you some games"}
      </h1>
      <p className="mt-6 max-w-prose text-[15px] leading-relaxed text-ink-2">
        {progress.running
          ? "ARCFORGE is reading what your launchers have installed. This takes a few seconds."
          : found.length > 0
            ? "Your launchers are here, but none of them has a game installed. Install one and it shows up by itself."
            : "ARCFORGE looks for games from Steam, Epic, GOG, Xbox, EA, Ubisoft, Battle.net, Riot, Rockstar, Amazon and itch. None of those launchers is on this PC."}
      </p>

      {found.length > 0 && (
        <ul className="mt-6 flex flex-wrap gap-x-6 gap-y-3">
          {found.map((launcher) => (
            <li key={launcher.id} className="flex items-center gap-2 text-sm text-ink-1">
              <LauncherIcon launcher={launcher} /> {launcher.name}
            </li>
          ))}
        </ul>
      )}

      {progress.running ? (
        <p className="mt-8 flex items-center gap-2.5 text-sm text-ink-2" role="status">
          <SpinnerIcon className="text-accent" /> {progress.label}
        </p>
      ) : (
        <div className="mt-8 flex flex-wrap gap-2.5">
          <button type="button" onClick={onDiscover} className={primaryButton}>
            <CompassIcon /> See what's free right now
          </button>
          <button type="button" onClick={onChooseFolder} className={ghostButton}>
            <FolderIcon /> Choose a folder with games
          </button>
          <button type="button" onClick={onAddGame} className={ghostButton}>
            <PlusIcon /> Add a single game
          </button>
        </div>
      )}
    </div>
  );
}
