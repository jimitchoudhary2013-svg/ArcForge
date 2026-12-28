import { useEffect, useRef, useState } from "react";
import type { KeyboardEvent } from "react";
import type { GameView, RunningGame } from "../lib/types";
import { GameCard } from "./GameCard";

interface GameGridProps {
  games: GameView[];
  /** Changes when the user asks for a different list, not when a game changes. */
  list: string;
  running: Record<number, RunningGame>;
  starting: ReadonlySet<number>;
  dropTargetId: number | null;
  onLaunch: (gameId: number) => void;
  onForceQuit: (gameId: number) => void;
  onOpenDetails: (game: GameView) => void;
  onFavorite: (game: GameView) => void;
}

const ARROWS = ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"];

/** A few screens' worth of cards. */
const STEP = 60;

/**
 * The first cards appear at once and the rest follow frame by frame, so that
 * typing in the search box stays instant with a thousand games.
 */
function useGradually(list: string, total: number): number {
  const [state, setState] = useState({ list, shown: STEP });
  const shown = state.list === list ? state.shown : STEP;

  useEffect(() => {
    if (shown >= total) return;
    const id = requestAnimationFrame(() => setState({ list, shown: shown + STEP }));
    return () => cancelAnimationFrame(id);
  }, [list, shown, total]);

  return shown;
}

export function GameGrid({
  games,
  list,
  running,
  starting,
  dropTargetId,
  ...actions
}: GameGridProps) {
  const grid = useRef<HTMLDivElement>(null);
  const shown = useGradually(list, games.length);

  // Arrow keys walk over the shelf the way it looks, whatever its width.
  const onKeyDown = (event: KeyboardEvent) => {
    if (!ARROWS.includes(event.key) || !grid.current) return;
    const cards = [...grid.current.querySelectorAll<HTMLElement>("[data-game-id]")];
    const at = cards.findIndex((card) => card.contains(document.activeElement));
    if (at === -1) return;
    const top = cards[0].offsetTop;
    const columns = Math.max(1, cards.filter((card) => card.offsetTop === top).length);
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -columns, ArrowDown: columns }[
      event.key as "ArrowLeft"
    ];
    const next = cards[at + step];
    event.preventDefault();
    next?.querySelector<HTMLElement>("button")?.focus();
    next?.scrollIntoView({ block: "nearest" });
  };

  return (
    <div
      ref={grid}
      onKeyDown={onKeyDown}
      className="grid grid-cols-[repeat(auto-fill,minmax(148px,1fr))] gap-x-5 gap-y-7"
    >
      {games.slice(0, shown).map((game) => (
        <GameCard
          key={game.id}
          game={game}
          running={running[game.id]}
          starting={starting.has(game.id)}
          isDropTarget={dropTargetId === game.id}
          {...actions}
        />
      ))}
    </div>
  );
}
