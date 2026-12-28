import { useEffect, useRef } from "react";
import type { ThemePreference } from "../lib/theme";
import {
  ControllerIcon,
  MonitorIcon,
  MoonIcon,
  PlusIcon,
  SearchIcon,
  SunIcon,
} from "./Icons";

export type SortKey = "title" | "lastPlayed" | "playtime" | "added";

interface TopBarProps {
  query: string;
  onQueryChange: (value: string) => void;
  sort: SortKey;
  onSortChange: (value: SortKey) => void;
  theme: ThemePreference;
  onThemeChange: (value: ThemePreference) => void;
  gameCount: number;
  hiddenCount: number;
  showingHidden: boolean;
  onToggleHidden: () => void;
  onAddGame: () => void;
}

export function TopBar({
  query,
  onQueryChange,
  sort,
  onSortChange,
  theme,
  onThemeChange,
  gameCount,
  hiddenCount,
  showingHidden,
  onToggleHidden,
  onAddGame,
}: TopBarProps) {
  const search = useRef<HTMLInputElement>(null);

  // "/" focuses search, the way every library app behaves.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      const typing =
        target?.tagName === "INPUT" ||
        target?.tagName === "TEXTAREA" ||
        target?.isContentEditable;
      if (event.key === "/" && !typing) {
        event.preventDefault();
        search.current?.focus();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <header className="flex flex-wrap items-center gap-3 border-b border-line bg-surface-1/80 px-5 py-3 backdrop-blur">
      <div className="flex items-center gap-2 text-accent">
        <ControllerIcon className="text-2xl" />
        <span className="text-[15px] font-semibold tracking-tight text-ink-1">
          GameDeck
        </span>
      </div>

      <span className="hidden text-xs text-ink-2 sm:inline">
        {gameCount} {gameCount === 1 ? "game" : "games"}
      </span>

      {(hiddenCount > 0 || showingHidden) && (
        <button
          type="button"
          aria-pressed={showingHidden}
          onClick={onToggleHidden}
          className={`focusable rounded-lg border border-line px-2.5 py-1 text-xs transition hover:text-ink-1 ${
            showingHidden ? "bg-surface-3 text-ink-1" : "text-ink-2"
          }`}
        >
          {showingHidden ? "Back to library" : `Hidden (${hiddenCount})`}
        </button>
      )}

      <div className="relative ml-auto min-w-[180px] flex-1 sm:max-w-sm">
        <SearchIcon className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-ink-3" />
        <input
          ref={search}
          value={query}
          onChange={(event) => onQueryChange(event.target.value)}
          placeholder="Search  /"
          aria-label="Search the library"
          className="focusable w-full rounded-lg border border-line bg-surface-0 py-2 pl-9 pr-3 text-sm text-ink-1 placeholder:text-ink-3 transition focus:border-accent"
        />
      </div>

      <label className="sr-only" htmlFor="sort">
        Sort by
      </label>
      <select
        id="sort"
        value={sort}
        onChange={(event) => onSortChange(event.target.value as SortKey)}
        className="focusable select rounded-lg border border-line bg-surface-0 px-2.5 py-2 text-sm text-ink-1"
      >
        <option value="title">Name</option>
        <option value="lastPlayed">Last played</option>
        <option value="playtime">Playtime</option>
        <option value="added">Date added</option>
      </select>

      <div
        role="group"
        aria-label="Theme"
        className="flex items-center rounded-lg border border-line bg-surface-0 p-0.5"
      >
        {(
          [
            ["system", MonitorIcon, "Follow system"],
            ["light", SunIcon, "Light"],
            ["dark", MoonIcon, "Dark"],
          ] as const
        ).map(([value, Icon, label]) => (
          <button
            key={value}
            type="button"
            title={label}
            aria-label={label}
            aria-pressed={theme === value}
            onClick={() => onThemeChange(value)}
            className={`focusable rounded-md px-2 py-1.5 transition ${
              theme === value
                ? "bg-surface-3 text-ink-1"
                : "text-ink-3 hover:text-ink-1"
            }`}
          >
            <Icon />
          </button>
        ))}
      </div>

      <button
        type="button"
        onClick={onAddGame}
        className="focusable inline-flex items-center gap-1.5 rounded-lg bg-accent px-3 py-2 text-sm font-semibold text-on-accent transition hover:brightness-110"
      >
        <PlusIcon /> Add game
      </button>
    </header>
  );
}
