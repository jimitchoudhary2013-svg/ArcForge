import { useState } from "react";
import type { CSSProperties } from "react";
import { useShelf, useSteamPage } from "../hooks/useStore";
import { play } from "../lib/sound";
import { GENRES } from "../lib/store";
import type { Genre } from "../lib/store";
import type { StoreAsk, StoreItem } from "../lib/types";
import type { Place } from "../lib/views";
import { primaryButton } from "./Dialog";
import { glassButton, Scrim, titleSize } from "./Home";
import { NextIcon, SpinnerIcon } from "./Icons";
import { Arc } from "./Shell";
import { Loading, Problem, StoreArt, StoreRow, StoreTile } from "./StoreTile";

interface DiscoverProps {
  owned: ReadonlySet<string>;
  onOpen: (item: StoreItem) => void;
  onGo: (place: Place) => void;
}

export function Discover({ owned, onOpen, onGo }: DiscoverProps) {
  const trending = useShelf({ kind: "trending" });
  const epic = useShelf({ kind: "epicFree" });
  const free = useShelf({ kind: "free" });
  const sale = useShelf({ kind: "sale" });
  const fresh = useShelf({ kind: "new" });
  const gog = useShelf({ kind: "gogFree" });
  const demos = useShelf({ kind: "demos" });

  // No internet is one problem, not seven.
  const lists = [trending, epic, free, sale, fresh, gog, demos];
  const offline = lists.every((list) => list.problem !== null && list.items.length === 0);

  if (trending.off) return <SwitchedOff onSettings={() => onGo({ kind: "settings" })} />;

  const browse = (title: string, ask: StoreAsk) => () => {
    play("open");
    onGo({ kind: "browse", title, ask });
  };
  const all = (title: string, ask: StoreAsk) => (
    <button
      type="button"
      onClick={browse(title, ask)}
      aria-label={`See all: ${title}`}
      className="focusable rounded-lg px-2 py-1 text-sm font-semibold text-accent hover:underline"
    >
      See all
    </button>
  );
  const row = { ownedIds: owned, onOpen };
  // Something to look at that is not already on this PC.
  const feature = trending.items.find((item) => !owned.has(item.id)) ?? trending.items[0];

  return (
    <div className="pb-32">
      {feature ? (
        <Feature
          key={feature.id}
          item={feature}
          rank={trending.items.indexOf(feature) + 1}
          onOpen={onOpen}
        />
      ) : (
        <div className="px-9 pb-4 pt-32">
          <h1 className="shout text-[clamp(3rem,8vw,7rem)] text-ink-1">Discover</h1>
          <div className="mt-6">
            {trending.problem ? (
              <Problem
                text={trending.problem}
                onRetry={() => lists.forEach((list) => list.problem && list.retry())}
              />
            ) : (
              <Loading text="Asking the stores…" />
            )}
          </div>
        </div>
      )}

      {!offline && (
        <StoreRow
          title="Free to keep"
          note="Claim it on Epic before the clock runs out."
          list={epic}
          {...row}
        />
      )}

      <section className="mt-11 px-9">
        <h2 className="title text-[1.65rem] leading-tight text-ink-1">What are you in the mood for?</h2>
        <div className="mt-4 grid grid-flow-dense auto-rows-[5.6rem] grid-cols-4 gap-3 lg:grid-cols-6">
          {GENRES.map((genre, at) => (
            <GenreTile
              key={genre.id}
              genre={genre}
              big={at === 0 || at === 7}
              wide={at === 3 || at === 11 || at === 14}
              onClick={browse(genre.name, { kind: "tag", id: genre.id, free: false })}
            />
          ))}
        </div>
      </section>

      {!offline && (
        <>
          <StoreRow title="Trending" note="Steam's top sellers right now." list={trending} ranked action={all("Trending", { kind: "trending" })} {...row} />
          <StoreRow title="Free to play" note="No price, no trial. Install and go." list={free} action={all("Free to play", { kind: "free" })} {...row} />
          <StoreRow title="On sale" list={sale} {...row} />
          <StoreRow title="Fresh out" list={fresh} action={all("Fresh out", { kind: "new" })} {...row} />
          <StoreRow title="Try before you buy" note="Free demos on Steam." list={demos} action={all("Demos", { kind: "demos" })} {...row} />
          <StoreRow title="Free on GOG" note="Yours for good, without copy protection." list={gog} action={all("Free on GOG", { kind: "gogFree" })} {...row} />
        </>
      )}
    </div>
  );
}

