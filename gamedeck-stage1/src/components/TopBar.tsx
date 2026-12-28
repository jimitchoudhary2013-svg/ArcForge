import { useEffect, useRef } from "react";
import type { SearchProgress } from "../lib/types";
import { CloseIcon, PlusIcon, RefreshIcon, SearchIcon, SpinnerIcon } from "./Icons";
import { ghostButton, primaryButton } from "./Dialog";

interface TopBarProps {
  query: string;
  onQueryChange: (value: string) => void;
  progress: SearchProgress;
  onFindGames: () => void;
  onStopFinding: () => void;
  onAddGame: () => void;
}

export function TopBar({
  query,
  onQueryChange,
  progress,
  onFindGames,
  onStopFinding,
  onAddGame,
}: TopBarProps) {
  const search = useRef<HTMLInputElement>(null);

  // "/" or Ctrl+F jumps to the search box from anywhere.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      const typing =
        target?.tagName === "INPUT" ||
        target?.tagName === "TEXTAREA" ||
        target?.isContentEditable;
      const find = event.ctrlKey && event.key.toLowerCase() === "f";
      if (!find && (event.key !== "/" || typing)) return;
      event.preventDefault();
      // Not from behind an open dialog.
      if (document.querySelector('[role="dialog"]')) return;
      search.current?.focus();
      search.current?.select();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <header className="relative flex items-center gap-3 px-7 py-3.5">
      <div className="relative min-w-40 max-w-md flex-1">
        <SearchIcon className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-ink-3" />
        <input
          ref={search}
          value={query}
          onChange={(event) => onQueryChange(event.target.value)}
          onKeyDown={(event) => event.key === "Escape" && onQueryChange("")}
          placeholder="Search your games"
          aria-label="Search your games"
          className="focusable w-full rounded-lg border border-line bg-surface-1 py-2 pl-9 pr-9 text-sm text-ink-1 placeholder:text-ink-3 focus:border-accent"
        />
        {query && (
          <button
            type="button"
            onClick={() => onQueryChange("")}
            aria-label="Clear search"
            className="focusable absolute right-1.5 top-1/2 -translate-y-1/2 rounded-md p-1.5 text-ink-3 hover:text-ink-1"
          >
            <CloseIcon />
          </button>
        )}
      </div>

      <div className="ml-auto flex min-w-0 items-center gap-2">
        {progress.running ? (
          <div className="flex min-w-0 items-center gap-2 text-sm text-ink-2" role="status">
            <SpinnerIcon className="shrink-0 text-accent" />
            <span className="truncate">{progress.label}</span>
            <button
              type="button"
              onClick={onStopFinding}
              aria-label="Stop looking for games"
              title="Stop"
              className="focusable shrink-0 rounded-md p-1.5 hover:bg-surface-2 hover:text-ink-1"
            >
              <CloseIcon />
            </button>
          </div>
        ) : (
          <button type="button" onClick={onFindGames} className={ghostButton}>
            <RefreshIcon /> Find games
          </button>
        )}
        <button type="button" onClick={onAddGame} className={`${primaryButton} shrink-0`}>
          <PlusIcon /> Add a game
        </button>
      </div>

      {progress.running && progress.total > 0 && (
        <div
          role="progressbar"
          aria-label="Looking for games"
          aria-valuemin={0}
          aria-valuemax={progress.total}
          aria-valuenow={progress.done}
          className="absolute inset-x-0 bottom-0 h-0.5 bg-surface-3"
        >
          <div
            className="h-full bg-accent transition-[width] duration-300"
            style={{ width: `${(progress.done / progress.total) * 100}%` }}
          />
        </div>
      )}
    </header>
  );
}
