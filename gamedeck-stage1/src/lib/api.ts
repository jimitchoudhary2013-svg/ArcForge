import { invoke } from "@tauri-apps/api/core";
import type {
  GameUpdate,
  GameView,
  NewGame,
  RunningGame,
  ScanFolder,
} from "./types";

/**
 * The entire backend surface. Nothing else in the frontend calls `invoke`, so
 * the set of things the UI can ask the OS to do is this list and no more.
 */
export const api = {
  listGames: (includeHidden = false) =>
    invoke<GameView[]>("list_games", { includeHidden }),

  getGame: (gameId: number) => invoke<GameView>("get_game", { gameId }),

  addGame: (game: NewGame) => invoke<GameView>("add_game", { game }),

  updateGame: (gameId: number, patch: GameUpdate) =>
    invoke<GameView>("update_game", { gameId, patch }),

  /** Points a game at a different file, for when it was moved or reinstalled. */
  setExecutable: (gameId: number, exePath: string) =>
    invoke<GameView>("set_executable", { gameId, exePath }),

  deleteGame: (gameId: number) => invoke<void>("delete_game", { gameId }),

  listTags: () => invoke<string[]>("list_tags"),

  getSettings: () => invoke<Record<string, string>>("get_settings"),

  setSetting: (key: string, value: string) =>
    invoke<void>("set_setting", { key, value }),

  listScanFolders: () => invoke<ScanFolder[]>("list_scan_folders"),

  addScanFolder: (path: string, maxDepth?: number) =>
    invoke<ScanFolder[]>("add_scan_folder", { path, maxDepth }),

  removeScanFolder: (folderId: number) =>
    invoke<ScanFolder[]>("remove_scan_folder", { folderId }),

  runningGames: () => invoke<RunningGame[]>("running_games"),

  launchGame: (gameId: number) => invoke<RunningGame>("launch_game", { gameId }),

  forceQuit: (gameId: number) => invoke<void>("force_quit", { gameId }),

  openInstallFolder: (gameId: number) =>
    invoke<void>("open_install_folder", { gameId }),

  /** Hide the window and quit once the last game ends. */
  closeWhenGamesEnd: () => invoke<void>("close_when_games_end"),

  cancelClose: () => invoke<void>("cancel_close"),

  quitNow: () => invoke<void>("quit_now"),
};
