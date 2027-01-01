import { useEffect, useRef, useState } from "react";
import type { FormEvent, ReactNode } from "react";
import type { FriendsState } from "../hooks/useFriends";
import { chooseMicrophone, chosenMicrophone, friendsApi } from "../lib/friends";
import type { Friend, Person } from "../lib/friends";
import { errorMessage } from "../lib/types";
import { Meter, microphoneSettings } from "../lib/voice";
import { Avatar } from "./Avatar";
import { Section } from "./Controls";
import { Dialog, dangerButton, ghostButton, inputClass, primaryButton } from "./Dialog";
import { CloseIcon, PhoneIcon, SearchIcon, SpinnerIcon, WarningIcon } from "./Icons";

interface FriendsPageProps {
  state: FriendsState;
  signedIn: boolean;
  onSignIn: () => void;
  onError: (message: string) => void;
}

export function FriendsPage({ state, signedIn, onSignIn, onError }: FriendsPageProps) {
  const { all, problem, change, call, voice } = state;
  const [leaving, setLeaving] = useState<Friend | null>(null);

  if (!signedIn) {
    return (
      <div className="max-w-2xl">
        <Title />
        <p className="mt-5 max-w-prose text-[15px] leading-relaxed text-ink-2">
          Sign in to add friends and talk to them while you play.
        </p>
        <button type="button" onClick={onSignIn} className={`${primaryButton} mt-7`}>
          Sign in
        </button>
      </div>
    );
  }

  const friends = [...(all?.friends ?? [])].sort((a, b) => Number(b.online) - Number(a.online));
  return (
    <div className="max-w-3xl">
      <Title />
      {problem && (
        <p role="alert" className="mt-6 flex items-start gap-3 rounded-2xl bg-surface-2 px-4 py-3 text-sm leading-relaxed text-ink-1">
          <WarningIcon className="mt-0.5 shrink-0 text-warn" />
          <span className="flex-1">{problem}</span>
          <button type="button" onClick={() => void state.refresh()} className="focusable rounded-md font-semibold text-accent">
            Try again
          </button>
        </p>
      )}

      {all && all.askedMe.length > 0 && (
        <ul aria-label="Friend requests" className="mt-7 space-y-2">
          {all.askedMe.map((person) => (
            <Row key={person.id} person={person} note="wants to be your friend">
              <button type="button" className={primaryButton} onClick={() => void change(friendsApi.answer(person.id, true))}>
                Accept
              </button>
              <button type="button" className={ghostButton} onClick={() => void change(friendsApi.answer(person.id, false))}>
                No thanks
              </button>
            </Row>
          ))}
        </ul>
      )}

      <div className="mt-8">
        {!all ? (
          !problem && (
            <p className="flex items-center gap-3 text-sm text-ink-2" role="status">
              <SpinnerIcon className="text-accent" /> Looking for your friends…
            </p>
          )
        ) : friends.length === 0 ? (
          <p className="text-sm text-ink-2">No friends here yet. Find one by their Radium username below.</p>
        ) : (
          <ul aria-label="Your friends" className="divide-y divide-line">
            {friends.map((friend) => (
              <Row
                key={friend.id}
                person={friend}
                online={all.connected ? friend.online : undefined}
                note={!all.connected ? "connecting…" : friend.online ? "online" : "offline"}
              >
                <button
                  type="button"
                  aria-label={`Call ${friend.displayName}`}
                  title={friend.online ? undefined : `${friend.displayName} needs to have Radium open`}
                  disabled={!all.connected || !friend.online || call.phase !== "idle"}
                  onClick={() => void voice.start(friend.id)}
                  className={primaryButton}
                >
                  <PhoneIcon /> Call
                </button>
                <button
                  type="button"
                  aria-label={`Remove ${friend.displayName}`}
                  title="Remove or block"
                  onClick={() => setLeaving(friend)}
                  className="focusable rounded-full p-2.5 text-ink-3 hover:bg-surface-2 hover:text-ink-1"
                >
                  <CloseIcon />
                </button>
              </Row>
            ))}
          </ul>
        )}
      </div>

      <div className="mt-10">
        <Section title="Add a friend" intro="Type the start of their Radium username. They have to say yes first.">
          <Find state={state} onError={onError} />
          {all && all.askedThem.length > 0 && (
            <ul aria-label="Waiting for an answer" className="mt-4 divide-y divide-line">
              {all.askedThem.map((person) => (
                <Row key={person.id} person={person} note="hasn't answered yet">
                  <button type="button" className={ghostButton} onClick={() => void change(friendsApi.remove(person.id))}>
                    Take it back
                  </button>
                </Row>
              ))}
            </ul>
          )}
        </Section>
        <Section
          title="Microphone"
          intro="Headphones are best, so your friend doesn't hear themselves. Your voice goes straight to your friend's PC and is never recorded by Radium's server. That also means your friend's PC can see your internet address, so only add people you trust."
        >
          <Microphone onChosen={() => void voice.changeMicrophone()} onError={onError} />
        </Section>
      </div>

      {leaving && (
        <Dialog
          title={`Remove ${leaving.displayName}?`}
          onClose={() => setLeaving(null)}
          footer={
            <>
              <button type="button" className={ghostButton} onClick={() => setLeaving(null)}>
                Cancel
              </button>
              <button
                type="button"
                className={dangerButton}
                onClick={() => {
                  setLeaving(null);
                  if (call.phase !== "idle" && call.friend === leaving.id) voice.hangUp();
                  void change(friendsApi.block(leaving.id));
                }}
              >
                Block
              </button>
              <button
                type="button"
                className={dangerButton}
                onClick={() => {
                  setLeaving(null);
                  if (call.phase !== "idle" && call.friend === leaving.id) voice.hangUp();
                  void change(friendsApi.remove(leaving.id));
                }}
              >
                Remove
              </button>
            </>
          }
        >
          <p className="text-sm leading-relaxed text-ink-1">
            You won't be able to call each other any more. Someone you remove can ask to be your
            friend again. Someone you block can't, and can't find you either. They aren't told.
          </p>
        </Dialog>
      )}
    </div>
  );
}

