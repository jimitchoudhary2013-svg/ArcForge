import type { Launcher, SearchProgress } from "../lib/types";
import { ghostButton, primaryButton } from "./Dialog";
import { FolderIcon, PlusIcon, SpinnerIcon } from "./Icons";
import { LauncherIcon } from "./Sidebar";

interface WelcomeProps {
  progress: SearchProgress;
  launchers: Launcher[];
  onChooseFolder: () => void;
  onAddGame: () => void;
}

/** An empty library: either still being filled, or in need of a hint. */
export function Welcome({ progress, launchers, onChooseFolder, onAddGame }: WelcomeProps) {
  const found = launchers.filter((launcher) => launcher.installed);

  return (
    <div className="flex min-h-[70%] max-w-xl flex-col justify-center">
      <h1 className="title text-balance text-4xl leading-[1.08] text-ink-1">
        {progress.running ? "Bringing your games together" : "No games found yet"}
      </h1>
      <p className="mt-3 max-w-prose text-[15px] leading-relaxed text-ink-2">
        {progress.running
          ? "GameDeck is reading what your launchers have installed. This takes a few seconds."
          : found.length > 0
            ? "Your launchers are here, but none of them has a game installed. Install one and it shows up by itself."
            : "GameDeck looks for games from Steam, Epic, GOG, Xbox, EA, Ubisoft, Battle.net, Riot, Rockstar, Amazon and itch. None of those launchers is on this PC."}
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
          <button type="button" onClick={onChooseFolder} className={primaryButton}>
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
