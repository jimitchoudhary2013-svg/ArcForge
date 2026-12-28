import { useEffect, useState } from "react";
import { useShelf } from "../hooks/useStore";
import type { GameView, RunningGame, StoreItem } from "../lib/types";
import { StoreGrid } from "./Discover";
import { GameGrid } from "./GameGrid";

/** Long enough to finish a word, so the store isn't asked about every letter. */
const PAUSE_MS = 450;

interface SearchPageProps {
  query: string;
  found: GameView[];
  owned: ReadonlySet<string>;
  running: Record<number, RunningGame>;
  starting: ReadonlySet<number>;
  dropTargetId: number | null;
  onLaunch: (gameId: number) => void;
  onForceQuit: (gameId: number) => void;
  onOpenDetails: (game: GameView) => void;
  onFavorite: (game: GameView) => void;
  onOpenItem: (item: StoreItem) => void;
}

/** One search for everything: the user's own games at once, Steam a moment later. */
export function SearchPage({ query, found, owned, onOpenItem, ...grid }: SearchPageProps) {
  const [words, setWords] = useState(query);
  useEffect(() => {
    const id = window.setTimeout(() => setWords(query), PAUSE_MS);
    return () => window.clearTimeout(id);
  }, [query]);
  const store = useShelf(words.length >= 2 ? { kind: "search", words } : null);

  return (
    <div className="px-9 pb-32 pt-28">
      <h1 className="title text-3xl text-ink-1">
        {found.length > 0 ? "In your library" : "Not in your library"}
      </h1>
      {found.length > 0 ? (
        <div className="mt-6">
          <GameGrid games={found} list={`search ${query}`} {...grid} />
        </div>
      ) : (
        <p className="mt-2 text-sm text-ink-2">Try part of the title, its initials or a tag.</p>
      )}
      {!store.off && words.length >= 2 && (
        <section className="mt-14">
          <h2 className="title text-3xl text-ink-1">On Steam</h2>
          <StoreGrid list={store} owned={owned} onOpen={onOpenItem} />
        </section>
      )}
    </div>
  );
}
