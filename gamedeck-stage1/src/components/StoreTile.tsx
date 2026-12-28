import { useEffect, useRef, useState } from "react";
import type { CSSProperties, ReactNode } from "react";
import { steamPage, useSteamPage } from "../hooks/useStore";
import type { StoreList } from "../hooks/useStore";
import { plainCover } from "../lib/colour";
import { STORE_NAMES, formatPrice, hasStarted, until } from "../lib/store";
import type { StoreItem } from "../lib/types";
import { ghostButton } from "./Dialog";
import { BackIcon, CheckIcon, NextIcon, SpinnerIcon } from "./Icons";

/**
 * A game's picture from its store. When the usual address has nothing, Steam is
 * asked where the picture really is; when there is none, the name stands in.
 */
export function StoreArt({
  item,
  shape = "wide",
  className = "",
}: {
  item: StoreItem;
  shape?: "wide" | "tall";
  className?: string;
}) {
  const first = shape === "tall" ? [...item.tall, ...item.wide] : [...item.wide];
  const [extra, setExtra] = useState<string[]>([]);
  const [at, setAt] = useState(0);
  const asked = useRef(false);
  const pictures = [...first, ...extra];

  const next = () => {
    setAt((now) => now + 1);
    if (at + 1 >= pictures.length && item.store === "steam" && !asked.current) {
      asked.current = true;
      steamPage(item.id).then(
        (page) => setExtra([page.header, page.background].filter((url): url is string => Boolean(url))),
        () => undefined,
      );
    }
  };

  return (
    <span
      className={`relative block overflow-hidden ${className}`}
      style={{ background: plainCover(item.title) }}
    >
      {pictures[at] ? (
        <img
          key={pictures[at]}
          src={pictures[at]}
          alt=""
          loading="lazy"
          decoding="async"
          draggable={false}
          onError={next}
          className="fade-in h-full w-full object-cover"
        />
      ) : (
        <span
          aria-hidden="true"
          className="title absolute inset-0 flex items-center justify-center p-4 text-center text-lg leading-tight text-white/90"
        >
          {item.title}
        </span>
      )}
    </span>
  );
}

export function PriceTag({ item }: { item: StoreItem }) {
  if (item.price) {
    const { price } = item;
    return (
      <span className="flex items-center gap-2">
        {price.percentOff > 0 && (
          <span className="rounded-md bg-[#ff4fc3] px-1.5 py-0.5 text-xs font-bold text-[#2a0420]">
            -{price.percentOff}%
          </span>
        )}
        {formatPrice(price)}
      </span>
    );
  }
  if (!item.free) return <>{STORE_NAMES[item.store]}</>;
  if (!hasStarted(item)) return <>Free in {until(item.startsAt)}</>;
  const left = until(item.endsAt);
  return <>{left ? `Free for ${left} more` : `Free on ${STORE_NAMES[item.store]}`}</>;
}

interface StoreTileProps {
  item: StoreItem;
  onOpen: (item: StoreItem) => void;
  /** Already in the library. */
  owned?: boolean;
  /** Its place in a real ranking. */
  rank?: number;
  className?: string;
}

export function StoreTile({ item: listed, onOpen, owned, rank, className = "" }: StoreTileProps) {
  // Steam's lists come without prices. For the few ranked ones it is worth asking.
  const { page } = useSteamPage(rank && listed.store === "steam" ? listed.id : null);
  const item = page ? { ...listed, price: page.price, free: page.free } : listed;
  return (
    <button
      type="button"
      onClick={() => onOpen(listed)}
      aria-label={`Look at ${item.title}`}
      className={`focusable group block rounded-card text-left ${className}`}
    >
      <span className="lifts relative block rounded-card">
        <StoreArt item={item} className="aspect-[460/215] rounded-card" />
        {rank !== undefined && (
          <span
            aria-hidden="true"
            className="shout absolute -bottom-3 -left-1 text-[5.2rem] text-white [-webkit-text-stroke:3px_#0b0616] [paint-order:stroke_fill] [text-shadow:0_6px_26px_rgb(0_0_0/0.55)]"
          >
            {rank}
          </span>
        )}
        {owned && (
          <span className="absolute right-2.5 top-2.5 flex items-center gap-1 rounded-full bg-black/70 px-2.5 py-1 text-xs font-medium text-white">
            <CheckIcon className="text-[#5fe3b0]" /> Yours
          </span>
        )}
      </span>
      <span className={`block truncate text-[15px] font-semibold text-ink-1 ${rank ? "mt-5" : "mt-3"}`}>
        {item.title}
      </span>
      <span className="mt-0.5 block truncate text-[13px] text-ink-2">
        <PriceTag item={item} />
      </span>
    </button>
  );
}

