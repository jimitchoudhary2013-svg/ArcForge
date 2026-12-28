import { useEffect, useState } from "react";
import type { ReactNode } from "react";
import { api } from "../lib/api";
import type { Installs } from "../hooks/useDownloads";
import { useSteamPage } from "../hooks/useStore";
import { STORE_NAMES, compare, formatPrice, hasStarted, until } from "../lib/store";
import { errorMessage } from "../lib/types";
import type { StoreItem, StorePage as Page, ThisPc } from "../lib/types";
import { glassButton, Scrim, titleSize } from "./Home";
import { CheckIcon, DownloadIcon, OpenIcon, PlayIcon, WarningIcon } from "./Icons";
import { Arc } from "./Shell";
import { Loading, StoreArt } from "./StoreTile";
import { statusLine } from "./DownloadsPage";

interface StorePageProps {
  item: StoreItem;
  installs: Installs;
  /** The game in the user's own library, if it is there. */
  ownId: number | null;
  onOpenOwn: (gameId: number) => void;
  onDownloads: () => void;
  onError: (message: string) => void;
}

const charged =
  "charged focusable-on-art inline-flex items-center gap-3 rounded-2xl px-8 py-4 text-[16px] font-bold disabled:opacity-60";

/** A game that is in a store. */
export function StorePage({ item, installs, ownId, onOpenOwn, onDownloads, onError }: StorePageProps) {
  const steam = item.store === "steam";
  const { page, problem, loading } = useSteamPage(steam ? item.id : null);
  const about = page?.about || item.about;
  const art = page?.screenshots[0]?.large ?? page?.background ?? null;
  const visit = (url: string) => () =>
    void api.openStorePage(url).catch((err) => onError(errorMessage(err)));

  return (
    <div className="pb-32">
      <section className="arc-cut relative isolate flex min-h-[clamp(28rem,66vh,40rem)] items-end overflow-hidden bg-[#0b0616]">
        <div className="absolute inset-0 -z-10">
          {art ? (
            <img src={art} alt="" className="hero-in h-full w-full object-cover" />
          ) : (
            <StoreArt item={item} className="h-full w-full scale-110 opacity-70 blur-md" />
          )}
          <Scrim />
        </div>
        <Arc />
        <div className="page-in relative max-w-[52rem] px-9 pb-[clamp(5.5rem,10vw,8.5rem)] pt-28 text-white">
          <h1 className="shout text-balance" style={{ fontSize: titleSize(item.title) }}>
            {page?.title || item.title}
          </h1>
          {about && (
            <p className="mt-5 max-w-prose text-[15px] leading-relaxed text-white/90">{about}</p>
          )}
          <div className="mt-6">
            {steam ? (
              <SteamActions
                item={item}
                page={page}
                installs={installs}
                ownId={ownId}
                onOpenOwn={onOpenOwn}
                onDownloads={onDownloads}
                onVisit={visit(item.url)}
                onGetSteam={() =>
                  void api.getLauncher("steam").catch((err) => onError(errorMessage(err)))
                }
              />
            ) : (
              <OtherStore item={item} onVisit={visit(item.url)} />
            )}
          </div>
        </div>
      </section>

      <div className="px-9">
        {steam && loading && <Loading text="Getting the details from Steam…" />}
        {problem && <p className="max-w-prose text-sm leading-relaxed text-ink-2">{problem}</p>}
        {page && <Details page={page} />}
      </div>
    </div>
  );
}

