import { useEffect, useState } from "react";
import type { FriendsState } from "../hooks/useFriends";
import { formatElapsed } from "../lib/format";
import { Avatar } from "./Avatar";
import { MicIcon, PhoneIcon } from "./Icons";

const round =
  "focusable-on-art flex h-11 w-11 items-center justify-center rounded-full text-[1.2rem] text-white transition-[filter] hover:brightness-115";

/** The call there is, on every page. */
export function CallCard({ state }: { state: FriendsState }) {
  const { call, voice, all } = state;
  const [, tick] = useState(0);
  const talking = call.phase === "talking";
  useEffect(() => {
    if (!talking) return;
    const timer = window.setInterval(() => tick((n) => n + 1), 1000);
    return () => window.clearInterval(timer);
  }, [talking]);
  if (call.phase === "idle") return null;

  const friend = all?.friends.find((one) => one.id === call.friend);
  const name = friend?.displayName ?? "A friend";
  const ringing = call.phase === "ringing";
  const said = {
    calling: "Calling…",
    ringing: "is calling you",
    connecting: call.since ? "Reconnecting…" : "Connecting…",
    talking: `${formatElapsed(call.since ? Math.round((Date.now() - call.since) / 1000) : 0)}${call.theyMuted ? ", muted" : ""}`,
  }[call.phase];
  return (
    <section
      aria-label={`Call with ${name}`}
      role={ringing ? "alertdialog" : undefined}
      className={`page-in fixed right-6 top-24 z-[65] flex items-center gap-3.5 rounded-[1.6rem] bg-[rgb(22_13_42/0.95)] p-3 pr-3.5 text-white shadow-[0_18px_50px_-12px_rgb(0_0_0/0.8),inset_0_1px_0_rgb(255_255_255/0.1)] backdrop-blur-xl ${ringing ? "ring-2 ring-[#7df6ff]" : ""}`}
    >
      <span
        className={`rounded-full ring-[3px] transition-shadow ${call.theySpeak ? "ring-[#4fe39a]" : "ring-transparent"}`}
        data-speaking={call.theySpeak}
      >
        <Avatar profile={{ displayName: name, username: "", picture: friend?.picture ?? null, since: "" }} className="h-12 w-12" />
      </span>
      <span className="min-w-28 max-w-52">
        <span className="title block truncate text-[15px]">{name}</span>
        <span role="status" className="block text-xs tabular-nums text-[#c9bfe2]">{said}</span>
      </span>
      {ringing ? (
        <>
          <button type="button" aria-label="Answer" title="Answer" onClick={() => void voice.accept()} className={`${round} bg-[#1f9d61]`}>
            <PhoneIcon />
          </button>
          <button type="button" aria-label="Decline" title="Decline" onClick={() => voice.decline()} className={`${round} bg-[#d33a5c]`}>
            <PhoneIcon className="rotate-[135deg]" />
          </button>
        </>
      ) : (
        <>
          <button
            type="button"
            aria-label="Mute"
            aria-pressed={call.muted}
            title={call.muted ? "Unmute" : "Mute"}
            onClick={() => voice.setMuted(!call.muted)}
            className={`${round} ${call.muted ? "bg-[#d33a5c]" : "bg-white/12"} ${call.speaking ? "shadow-[0_0_0_3px_#4fe39a]" : ""}`}
          >
            <MicIcon off={call.muted} />
          </button>
          <button type="button" aria-label="Hang up" title="Hang up" onClick={() => voice.hangUp()} className={`${round} bg-[#d33a5c]`}>
            <PhoneIcon className="rotate-[135deg]" />
          </button>
        </>
      )}
    </section>
  );
}