/** A heading with a row that scrolls sideways. */
export function Row({
  title,
  note,
  action,
  children,
  className = "",
}: {
  title: string;
  note?: ReactNode;
  action?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  const row = useRef<HTMLDivElement>(null);
  const [ends, setEnds] = useState({ left: false, right: false });

  const look = () => {
    const el = row.current;
    if (!el) return;
    const next = {
      left: el.scrollLeft > 8,
      right: el.scrollLeft + el.clientWidth < el.scrollWidth - 8,
    };
    setEnds((now) => (now.left === next.left && now.right === next.right ? now : next));
  };
  useEffect(look);

  const by = (direction: number) => () => {
    row.current?.scrollBy({ left: direction * row.current.clientWidth * 0.8, behavior: "smooth" });
  };

  return (
    <section className={className}>
      <div className="mb-1 flex items-end gap-4 px-9">
        <div className="min-w-0 flex-1">
          <h2 className="title text-[1.65rem] leading-tight text-ink-1">{title}</h2>
          {note && <p className="mt-0.5 text-sm text-ink-2">{note}</p>}
        </div>
        {action}
        {(ends.left || ends.right) && (
          <div className="flex gap-1">
            {[
              { label: "Back", direction: -1, on: ends.left, icon: <BackIcon /> },
              { label: "Further", direction: 1, on: ends.right, icon: <NextIcon /> },
            ].map(({ label, direction, on, icon }) => (
              <button
                key={label}
                type="button"
                aria-label={`${label}: ${title}`}
                disabled={!on}
                onClick={by(direction)}
                className="focusable flex h-9 w-9 items-center justify-center rounded-full text-lg text-ink-1 hover:bg-surface-2 disabled:opacity-25"
              >
                {icon}
              </button>
            ))}
          </div>
        )}
      </div>
      {/* Room for a lifted tile, which would otherwise be cut off. */}
      <div ref={row} onScroll={look} className="row scroll-px-9 px-9 pb-5 pt-4">
        {children}
      </div>
    </section>
  );
}

/** A row of a store's games, or what went wrong instead. */
export function StoreRow({
  title,
  note,
  list,
  ranked,
  ownedIds,
  onOpen,
  action,
  style,
}: {
  title: string;
  note?: ReactNode;
  list: StoreList;
  ranked?: boolean;
  ownedIds: ReadonlySet<string>;
  onOpen: (item: StoreItem) => void;
  action?: ReactNode;
  style?: CSSProperties;
}) {
  if (list.off || (!list.loading && !list.problem && list.items.length === 0)) return null;
  return (
    <div className="mt-11" style={style}>
      <Row
        title={title}
        note={list.old ? "The store can't be reached. This is what it had last time." : note}
        action={action}
      >
        {list.problem ? (
          <Problem text={list.problem} onRetry={list.retry} />
        ) : list.loading && list.items.length === 0 ? (
          [0, 1, 2, 3, 4].map((n) => (
            <div key={n} className="w-[19rem]">
              <div className="loading aspect-[460/215] rounded-card" />
              <div className="loading mt-3 h-4 w-2/3 rounded" />
            </div>
          ))
        ) : (
          list.items.slice(0, ranked ? 10 : 24).map((item, at) => (
            <StoreTile
              key={item.id}
              item={item}
              onOpen={onOpen}
              rank={ranked ? at + 1 : undefined}
              owned={item.store === "steam" && ownedIds.has(item.id)}
              className="w-[19rem]"
            />
          ))
        )}
      </Row>
    </div>
  );
}

export function Problem({ text, onRetry }: { text: string; onRetry: () => void }) {
  return (
    <div role="status" className="flex flex-wrap items-center gap-4 py-3 text-sm text-ink-2">
      <span className="max-w-prose">{text}</span>
      <button type="button" onClick={onRetry} className={ghostButton}>
        Try again
      </button>
    </div>
  );
}

export function Loading({ text }: { text: string }) {
  return (
    <p role="status" className="flex items-center gap-2.5 text-sm text-ink-2">
      <SpinnerIcon className="text-accent" /> {text}
    </p>
  );
}
