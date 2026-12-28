import type { GameView, RunningGame } from "../lib/types";
import { GameCard } from "./GameCard";

interface GameGridProps {
  games: GameView[];
  running: Record<number, RunningGame>;
  starting: ReadonlySet<number>;
  onLaunch: (gameId: number) => void;
  onForceQuit: (gameId: number) => void;
  onOpenDetails: (game: GameView) => void;
}

export function GameGrid({
  games,
  running,
  starting,
  onLaunch,
  onForceQuit,
  onOpenDetails,
}: GameGridProps) {
  return (
    <div className="grid grid-cols-[repeat(auto-fill,minmax(160px,1fr))] gap-4">
      {games.map((game) => (
        <GameCard
          key={game.id}
          game={game}
          running={running[game.id]}
          starting={starting.has(game.id)}
          onLaunch={onLaunch}
          onForceQuit={onForceQuit}
          onOpenDetails={onOpenDetails}
        />
      ))}
    </div>
  );
}