function SteamActions({
  item,
  page,
  installs,
  ownId,
  onOpenOwn,
  onDownloads,
  onVisit,
  onGetSteam,
}: {
  item: StoreItem;
  page: Page | null;
  installs: Installs;
  ownId: number | null;
  onOpenOwn: (gameId: number) => void;
  onDownloads: () => void;
  onVisit: () => void;
  onGetSteam: () => void;
}) {
  const store = (label: string) => (
    <button type="button" onClick={onVisit} className={glassButton}>
      <OpenIcon /> {label}
    </button>
  );
  if (ownId !== null) {
    return (
      <Actions note="It's in your library.">
        <button type="button" onClick={() => onOpenOwn(ownId)} className={charged}>
          <PlayIcon /> Go play it
        </button>
        {store("Steam page")}
      </Actions>
    );
  }
  const download = installs.overview?.downloads.find((one) => one.appId === item.id);
  if (download && download.state !== "notStarted") {
    return (
      <Actions note={statusLine(download)}>
        <button type="button" onClick={onDownloads} className={charged}>
          <DownloadIcon /> See the download
        </button>
        {store("Steam page")}
      </Actions>
    );
  }
  if (installs.overview && !installs.overview.steamInstalled) {
    return (
      <Actions note="This one installs through Steam, which isn't on this PC.">
        <button type="button" onClick={onGetSteam} className={charged}>
          <DownloadIcon /> Get Steam
        </button>
        {store("Steam page")}
      </Actions>
    );
  }
  if (page?.comingSoon) {
    return (
      <Actions note={page.released ? `Out ${page.released}.` : "Not out yet."}>
        <button type="button" onClick={onVisit} className={charged}>
          <OpenIcon /> Follow it on Steam
        </button>
      </Actions>
    );
  }
  const install = () => void installs.install(item.id, page?.title || item.title);
  const free = page ? page.free : item.free;
  if (free) {
    return (
      <Actions note="Steam opens and asks where to put it. You need to be signed in there.">
        <button type="button" onClick={install} className={charged}>
          <DownloadIcon /> Install with Steam
        </button>
        {store("Steam page")}
      </Actions>
    );
  }
  const price = page?.price ?? item.price;
  return (
    <Actions note="You buy it from Steam. If your account already has it, just install it.">
      <button type="button" onClick={onVisit} className={charged}>
        {price ? `Get it for ${formatPrice(price)}` : "See it on Steam"}
        {price && price.percentOff > 0 && (
          <span className="rounded-md bg-white/25 px-1.5 text-sm">-{price.percentOff}%</span>
        )}
      </button>
      <button type="button" onClick={install} className={glassButton}>
        <DownloadIcon /> I own it, install
      </button>
    </Actions>
  );
}

function OtherStore({ item, onVisit }: { item: StoreItem; onVisit: () => void }) {
  const name = STORE_NAMES[item.store];
  const starts = hasStarted(item) ? null : until(item.startsAt);
  const left = until(item.endsAt);
  return (
    <Actions
      note={
        starts
          ? `Free in ${starts}. ${name} has no way for ARCFORGE to claim it for you.`
          : `${left ? `${left} left. ` : ""}You claim and install it at ${name}. Once it's installed, it shows up in your library by itself.`
      }
    >
      <button type="button" onClick={onVisit} className={charged}>
        <OpenIcon /> {starts ? `Open ${name}` : `Get it free on ${name}`}
      </button>
    </Actions>
  );
}

function Actions({ note, children }: { note: ReactNode; children: ReactNode }) {
  return (
    <>
      <div className="flex flex-wrap gap-3">{children}</div>
      <p className="mt-3.5 max-w-prose text-sm text-white/80">{note}</p>
    </>
  );
}

/** What the store says about a game. Also shown on the pages of Steam games in the library. */
export function Details({ page }: { page: Page }) {
  return (
    <>
      {page.screenshots.length > 0 && <Screenshots page={page} />}
      <div className="mt-12 grid gap-x-14 gap-y-12 lg:grid-cols-[1.25fr_1fr]">
        {page.minimum.length > 0 && <Requirements page={page} />}
        <div>
          {page.genres.length > 0 && (
            <ul className="flex flex-wrap gap-2">
              {page.genres.map((genre) => (
                <li key={genre} className="title rounded-full bg-surface-2 px-4 py-2 text-sm text-ink-1">
                  {genre}
                </li>
              ))}
            </ul>
          )}
          <dl className="mt-6 grid grid-cols-[auto_1fr] gap-x-6 gap-y-2.5 text-sm">
            <Fact name="Made by" value={page.developers.join(", ")} />
            <Fact name="Published by" value={page.publishers.join(", ")} />
            <Fact name="Released" value={page.released ?? ""} />
            <Fact name="Good to know" value={page.features.slice(0, 8).join(", ")} />
          </dl>
        </div>
      </div>
    </>
  );
}

