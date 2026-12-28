import type { Installs } from "../hooks/useDownloads";
import { formatSize } from "../lib/format";
import type { Download, StoreItem } from "../lib/types";
import { ghostButton, primaryButton } from "./Dialog";
import { CheckIcon, CloseIcon, CompassIcon, OpenIcon, PlayIcon, RefreshIcon, WarningIcon } from "./Icons";
import { Loading, StoreArt } from "./StoreTile";

/** Steam's number says enough: how far, and of how much. */
export function statusLine(download: Download): string {
  const { state, done, total, update } = download;
  const share = total > 0 ? `${formatSize(done || 1).replace(/^1 B$/, "0 MB")} of ${formatSize(total)}` : "";
  switch (state) {
    case "askingInSteam":
      return "Steam is asking where to install it. Say yes there and it starts.";
    case "notStarted":
      return "Steam never started this. It may have been cancelled, or Steam isn't signed in.";
    case "waiting":
      return share ? `Waiting in Steam, ${share}` : "Waiting in Steam";
    case "downloading":
      return share ? `${update ? "Updating" : "Downloading"}, ${share}` : "Steam is getting ready";
    case "paused":
      return share ? `Paused in Steam, ${share}` : "Paused in Steam";
    case "finishing":
      return "Downloaded. Steam is putting it in place.";
    case "installed":
      return "Installed and ready.";
  }
}

interface DownloadsPageProps {
  installs: Installs;
  ownId: (appId: string) => number | null;
  onOpenOwn: (gameId: number) => void;
  onDiscover: () => void;
  onGetSteam: () => void;
}

export function DownloadsPage({ installs, ownId, onOpenOwn, onDiscover, onGetSteam }: DownloadsPageProps) {
  const { overview } = installs;
  const list = overview?.downloads ?? [];
  return (
    <div className="max-w-5xl px-9 pb-32 pt-28">
      <h1 className="shout text-[clamp(2.8rem,7vw,6rem)] text-ink-1">Downloads</h1>

      {!overview ? (
        <div className="mt-8">
          <Loading text="Checking with Steam…" />
        </div>
      ) : !overview.steamInstalled ? (
        <Nothing text="Steam does the downloading, and it isn't on this PC. Get it from Valve, sign in, and what you install shows up here.">
          <button type="button" onClick={onGetSteam} className={primaryButton}>
            <OpenIcon /> Get Steam
          </button>
        </Nothing>
      ) : list.length === 0 ? (
        <Nothing text="Nothing is downloading. Find something good and hit install.">
          <button type="button" onClick={onDiscover} className={primaryButton}>
            <CompassIcon /> Discover games
          </button>
        </Nothing>
      ) : (
        <>
          <ul className="mt-9 space-y-9">
            {list.map((download) => (
              <Entry
                key={download.appId}
                download={download}
                gameId={ownId(download.appId)}
                installs={installs}
                onOpenOwn={onOpenOwn}
              />
            ))}
          </ul>
          <p className="mt-12 max-w-prose text-sm leading-relaxed text-ink-2">
            These numbers come from Steam's own files, and Steam only writes them down now and then.
            Pausing and cancelling happens in Steam.
          </p>
          <button type="button" onClick={() => void installs.manage()} className={`${ghostButton} mt-4`}>
            <OpenIcon /> Open Steam's downloads
          </button>
        </>
      )}
    </div>
  );
}

function Nothing({ text, children }: { text: string; children: React.ReactNode }) {
  return (
    <div className="mt-7">
      <p className="max-w-prose text-[15px] leading-relaxed text-ink-2">{text}</p>
      <div className="mt-6">{children}</div>
    </div>
  );
}

function Entry({
  download,
  gameId,
  installs,
  onOpenOwn,
}: {
  download: Download;
  gameId: number | null;
  installs: Installs;
  onOpenOwn: (gameId: number) => void;
}) {
  const { state, done, total } = download;
  const share = total > 0 ? done / total : null;
  const live = state === "downloading" || state === "finishing";
  return (
    <li className="page-in grid grid-cols-[13rem_1fr] items-center gap-6">
      <StoreArt item={asItem(download)} className="aspect-[460/215] rounded-card" />
      <div className="min-w-0">
        <div className="flex items-baseline gap-4">
          <h2 className="title min-w-0 flex-1 truncate text-2xl text-ink-1">{download.title}</h2>
          {share !== null && state !== "installed" && (
            <span className="shout text-3xl tabular-nums text-ink-1">{Math.floor(share * 100)}%</span>
          )}
        </div>
        <p className="mt-1 flex items-center gap-2 text-sm text-ink-2" role="status">
          {state === "installed" && <CheckIcon className="text-good" />}
          {state === "notStarted" && <WarningIcon className="text-warn" />}
          {statusLine(download)}
        </p>
        {share !== null && state !== "installed" && (
          <div
            role="progressbar"
            aria-label={download.title}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.floor(share * 100)}
            className="mt-3 h-2 overflow-hidden rounded-full bg-surface-3"
          >
            <div
              className={`h-full rounded-full transition-[width] duration-700 ${live ? "current" : "bg-ink-3"}`}
              style={{ width: `${share * 100}%` }}
            />
          </div>
        )}
        {download.problem !== null && (
          <p className="mt-2.5 flex gap-2 text-sm text-warn">
            <WarningIcon className="mt-0.5 shrink-0" />
            Steam ran into a problem with this one (its code {download.problem}). Steam's downloads
            page says what to do.
          </p>
        )}
        <div className="mt-3.5 flex flex-wrap gap-2">
          {state === "installed" && gameId !== null && (
            <button type="button" onClick={() => onOpenOwn(gameId)} className={primaryButton}>
              <PlayIcon /> Go play it
            </button>
          )}
          {state === "notStarted" && (
            <button
              type="button"
              onClick={() => void installs.install(download.appId, download.title)}
              className={primaryButton}
            >
              <RefreshIcon /> Try again
            </button>
          )}
          {download.problem !== null && (
            <button type="button" onClick={() => void installs.manage()} className={ghostButton}>
              <OpenIcon /> Open Steam's downloads
            </button>
          )}
          {download.askedHere && (state === "installed" || state === "notStarted") && (
            <button
              type="button"
              onClick={() => void installs.forget(download.appId)}
              className={ghostButton}
            >
              <CloseIcon /> Clear
            </button>
          )}
        </div>
      </div>
    </li>
  );
}

function asItem({ appId, title }: Download): StoreItem {
  const art = `https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/${appId}`;
  return {
    store: "steam",
    id: appId,
    title,
    wide: [`${art}/header.jpg`],
    tall: [],
    price: null,
    free: false,
    about: null,
    startsAt: null,
    endsAt: null,
    url: `https://store.steampowered.com/app/${appId}/`,
  };
}
