import type { ReactNode } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import type { Launcher } from "../lib/types";
import type { View } from "../lib/views";
import {
  AwayIcon,
  ClockIcon,
  ControllerIcon,
  GearIcon,
  HandIcon,
  HeartIcon,
  HiddenIcon,
  OpenIcon,
  ScreenIcon,
  ShelfIcon,
} from "./Icons";

export interface Counts {
  library: number;
  favorites: number;
  recent: number;
  own: number;
  away: number;
  hidden: number;
  launchers: Record<string, number>;
}

interface SidebarProps {
  view: View;
  onView: (view: View) => void;
  counts: Counts;
  launchers: Launcher[];
  onOpenLauncher: (launcher: Launcher) => void;
  /** Something on the streaming page needs the user. */
  streamingNeedsYou: boolean;
}

export function Sidebar({
  view,
  onView,
  counts,
  launchers,
  onOpenLauncher,
  streamingNeedsYou,
}: SidebarProps) {
  const shown = launchers.filter(
    (launcher) => launcher.installed || counts.launchers[launcher.id],
  );
  const go = (next: View) => () => onView(next);
  const is = (kind: View["kind"]) => view.kind === kind;

  return (
    <nav
      aria-label="Library"
      className="flex w-56 shrink-0 flex-col border-r border-line bg-surface-1"
    >
      <div className="flex items-center gap-2.5 px-5 pb-4 pt-5">
        <ControllerIcon className="text-2xl text-accent" />
        <span className="title text-[17px] text-ink-1">GameDeck</span>
      </div>

      <div className="min-h-0 flex-1 space-y-5 overflow-y-auto px-3 pb-3">
        <ul className="space-y-0.5">
          <Item icon={<ShelfIcon />} label="Library" count={counts.library} active={is("library")} onClick={go({ kind: "library" })} />
          <Item icon={<HeartIcon />} label="Favourites" count={counts.favorites} active={is("favorites")} onClick={go({ kind: "favorites" })} />
          <Item icon={<ClockIcon />} label="Recently played" count={counts.recent} active={is("recent")} onClick={go({ kind: "recent" })} />
        </ul>

        {(shown.length > 0 || counts.own > 0) && (
          <div>
            <h2 className="px-2.5 pb-1.5 text-xs text-ink-3">Your launchers</h2>
            <ul className="space-y-0.5">
              {shown.map((launcher) => (
                <Item
                  key={launcher.id}
                  icon={<LauncherIcon launcher={launcher} />}
                  label={launcher.name}
                  count={counts.launchers[launcher.id] ?? 0}
                  active={view.kind === "launcher" && view.id === launcher.id}
                  onClick={go({ kind: "launcher", id: launcher.id })}
                  action={
                    launcher.installed ? (
                      <button
                        type="button"
                        onClick={() => onOpenLauncher(launcher)}
                        aria-label={`Open ${launcher.name}`}
                        title={`Open ${launcher.name}`}
                        className="focusable absolute right-1.5 top-1/2 hidden -translate-y-1/2 rounded-md bg-surface-3 p-1.5 text-sm text-ink-1 hover:text-accent focus-visible:block group-hover:block"
                      >
                        <OpenIcon />
                      </button>
                    ) : undefined
                  }
                />
              ))}
              {counts.own > 0 && (
                <Item icon={<HandIcon />} label="Added by you" count={counts.own} active={is("own")} onClick={go({ kind: "own" })} />
              )}
            </ul>
          </div>
        )}

        {(counts.away > 0 || counts.hidden > 0 || is("away") || is("hidden")) && (
          <ul className="space-y-0.5">
            {(counts.away > 0 || is("away")) && (
              <Item icon={<AwayIcon />} label="Not installed" count={counts.away} active={is("away")} onClick={go({ kind: "away" })} />
            )}
            {(counts.hidden > 0 || is("hidden")) && (
              <Item icon={<HiddenIcon />} label="Hidden" count={counts.hidden} active={is("hidden")} onClick={go({ kind: "hidden" })} />
            )}
          </ul>
        )}
      </div>

      <ul className="space-y-0.5 border-t border-line px-3 py-3">
        <Item
          icon={<ScreenIcon />}
          label="Play on your TV"
          active={is("streaming")}
          onClick={go({ kind: "streaming" })}
          alert={streamingNeedsYou}
        />
        <Item icon={<GearIcon />} label="Settings" active={is("settings")} onClick={go({ kind: "settings" })} />
      </ul>
    </nav>
  );
}

interface ItemProps {
  icon: ReactNode;
  label: string;
  count?: number;
  active: boolean;
  onClick: () => void;
  action?: ReactNode;
  alert?: boolean;
}

function Item({ icon, label, count, active, onClick, action, alert }: ItemProps) {
  return (
    <li className="group relative">
      <button
        type="button"
        onClick={onClick}
        aria-current={active ? "page" : undefined}
        className={`focusable flex w-full items-center gap-3 rounded-lg px-2.5 py-2 text-left text-sm ${
          active
            ? "bg-surface-3 font-medium text-ink-1"
            : "text-ink-2 hover:bg-surface-2 hover:text-ink-1"
        }`}
      >
        <span className="flex h-5 w-5 shrink-0 items-center justify-center text-base">{icon}</span>
        <span className="min-w-0 flex-1 truncate">{label}</span>
        {alert && (
          <span className="h-2 w-2 rounded-full bg-warn">
            <span className="sr-only">needs your attention</span>
          </span>
        )}
        {count !== undefined && (
          <span
            className={`text-xs tabular-nums text-ink-3 ${
              action ? "group-hover:invisible group-focus-within:invisible" : ""
            }`}
          >
            {count}
          </span>
        )}
      </button>
      {action}
    </li>
  );
}

/** The icon Windows itself shows for the launcher, read from the user's copy. */
export function LauncherIcon({ launcher }: { launcher: Launcher }) {
  if (launcher.iconPath) {
    return (
      <img src={convertFileSrc(launcher.iconPath)} alt="" className="h-5 w-5 object-contain" />
    );
  }
  return (
    <span
      aria-hidden="true"
      className="flex h-5 w-5 items-center justify-center rounded bg-surface-3 text-[11px] font-semibold text-ink-1"
    >
      {launcher.name[0]}
    </span>
  );
}
