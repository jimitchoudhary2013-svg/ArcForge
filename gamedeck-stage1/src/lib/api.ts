import { invoke } from "@tauri-apps/api/core";
import type {
  AccountStatus,
  Downloads,
  GameUpdate,
  GameView,
  Launcher,
  NewGame,
  RunningGame,
  ScanFolder,
  SearchProgress,
  SearchReport,
  StoreAsk,
  StorePage,
  StoreShelf,
  StreamingStatus,
  ThisPc,
} from "./types";

/** The yes/no settings the window may change directly. */
export type Switch =
  | "find_games_automatically"
  | "download_covers"
  | "close_to_tray"
  | "discover_online";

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

  /** A picture file on this PC, or "" to go back to none. */
  setCover: (gameId: number, picture: string) =>
    invoke<GameView>("set_cover", { gameId, picture }),

  /** Skip the game's launcher and run its own file. */
  setStartDirectly: (gameId: number, direct: boolean) =>
    invoke<GameView>("set_start_directly", { gameId, direct }),

  deleteGame: (gameId: number) => invoke<void>("delete_game", { gameId }),

  listTags: () => invoke<string[]>("list_tags"),

  getSettings: () => invoke<Record<string, string>>("get_settings"),

  setSwitch: (key: Switch, on: boolean) =>
    invoke<void>("set_setting", { key, value: on ? "1" : "0" }),

  startsWithWindows: () => invoke<boolean>("starts_with_windows"),

  startWithWindows: (on: boolean) => invoke<boolean>("start_with_windows", { on }),

  // Finding games

  findGames: () => invoke<SearchReport>("find_games"),

  stopFinding: () => invoke<void>("stop_finding"),

  findingProgress: () => invoke<SearchProgress>("finding_progress"),

  listLaunchers: () => invoke<Launcher[]>("list_launchers"),

  includeLauncher: (launcherId: string, included: boolean) =>
    invoke<Launcher[]>("include_launcher", { launcherId, included }),

  openLauncher: (launcherId: string) => invoke<void>("open_launcher", { launcherId }),

  listScanFolders: () => invoke<ScanFolder[]>("list_scan_folders"),

  addScanFolder: (path: string, maxDepth?: number) =>
    invoke<ScanFolder[]>("add_scan_folder", { path, maxDepth }),

  gamesInScanFolder: (folderId: number) =>
    invoke<number>("games_in_scan_folder", { folderId }),

  removeScanFolder: (folderId: number, removeGames: boolean) =>
    invoke<ScanFolder[]>("remove_scan_folder", { folderId, removeGames }),

  gamesInAllFolders: () => invoke<number>("games_in_all_folders"),

  removeAllFolderGames: () => invoke<ScanFolder[]>("remove_all_folder_games"),

  suggestedFolders: () => invoke<string[]>("suggested_folders"),

  removedGameCount: () => invoke<number>("removed_game_count"),

  restoreRemovedGames: () => invoke<void>("restore_removed_games"),

  // Playing

  runningGames: () => invoke<RunningGame[]>("running_games"),

  launchGame: (gameId: number) => invoke<RunningGame>("launch_game", { gameId }),

  forceQuit: (gameId: number) => invoke<void>("force_quit", { gameId }),

  openInstallFolder: (gameId: number) =>
    invoke<void>("open_install_folder", { gameId }),

  // Discover

  storeShelf: (ask: StoreAsk, page = 0) => invoke<StoreShelf>("store_shelf", { ask, page }),

  storePage: (appId: string) => invoke<StorePage>("store_page", { appId }),

  thisPc: () => invoke<ThisPc>("this_pc"),

  /** Only Steam's, Epic's and GOG's own store pages. */
  openStorePage: (url: string) => invoke<void>("open_store_page", { url }),

  /** The official download page of Steam, Epic or GOG. */
  getLauncher: (launcherId: string) => invoke<void>("get_launcher", { launcherId }),

  // Downloads

  /** Steam takes over from here: it asks where, checks the account and downloads. */
  installFromSteam: (appId: string, title: string) =>
    invoke<Downloads>("install_from_steam", { appId, title }),

  listDownloads: () => invoke<Downloads>("list_downloads"),

  forgetDownload: (appId: string) => invoke<Downloads>("forget_download", { appId }),

  openSteamDownloads: () => invoke<void>("open_steam_downloads"),

  steamAction: (gameId: number, action: "store" | "check" | "uninstall") =>
    invoke<void>("steam_action", { gameId, action }),

  // Account

  accountStatus: () => invoke<AccountStatus>("account_status"),

  /** Opens Google in the browser. Resolves once the person is back from there. */
  signIn: () => invoke<AccountStatus>("sign_in"),

  openSignInPage: () => invoke<void>("open_sign_in_page"),

  cancelSignIn: () => invoke<void>("cancel_sign_in"),

  signOut: (everywhere: boolean) => invoke<AccountStatus>("sign_out", { everywhere }),

  createProfile: (username: string, displayName: string, oldEnough: boolean) =>
    invoke<AccountStatus>("create_profile", { username, displayName, oldEnough }),

  renameProfile: (displayName: string) =>
    invoke<AccountStatus>("rename_profile", { displayName }),

  /** A picture file on this PC. */
  setProfilePicture: (picture: string) =>
    invoke<AccountStatus>("set_profile_picture", { picture }),

  useGooglePicture: () => invoke<AccountStatus>("use_google_picture"),

  removeProfilePicture: () => invoke<AccountStatus>("remove_profile_picture"),

  // Streaming

  streamingStatus: () => invoke<StreamingStatus>("streaming_status"),

  signInToSunshine: (username: string, password: string) =>
    invoke<StreamingStatus>("sign_in_to_sunshine", { username, password }),

  signOutOfSunshine: () => invoke<StreamingStatus>("sign_out_of_sunshine"),

  setSunshineAutomatic: (on: boolean) =>
    invoke<StreamingStatus>("set_sunshine_automatic", { on }),

  setStreamed: (gameId: number, streamed: boolean) =>
    invoke<StreamingStatus>("set_streamed", { gameId, streamed }),

  /** Saves waiting changes. Windows may ask for administrator rights. */
  updateSunshine: () => invoke<StreamingStatus>("update_sunshine"),

  /** Ends any stream in progress, so ask first. */
  restartSunshine: () => invoke<StreamingStatus>("restart_sunshine"),

  openSunshine: () => invoke<void>("open_sunshine"),

  openMoonlight: () => invoke<void>("open_moonlight"),

  // Closing

  /** Hide the window and quit once the last game ends. */
  closeWhenGamesEnd: () => invoke<void>("close_when_games_end"),

  cancelClose: () => invoke<void>("cancel_close"),

  quitNow: () => invoke<void>("quit_now"),
};
