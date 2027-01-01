import { invoke } from "@tauri-apps/api/core";
import type { End, Note } from "./voice";

export interface Person {
  id: string;
  username: string;
  displayName: string;
  picture: string | null;
}

export interface Friend extends Person {
  online: boolean;
}

export interface Friends {
  friends: Friend[];
  askedMe: Person[];
  askedThem: Person[];
  /** Without it nobody can be called, and who is online isn't known. */
  connected: boolean;
}

export const friendsApi = {
  list: () => invoke<Friends>("list_friends"),
  find: (words: string) => invoke<Person[]>("find_people", { words }),
  /** True when they are friends right away. */
  ask: (who: string) => invoke<boolean>("ask_to_be_friends", { who }),
  answer: (who: string, yes: boolean) => invoke<void>("answer_friend", { who, yes }),
  remove: (who: string) => invoke<void>("remove_friend", { who }),
  block: (who: string) => invoke<void>("block_person", { who }),
  passNote: (friend: string, note: Note) => invoke<void>("pass_call_note", { friend, note }),
  someoneIsCalling: () => invoke<void>("someone_is_calling"),
};

const MICROPHONE = "radium.microphone";

export function chosenMicrophone(): string {
  try {
    return localStorage.getItem(MICROPHONE) ?? "";
  } catch {
    return "";
  }
}

export function chooseMicrophone(id: string): void {
  try {
    localStorage.setItem(MICROPHONE, id);
  } catch {
    // Windows' own choice, then.
  }
}

/** What to say when a call ends, or null when the person knows already. */
export function endedBecause(reason: End, name: string): { text: string; bad: boolean } | null {
  switch (reason) {
    case "over":
      return null;
    case "no-answer":
      return { text: `${name} didn't answer.`, bad: false };
    case "missed":
      return { text: `You missed a call from ${name}.`, bad: false };
    case "declined":
      return { text: `${name} can't talk right now.`, bad: false };
    case "busy":
      return { text: `${name} is in another call.`, bad: false };
    case "no-microphone":
      return { text: "Radium found no microphone. Plug one in, then call again.", bad: true };
    case "microphone-blocked":
      return {
        text: "Windows or Radium's permission prompt blocked the microphone. In Windows Settings, open Privacy & security, then Microphone, and let desktop apps use it.",
        bad: true,
      };
    case "no-connection":
      return {
        text: `Your PC and ${name}'s couldn't reach each other. One of the two networks blocks direct calls. Another Wi-Fi or a phone hotspot may work.`,
        bad: true,
      };
    case "lost":
      return { text: `The connection to ${name} was lost.`, bad: true };
    case "not-sent":
      return { text: "The call couldn't be set up. Check your internet connection.", bad: true };
  }
}