function Feature({
  item,
  rank,
  onOpen,
}: {
  item: StoreItem;
  rank: number;
  onOpen: (item: StoreItem) => void;
}) {
  const { page } = useSteamPage(item.store === "steam" ? item.id : null);
  // Store headers are small; a screenshot fills a screen without turning soft.
  const art = page?.screenshots[0]?.large ?? page?.background;
  return (
    <section
      aria-label={`Trending: ${item.title}`}
      className="arc-cut relative isolate flex h-[clamp(28rem,68vh,40rem)] items-end overflow-hidden bg-[#0b0616]"
    >
      <div className="absolute inset-0 -z-10">
        {art ? (
          <img src={art} alt="" className="hero-in h-full w-full object-cover" />
        ) : (
          <StoreArt item={item} className="h-full w-full scale-110 opacity-70 blur-md" />
        )}
        <Scrim />
      </div>
      <Arc />
      <div className="page-in relative max-w-[46rem] px-9 pb-[clamp(5.5rem,10vw,8.5rem)] text-white">
        <p className="text-[15px] font-semibold text-[#7df6ff]">Number {rank === 1 ? "one" : rank} on Steam right now</p>
        <h1 className="shout mt-3 text-balance" style={{ fontSize: titleSize(item.title) }}>
          {item.title}
        </h1>
        {page?.about && (
          <p className="mt-4 line-clamp-2 max-w-prose text-[15px] leading-relaxed text-white/85">
            {page.about}
          </p>
        )}
        <button type="button" onClick={() => onOpen(item)} className={`${glassButton} mt-6`}>
          Take a look <NextIcon />
        </button>
      </div>
    </section>
  );
}

function GenreTile({
  genre,
  big,
  wide,
  onClick,
}: {
  genre: Genre;
  big: boolean;
  wide: boolean;
  onClick: () => void;
}) {
  const [from, to] = genre.hues;
  return (
    <button
      type="button"
      onClick={onClick}
      className={`lifts focusable-on-art relative overflow-hidden rounded-2xl p-4 text-left text-white ${
        big ? "col-span-2 row-span-2" : wide ? "col-span-2" : ""
      }`}
      style={
        {
          background: `radial-gradient(120% 140% at 100% 0%, hsl(${to} 90% 58%), transparent 62%), linear-gradient(150deg, hsl(${from} 72% 42%), hsl(${from} 70% 17%))`,
          "--glow": `hsl(${from} 90% 55%)`,
        } as CSSProperties
      }
    >
      <span
        className={`title absolute bottom-3 left-4 leading-none ${big ? "text-[2.6rem]" : "text-lg"}`}
      >
        {genre.name}
      </span>
    </button>
  );
}

interface BrowseProps {
  title: string;
  ask: StoreAsk;
  owned: ReadonlySet<string>;
  onOpen: (item: StoreItem) => void;
}

/** Everything of one kind, as far as the store goes. */
export function Browse({ title, ask, owned, onOpen }: BrowseProps) {
  const [freeOnly, setFreeOnly] = useState(false);
  const asked: StoreAsk = ask.kind === "tag" ? { ...ask, free: freeOnly } : ask;
  const list = useShelf(asked);
  return (
    <div className="px-9 pb-32 pt-28">
      <div className="flex flex-wrap items-end gap-6">
        <h1 className="shout page-in text-[clamp(2.8rem,7vw,6rem)] text-ink-1">{title}</h1>
        {ask.kind === "tag" && (
          <button
            type="button"
            aria-pressed={freeOnly}
            onClick={() => {
              play("tap");
              setFreeOnly(!freeOnly);
            }}
            className={`focusable mb-2 rounded-full px-5 py-2.5 text-sm font-semibold ${
              freeOnly ? "bg-accent text-on-accent" : "bg-surface-2 text-ink-1 hover:bg-surface-3"
            }`}
          >
            Only free games
          </button>
        )}
      </div>
      {list.old && (
        <p className="mt-3 text-sm text-ink-2">
          The store can't be reached. This is what it had last time.
        </p>
      )}
      <StoreGrid list={list} owned={owned} onOpen={onOpen} />
    </div>
  );
}

export function StoreGrid({
  list,
  owned,
  onOpen,
}: {
  list: ReturnType<typeof useShelf>;
  owned: ReadonlySet<string>;
  onOpen: (item: StoreItem) => void;
}) {
  return (
    <div className="mt-8">
      <div className="grid grid-cols-[repeat(auto-fill,minmax(17rem,1fr))] gap-x-6 gap-y-9">
        {list.items.map((item) => (
          <StoreTile
            key={item.id}
            item={item}
            onOpen={onOpen}
            owned={item.store === "steam" && owned.has(item.id)}
          />
        ))}
        {list.loading &&
          list.items.length === 0 &&
          Array.from({ length: 12 }, (_, n) => (
            <div key={n} className="loading aspect-[460/215] rounded-card" />
          ))}
      </div>
      {list.problem && !list.off && <Problem text={list.problem} onRetry={list.retry} />}
      {!list.loading && !list.problem && list.items.length === 0 && (
        <p className="text-sm text-ink-2">The store has nothing here right now.</p>
      )}
      {list.more && (
        <button
          type="button"
          onClick={list.loadMore}
          disabled={list.loading}
          className={`${primaryButton} mt-10`}
        >
          {list.loading && <SpinnerIcon />} Show more
        </button>
      )}
    </div>
  );
}

function SwitchedOff({ onSettings }: { onSettings: () => void }) {
  return (
    <div className="flex min-h-[80vh] max-w-2xl flex-col justify-center px-9">
      <h1 className="shout text-[clamp(3rem,8vw,7rem)] text-ink-1">Discover</h1>
      <p className="mt-6 max-w-prose text-[15px] leading-relaxed text-ink-2">
        You switched this off, so ARCFORGE isn't asking any store anything. Turn it on in Settings
        to see what's trending and what's free.
      </p>
      <button type="button" onClick={onSettings} className={`${primaryButton} mt-6 self-start`}>
        Open Settings
      </button>
    </div>
  );
}
