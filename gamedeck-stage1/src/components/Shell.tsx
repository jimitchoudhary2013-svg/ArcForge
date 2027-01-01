import { useEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import logo from "../assets/icon.svg";
import { css } from "../lib/colour";
import type { Colour } from "../lib/colour";
import { play, setSound, soundOn } from "../lib/sound";
import type { AccountStatus } from "../lib/types";
import type { Place } from "../lib/views";
import { Avatar } from "./Avatar";
import {
  BackIcon,
  ClipIcon,
  CloseIcon,
  CompassIcon,
  DownloadIcon,
  GearIcon,
  HomeIcon,
  PeopleIcon,
  ScreenIcon,
  SearchIcon,
  ShelfIcon,
  SoundIcon,
} from "./Icons";

const VIOLET: Colour = [122, 60, 255];

/** Slow light behind everything, in the colour of the game that matters now. */
export function Ambient({ colour, still }: { colour: Colour | null; still: boolean }) {
  // Nothing should move behind a hidden window either.
  const [hidden, setHidden] = useState(document.hidden);
  useEffect(() => {
    const look = () => setHidden(document.hidden);
    document.addEventListener("visibilitychange", look);
    return () => document.removeEventListener("visibilitychange", look);
  }, []);
  const light = (shade: Colour, share: number) =>
    `radial-gradient(closest-side, color-mix(in srgb, ${css(shade)} ${share}%, transparent), transparent)`;
  return (
    <div
      aria-hidden="true"
      data-still={still || hidden}
      className="ambient pointer-events-none fixed inset-0 overflow-hidden"
    >
      <div
        className="-left-[18vw] top-[22vh] h-[85vh] w-[70vw]"
        style={{ background: light(VIOLET, 22) }}
      />
      <div
        className="-right-[15vw] top-[45vh] h-[95vh] w-[75vw]"
        style={{ background: light(colour ?? [255, 79, 195], 20) }}
      />
    </div>
  );
}

interface TopStripProps {
  query: string;
  onQueryChange: (value: string) => void;
  canGoBack: boolean;
  onBack: () => void;
  onHome: () => void;
  /** Null until it is known. */
  account: AccountStatus | null;
  onAccount: () => void;
  /** Something is scrolled underneath. */
  over: boolean;
  /** There is a big picture right behind it, which is dark in both themes. */
  onArt: boolean;
}

export function TopStrip({ query, onQueryChange, canGoBack, onBack, onHome, account, onAccount, over, onArt }: TopStripProps) {
  const search = useRef<HTMLInputElement>(null);
  const [sound, turnSound] = useState(soundOn);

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

  const pill = onArt
    ? "bg-black/45 text-white backdrop-blur-md hover:bg-black/65"
    : "bg-surface-2 text-ink-1 hover:bg-surface-3";
  return (
    <header className="pointer-events-none fixed inset-x-0 top-0 z-30 flex items-center gap-3 px-9 pt-5 [&>*]:pointer-events-auto">
      <div
        aria-hidden="true"
        className={`pointer-events-none! absolute inset-x-0 top-0 -z-10 h-28 bg-gradient-to-b from-surface-0 via-surface-0/92 to-transparent transition-opacity duration-300 ${over ? "" : "opacity-0"}`}
      />
      <button
        type="button"
        onClick={onHome}
        className="focusable-on-art flex items-center gap-2.5 rounded-xl"
        title="Home"
      >
        <img src={logo} alt="" className="h-9 w-9" />
        <span className={`shout text-[17px] tracking-tight ${
            onArt ? "text-white [text-shadow:0_1px_10px_rgb(0_0_0/0.6)]" : "text-ink-1"
          }`}>
          Radium
        </span>
      </button>
      {canGoBack && (
        <button
          type="button"
          onClick={onBack}
          className={`focusable-on-art fade-in ml-3 flex items-center gap-1.5 rounded-full py-2 pl-2.5 pr-4 text-sm font-medium ${pill}`}
        >
          <BackIcon /> Back
        </button>
      )}

      <div className={`relative ml-auto w-[min(23rem,38vw)] rounded-full ${pill}`}>
        <SearchIcon className="pointer-events-none absolute left-4 top-1/2 -translate-y-1/2 opacity-70" />
        <input
          ref={search}
          value={query}
          onChange={(event) => onQueryChange(event.target.value)}
          onKeyDown={(event) => event.key === "Escape" && onQueryChange("")}
          placeholder="Find any game"
          aria-label="Find any game"
          className="focusable w-full rounded-full bg-transparent py-2.5 pl-11 pr-10 text-sm placeholder:text-current placeholder:opacity-65"
        />
        {query && (
          <button
            type="button"
            onClick={() => onQueryChange("")}
            aria-label="Clear search"
            className="focusable-on-art absolute right-2 top-1/2 -translate-y-1/2 rounded-full p-1.5 opacity-75 hover:opacity-100"
          >
            <CloseIcon />
          </button>
        )}
      </div>
      <button
        type="button"
        aria-pressed={sound}
        aria-label="Sounds"
        title={sound ? "Mute the interface" : "Turn sounds on"}
        onClick={() => {
          setSound(!sound);
          turnSound(!sound);
          play("tap");
        }}
        className={`focusable-on-art flex h-10 w-10 items-center justify-center rounded-full ${pill}`}
      >
        <SoundIcon off={!sound} />
      </button>
      {account &&
        (account.profile ? (
          <button
            type="button"
            onClick={onAccount}
            aria-label={`Your profile, ${account.profile.displayName}`}
            title={account.offline ? "Your profile (no connection)" : "Your profile"}
            className={`focusable rounded-full transition-[filter] hover:brightness-110 ${account.offline ? "opacity-60" : ""}`}
          >
            <Avatar profile={account.profile} className="h-10 w-10" />
          </button>
        ) : (
          <button
            type="button"
            onClick={onAccount}
            aria-label={account.signedIn ? undefined : "Sign in to Radium"}
            className={`focusable-on-art h-10 whitespace-nowrap rounded-full px-5 text-sm font-semibold ${pill}`}
          >
            {!account.signedIn ? "Sign in" : account.offline ? "No connection" : "Finish profile"}
          </button>
        ))}
    </header>
  );
}

interface DockProps {
  place: Place;
  onGo: (place: Place) => void;
  /** Share of the download that is running, or null when nothing is. */
  downloading: number | null;
  /** Installs that wait for something. */
  waiting: number;
  streamingNeedsYou: boolean;
  /** Friend requests nobody has answered. */
  requests: number;
}

/** Which button is lit while a page further down is open. */
function section(place: Place): Place["kind"] {
  switch (place.kind) {
    case "game":
      return "library";
    case "browse":
    case "store":
      return "discover";
    default:
      return place.kind;
  }
}

export function Dock({ place, onGo, downloading, waiting, streamingNeedsYou, requests }: DockProps) {
  const lit = section(place);
  const items: { kind: Place["kind"]; label: string; icon: ReactNode; extra?: ReactNode }[] = [
    { kind: "home", label: "Home", icon: <HomeIcon /> },
    { kind: "library", label: "Library", icon: <ShelfIcon /> },
    { kind: "discover", label: "Discover", icon: <CompassIcon /> },
    {
      kind: "friends",
      label: "Friends",
      icon: <PeopleIcon />,
      extra: requests > 0 ? <Dot text={`${requests} friend ${requests === 1 ? "request" : "requests"}`} /> : null,
    },
    { kind: "clips", label: "Clips", icon: <ClipIcon /> },
    {
      kind: "downloads",
      label: "Downloads",
      icon: <DownloadIcon />,
      extra:
        downloading !== null ? (
          <Ring share={downloading} />
        ) : waiting > 0 ? (
          <Dot text={`${waiting} waiting`} />
        ) : null,
    },
    {
      kind: "streaming",
      label: "Play on your TV",
      icon: <ScreenIcon />,
      extra: streamingNeedsYou ? <Dot text="needs your attention" /> : null,
    },
    { kind: "settings", label: "Settings", icon: <GearIcon /> },
  ];
  return (
    <nav
      aria-label="Radium"
      className="fixed bottom-5 left-1/2 z-40 flex -translate-x-1/2 items-center gap-1 rounded-[1.6rem] bg-[rgb(22_13_42/0.93)] p-1.5 shadow-[0_18px_50px_-12px_rgb(0_0_0/0.75),inset_0_1px_0_rgb(255_255_255/0.1)] backdrop-blur-xl"
    >
      {items.map(({ kind, label, icon, extra }) => {
        const active = lit === kind;
        return (
          <button
            key={kind}
            type="button"
            aria-label={label}
            aria-current={active ? "page" : undefined}
            title={active ? undefined : label}
            onClick={() => {
              play("tap");
              onGo({ kind } as Place);
            }}
            className={`focusable-on-art relative flex h-12 items-center rounded-[1.2rem] text-[1.3rem] transition-[background-color,color] ${
              active
                ? "bg-[linear-gradient(100deg,#8a4bff,#b04dff)] pl-4 pr-5 text-white"
                : "w-14 justify-center text-[#b9aed2] hover:bg-white/10 hover:text-white"
            }`}
          >
            <span className="relative">
              {icon}
              {extra}
            </span>
            {active && <span className="title page-in ml-3.5 whitespace-nowrap text-sm">{label}</span>}
          </button>
        );
      })}
    </nav>
  );
}

function Dot({ text }: { text: string }) {
  return (
    <span className="absolute -right-1.5 -top-1 h-2.5 w-2.5 rounded-full bg-[#ffc164] ring-2 ring-[#1a1030]">
      <span className="sr-only">{text}</span>
    </span>
  );
}

function Ring({ share }: { share: number }) {
  const length = 2 * Math.PI * 16;
  return (
    <svg viewBox="0 0 36 36" className="absolute -inset-[0.48rem] h-[2.35rem] w-[2.35rem] -rotate-90">
      <circle cx="18" cy="18" r="16" fill="none" stroke="rgb(255 255 255 / 0.15)" strokeWidth="2.5" />
      <circle
        cx="18"
        cy="18"
        r="16"
        fill="none"
        stroke="#7df6ff"
        strokeWidth="2.5"
        strokeLinecap="round"
        strokeDasharray={`${Math.max(0.03, share) * length} ${length}`}
      />
      <title>{`Downloading, ${Math.round(share * 100)}%`}</title>
    </svg>
  );
}

/**
 * Every big picture ends in the same arc instead of a straight edge, with a
 * thin line of light along it. It is what makes a page look like Radium. The
 * section around it wears "arc-cut", which takes the shape from here.
 */
export function Arc() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 1 1"
      preserveAspectRatio="none"
      className="pointer-events-none absolute inset-0 h-full w-full"
    >
      <defs>
        <clipPath id="arc-cut" clipPathUnits="objectBoundingBox">
          <path d="M0 0 H1 V0.86 C 0.62 1.02, 0.29 0.99, 0 0.84 Z" />
        </clipPath>
        <linearGradient id="arc-light" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="1" y2="0">
          <stop offset="0" stopColor="#8a4bff" stopOpacity="0" />
          <stop offset="0.28" stopColor="#a35cff" />
          <stop offset="0.52" stopColor="#7df6ff" />
          <stop offset="0.75" stopColor="#ff4fc3" />
          <stop offset="1" stopColor="#ff4fc3" stopOpacity="0" />
        </linearGradient>
      </defs>
      <path
        d="M0 0.84 C 0.29 0.99, 0.62 1.02, 1 0.86"
        fill="none"
        stroke="url(#arc-light)"
        strokeWidth="5"
        vectorEffect="non-scaling-stroke"
      />
    </svg>
  );
}