const Title = () => <h1 className="shout text-[clamp(2.8rem,7vw,6rem)] text-ink-1">Friends</h1>;

function Row({
  person,
  note,
  online,
  children,
}: {
  person: Person;
  note: string;
  online?: boolean;
  children: ReactNode;
}) {
  return (
    <li className="flex items-center gap-4 py-3">
      <span className="relative shrink-0">
        <Avatar profile={{ ...person, since: "" }} className={`h-12 w-12 ${online === false ? "opacity-55" : ""}`} />
        {online && <span className="absolute bottom-0 right-0 h-3.5 w-3.5 rounded-full bg-[#4fe39a] ring-[3px] ring-surface-0" />}
      </span>
      <span className="min-w-0 flex-1">
        <span className="title block truncate text-[15px] text-ink-1">{person.displayName}</span>
        <span className="block truncate text-xs text-ink-2">
          @{person.username}, {note}
        </span>
      </span>
      <span className="flex shrink-0 items-center gap-2">{children}</span>
    </li>
  );
}

function Find({ state, onError }: { state: FriendsState; onError: (message: string) => void }) {
  const [words, setWords] = useState("");
  const [found, setFound] = useState<Person[] | null>(null);
  const [busy, setBusy] = useState(false);

  const search = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    try {
      setFound(await friendsApi.find(words.toLowerCase()));
    } catch (err) {
      onError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };
  const known = new Set(
    [...(state.all?.friends ?? []), ...(state.all?.askedMe ?? []), ...(state.all?.askedThem ?? [])].map((one) => one.id),
  );
  return (
    <>
      <form onSubmit={(event) => void search(event)} className="flex gap-2">
        <input
          aria-label="Their username"
          placeholder="username"
          value={words}
          maxLength={21}
          spellCheck={false}
          autoComplete="off"
          onChange={(event) => {
            setWords(event.target.value);
            setFound(null);
          }}
          className={inputClass}
        />
        <button type="submit" disabled={busy || words.trim().length < 2} className={ghostButton}>
          <SearchIcon /> Find
        </button>
      </form>
      {found?.length === 0 && <p className="mt-3 text-sm text-ink-2">Nobody has a username that starts like that.</p>}
      {found && found.length > 0 && (
        <ul aria-label="People found" className="mt-3 divide-y divide-line">
          {found.map((person) => (
            <Row key={person.id} person={person} note={known.has(person.id) ? "already on your list" : "on Radium"}>
              {!known.has(person.id) && (
                <button type="button" className={primaryButton} onClick={() => void state.change(friendsApi.ask(person.id))}>
                  Add friend
                </button>
              )}
            </Row>
          ))}
        </ul>
      )}
    </>
  );
}