function Fact({ name, value }: { name: string; value: string }) {
  if (!value) return null;
  return (
    <>
      <dt className="text-ink-3">{name}</dt>
      <dd className="text-ink-1">{value}</dd>
    </>
  );
}

function Screenshots({ page }: { page: Page }) {
  const [at, setAt] = useState(0);
  const shot = page.screenshots[at] ?? page.screenshots[0];
  return (
    <section aria-label="Screenshots" className="mt-2 grid gap-3 lg:grid-cols-[1fr_12rem]">
      <img
        key={shot.large}
        src={shot.large}
        alt={`${page.title}, screenshot ${at + 1} of ${page.screenshots.length}`}
        className="fade-in aspect-video w-full rounded-[1.4rem] bg-surface-2 object-cover"
      />
      <div className="flex gap-3 overflow-x-auto lg:max-h-[min(60vh,40rem)] lg:flex-col lg:overflow-y-auto">
        {page.screenshots.map((one, n) => (
          <button
            key={one.small}
            type="button"
            onClick={() => setAt(n)}
            aria-label={`Screenshot ${n + 1}`}
            aria-current={n === at}
            className={`focusable-on-art aspect-video w-40 shrink-0 overflow-hidden rounded-xl transition-opacity lg:w-auto ${
              n === at ? "" : "opacity-50 hover:opacity-100"
            }`}
          >
            <img src={one.small} alt="" loading="lazy" className="h-full w-full object-cover" />
          </button>
        ))}
      </div>
    </section>
  );
}

function Requirements({ page }: { page: Page }) {
  const [pc, setPc] = useState<ThisPc | null>(null);
  const [level, setLevel] = useState<"minimum" | "recommended">("minimum");
  useEffect(() => {
    void api.thisPc().then(setPc, () => undefined);
  }, []);
  const checks = compare(page[level], pc);
  const short = checks.filter((check) => check.verdict === "short");
  const fine = checks.filter((check) => check.verdict === "fine");

  return (
    <section>
      <div className="flex flex-wrap items-center gap-x-5 gap-y-2">
        <h2 className="title text-[1.65rem] text-ink-1">Will it run?</h2>
        {page.recommended.length > 0 && (
          <div className="flex rounded-full bg-surface-2 p-1 text-sm">
            {(["minimum", "recommended"] as const).map((one) => (
              <button
                key={one}
                type="button"
                aria-pressed={level === one}
                onClick={() => setLevel(one)}
                className={`focusable rounded-full px-3.5 py-1.5 font-medium capitalize ${
                  level === one ? "bg-accent text-on-accent" : "text-ink-2 hover:text-ink-1"
                }`}
              >
                {one}
              </button>
            ))}
          </div>
        )}
      </div>
      <p className="mt-2 text-sm leading-relaxed text-ink-2">
        {!page.runsOnWindows
          ? "This game isn't made for Windows."
          : short.length > 0
            ? `Your PC is short on ${short.map((check) => check.what.toLowerCase()).join(" and ")}.`
            : fine.length > 0
              ? `Your ${fine.map((check) => check.what.toLowerCase()).join(" and ")} ${
                  fine.length > 1 ? "are" : "is"
                } enough. Compare the rest yourself: a name alone doesn't tell a program which processor or graphics card is faster.`
              : "Compare these with your PC."}
      </p>
      <dl className="mt-5 space-y-3.5 text-sm">
        {checks.map((check) => (
          <div key={check.what} className="grid grid-cols-[8.5rem_1fr] gap-4">
            <dt className="text-ink-3">{check.what}</dt>
            <dd className="text-ink-1">
              {check.needs}
              {check.has && (
                <span
                  className={`mt-0.5 flex items-center gap-1.5 ${
                    check.verdict === "fine"
                      ? "text-good"
                      : check.verdict === "short"
                        ? "text-warn"
                        : "text-ink-2"
                  }`}
                >
                  {check.verdict === "fine" && <CheckIcon />}
                  {check.verdict === "short" && <WarningIcon />}
                  You have {check.has}
                </span>
              )}
            </dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
