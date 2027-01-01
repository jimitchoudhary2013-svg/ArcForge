import { convertFileSrc, invoke } from "@tauri-apps/api/core";

export interface Clip {
  id: string;
  path: string;
  name: string;
  game: string;
  /** Seconds since 1970. */
  created: number;
  seconds: number;
  width: number;
  height: number;
  size: number;
  favourite: boolean;
}

export interface ClipSettings {
  on: boolean;
  seconds: number;
  /** Height of the video, or 0 to keep the screen's. */
  height: number;
  fps: number;
  sound: boolean;
  hotkey: string;
  limitGb: number;
  folder: string;
  /** Only handed back; Rust looks after it. */
  revision: number;
}

export type ClipStatus =
  | { state: "off" }
  | { state: "waiting" }
  | { state: "starting"; game: string }
  | {
      state: "recording";
      game: string;
      width: number;
      height: number;
      fps: number;
      encoder: string;
      hardware: boolean;
      sound: boolean;
      soundProblem: string | null;
    }
  | { state: "problem"; message: string };

export interface ClipsOverview {
  supported: boolean;
  settings: ClipSettings;
  status: ClipStatus;
  hotkeyTaken: boolean;
  folder: string;
  used: number;
  clips: Clip[];
}

export const clipsApi = {
  overview: () => invoke<ClipsOverview>("clips_overview"),
  change: (settings: ClipSettings) =>
    invoke<ClipsOverview>("clips_change_settings", { settings }),
  rename: (id: string, name: string) => invoke<ClipsOverview>("clip_rename", { id, name }),
  favourite: (id: string, favourite: boolean) =>
    invoke<ClipsOverview>("clip_favourite", { id, favourite }),
  remove: (id: string) => invoke<ClipsOverview>("clip_delete", { id }),
  show: (id: string) => invoke<void>("clip_show", { id }),
  saveNow: () => invoke<void>("clip_save_now"),
  report: () => invoke<string>("clips_report"),
  openFolder: () => invoke<void>("clips_open_folder"),
};

export const clipSource = (clip: Clip) => convertFileSrc(clip.path);