function Microphone({ onChosen, onError }: { onChosen: () => void; onError: (message: string) => void }) {
  const [list, setList] = useState<MediaDeviceInfo[]>([]);
  const [chosen, setChosen] = useState(chosenMicrophone);
  const [level, setLevel] = useState<number | null>(null);
  const stop = useRef<(() => void) | null>(null);

  const look = () =>
    void navigator.mediaDevices
      ?.enumerateDevices()
      // Without a name it is only a placeholder from before the permission.
      .then((all) => setList(all.filter((one) => one.kind === "audioinput" && one.label && one.deviceId !== "default" && one.deviceId !== "communications")));
  useEffect(() => {
    look();
    navigator.mediaDevices?.addEventListener("devicechange", look);
    return () => {
      navigator.mediaDevices?.removeEventListener("devicechange", look);
      stop.current?.();
    };
  }, []);

  const test = async (id = chosen) => {
    stop.current?.();
    try {
      const stream = await navigator.mediaDevices.getUserMedia(microphoneSettings(id));
      const meter = new Meter(stream);
      const timer = window.setInterval(() => setLevel(Math.min(1, meter.level() * 6)), 60);
      stop.current = () => {
        window.clearInterval(timer);
        meter.close();
        stream.getTracks().forEach((track) => track.stop());
        setLevel(null);
        stop.current = null;
      };
      setLevel(0);
      look();
    } catch (err) {
      const blocked = err instanceof DOMException && err.name === "NotAllowedError";
      onError(
        blocked
          ? "The microphone is blocked. In Windows Settings, open Privacy & security, then Microphone, and let desktop apps use it."
          : "Radium found no microphone. Plug one in and try again.",
      );
    }
  };

  return (
    <div className="flex flex-wrap items-center gap-3">
      <select
        aria-label="Microphone"
        value={list.some((one) => one.deviceId === chosen) ? chosen : ""}
        onChange={(event) => {
          setChosen(event.target.value);
          chooseMicrophone(event.target.value);
          onChosen();
          if (stop.current) void test(event.target.value);
        }}
        className={`${inputClass} w-72!`}
      >
        <option value="">The one Windows uses</option>
        {list.map((one) => (
          <option key={one.deviceId} value={one.deviceId}>
            {one.label}
          </option>
        ))}
      </select>
      <button type="button" className={ghostButton} onClick={() => (stop.current ? stop.current() : void test())}>
        {level === null ? "Test it" : "Stop"}
      </button>
      {level !== null && (
        <div className="flex w-full items-center gap-3 text-sm text-ink-2">
          <div role="meter" aria-label="How loud you are" aria-valuemin={0} aria-valuemax={1} aria-valuenow={Number(level.toFixed(2))} className="h-2 w-72 overflow-hidden rounded-full bg-surface-2">
            <div className="h-full rounded-full bg-[#4fe39a]" style={{ width: `${level * 100}%` }} />
          </div>
          Say something. The bar should move.
        </div>
      )}
    </div>
  );
}
