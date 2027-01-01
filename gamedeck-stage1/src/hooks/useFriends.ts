import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { play, ringOnce } from "../lib/sound";
import { chosenMicrophone, endedBecause, friendsApi } from "../lib/friends";
import type { Friends } from "../lib/friends";
import { errorMessage } from "../lib/types";
import { Voice } from "../lib/voice";
import type { Call, Note } from "../lib/voice";

interface CallNote {
  friend: string;
  mine: boolean;
  note: Note;
}

/** Friends, and the one call there can be at a time. */
export function useFriends(
  /** Signed in, with a profile. */
  active: boolean,
  onError: (message: string) => void,
  onNotice: (message: string) => void,
) {
  const [all, setAll] = useState<Friends | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [call, setCall] = useState<Call>({ phase: "idle" });
  const latest = useRef({ all, onError, onNotice });
  latest.current = { all, onError, onNotice };

  const nameOf = (id: string) =>
    latest.current.all?.friends.find((one) => one.id === id)?.displayName ?? "Your friend";

  const [voice] = useState(
    () =>
      new Voice({
        send: friendsApi.passNote,
        onChange: setCall,
        microphone: chosenMicrophone,
        onEnd: (friend, reason) => {
          play("hangup");
          const said = endedBecause(reason, nameOf(friend));
          if (said) latest.current[said.bad ? "onError" : "onNotice"](said.text);
        },
      }),
  );

  const refresh = useCallback(async () => {
    try {
      setAll(await friendsApi.list());
      setProblem(null);
    } catch (err) {
      setProblem(errorMessage(err));
    }
  }, []);

  useEffect(() => {
    if (!active) {
      voice.hangUp();
      setAll(null);
      return;
    }
    void refresh();
    // They come in bursts when the line opens.
    let soon: number | undefined;
    const listeners = [
      listen("friends-changed", () => {
        window.clearTimeout(soon);
        soon = window.setTimeout(() => void refresh(), 200);
      }),
      listen<CallNote>("call-note", ({ payload: { friend, note, mine } }) => {
        voice.receive(friend, note, mine).catch((err) => {
          console.warn("a call note could not be used", err);
        });
      }),
    ];
    return () => {
      window.clearTimeout(soon);
      listeners.forEach((one) => void one.then((stop) => stop()));
    };
  }, [active, refresh, voice]);

  // Ring until somebody does something about it.
  const { phase } = call;
  useEffect(() => {
    if (phase !== "ringing" && phase !== "calling") return;
    if (phase === "ringing") void friendsApi.someoneIsCalling().catch(() => undefined);
    const ring = () => ringOnce(phase === "ringing");
    ring();
    const again = window.setInterval(ring, phase === "ringing" ? 2200 : 3200);
    return () => window.clearInterval(again);
  }, [phase]);

  useEffect(() => {
    if (phase === "talking") play("done");
  }, [phase]);

  /** Runs one change, then looks at what came of it. */
  const change = useCallback(
    async <T>(action: Promise<T>): Promise<T | null> => {
      try {
        const answer = await action;
        await refresh();
        return answer;
      } catch (err) {
        latest.current.onError(errorMessage(err));
        return null;
      }
    },
    [refresh],
  );

  return { all, problem, call, voice, refresh, change };
}

export type FriendsState = ReturnType<typeof useFriends>;
