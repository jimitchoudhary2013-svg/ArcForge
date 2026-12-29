/** Mirrors `models::GameExecutable` in the Rust backend. */
export interface GameExecutable {
  id: number;
  gameId: number;
  path: string;
  fileSize: number | null;
  rankScore: number;
  rankReason: string;
  detectedBy: string;
}

/** Mirrors `models::GameView` (a `Game` row, flattened, plus its relations). */
export interface GameView {
  id: number;
  title: string;
  sortTitle: string;
  source: string;
  sourceAppId: string | null;
  installPath: string | null;
  installSize: number | null;
  primaryExeId: number | null;
  launchArgs: string;
  workingDir: string | null;
  runAsAdmin: boolean;
  preLaunchCmd: string | null;
  postExitCmd: string | null;
  coverPath: string | null;
  heroPath: string | null;
  hidden: boolean;
  lastPlayedAt: number | null;
  launchCount: number;
  addedAt: number;
  updatedAt: number;

  executables: GameExecutable[];
  tags: string[];
  playtimeS: number;
  sessionCount: number;
  primaryExePath: string | null;
  exeExists: boolean;
  /** Can Play work right now? */
  ready: boolean;
  /** The launcher that starts it, by name. Null when Galideck runs the file. */
  startsWith: string | null;
  /** The user chose to skip that launcher and run the file. */
  startDirectly: boolean;
  iconPath: string | null;
  /** Offered to Moonlight through Sunshine on this PC. */
  inSunshine: boolean;
}

export interface NewGame {
  title?: string;
  exePath: string;
  launchArgs?: string;
  workingDir?: string;
  runAsAdmin?: boolean;
  source?: string;
}

export interface GameUpdate {
  title?: string;
  launchArgs?: string;
  workingDir?: string;
  runAsAdmin?: boolean;
  preLaunchCmd?: string;
  postExitCmd?: string;
  coverPath?: string;
  heroPath?: string;
  hidden?: boolean;
  primaryExeId?: number;
  tags?: string[];
}

export interface RunningGame {
  gameId: number;
  title: string;
  sessionId: number;
  startedAt: number;
  exePath: string;
  /**
   * Nothing is running right now, but a launcher may be about to start the real
   * game. Shown as not running, so Play is available again straight away.
   */
  waiting: boolean;
  /** Its launcher was asked for it a moment ago. The game is not there yet. */
  starting: boolean;
}

export interface GameExited {
  gameId: number;
  sessionId: number;
  durationS: number;
  exitCode: number | null;
  endedReason: "exited" | "started_again" | "force_quit" | "never_started";
}

export interface ScanFolder {
  id: number;
  path: string;
  maxDepth: number;
  enabled: boolean;
  addedAt: number;
}

/** Mirrors `library::Progress`: the search for games in the background. */
export interface SearchProgress {
  running: boolean;
  label: string;
  done: number;
  /** 0 when it cannot be known. */
  total: number;
}

/** Mirrors `library::Report`. */
export interface SearchReport {
  added: number;
  returned: number;
  gone: number;
  problems: string[];
  stopped: boolean;
}

export interface Launcher {
  id: string;
  name: string;
  installed: boolean;
  /** Its games are added automatically. */
  included: boolean;
  iconPath: string | null;
}

/** Mirrors `streaming::Status`. */
export interface StreamingStatus {
  sunshine: SunshineStatus | null;
  moonlightInstalled: boolean;
}

export interface SunshineStatus {
  running: boolean;
  webPage: string;
  signedInAs: string | null;
  problem: string | null;
  automatic: boolean;
  listed: number;
  /** Changes that wait for the user, because saving them needs administrator rights. */
  waiting: number;
  needsRestart: boolean;
  streamingNow: boolean;
}

// Discover. Mirrors `shop` in the Rust backend.

export interface StorePrice {
  cents: number;
  wasCents: number;
  percentOff: number;
  currency: string;
}

export interface StoreItem {
  store: "steam" | "epic" | "gog";
  id: string;
  title: string;
  /** Best first; the next one is tried when a picture is not there. */
  wide: string[];
  tall: string[];
  /** Null when the store did not say, which is not the same as free. */
  price: StorePrice | null;
  free: boolean;
  about: string | null;
  startsAt: string | null;
  endsAt: string | null;
  url: string;
}

export interface StoreShelf {
  items: StoreItem[];
  more: boolean;
  /** The store could not be reached: this is what it said last time. */
  old: boolean;
}

export type StoreAsk =
  | { kind: "trending" }
  | { kind: "new" }
  | { kind: "sale" }
  | { kind: "free" }
  | { kind: "demos" }
  | { kind: "epicFree" }
  | { kind: "gogFree" }
  | { kind: "tag"; id: number; free: boolean }
  | { kind: "search"; words: string };

export interface StoreNeed {
  what: string;
  value: string;
}

export interface StorePage {
  id: string;
  title: string;
  about: string;
  header: string | null;
  background: string | null;
  screenshots: { small: string; large: string }[];
  genres: string[];
  features: string[];
  developers: string[];
  publishers: string[];
  released: string | null;
  comingSoon: boolean;
  free: boolean;
  price: StorePrice | null;
  runsOnWindows: boolean;
  minimum: StoreNeed[];
  recommended: StoreNeed[];
  kind: string;
  url: string;
}

export interface ThisPc {
  memoryGb: number | null;
  freeGb: number | null;
  drive: string | null;
  processor: string | null;
}

// Mirrors `downloads`: only what Steam's own files say.

export type DownloadState =
  | "askingInSteam"
  | "notStarted"
  | "waiting"
  | "downloading"
  | "paused"
  | "finishing"
  | "installed";

export interface Download {
  appId: string;
  title: string;
  state: DownloadState;
  update: boolean;
  done: number;
  /** 0 while Steam has not said how much there is. */
  total: number;
  problem: number | null;
  askedHere: boolean;
}

export interface Downloads {
  steamInstalled: boolean;
  downloads: Download[];
}

/** The person's own account. Tokens never come along. */
export interface AccountStatus {
  signedIn: boolean;
  /** Signed in, but the server can't be reached to check. */
  offline: boolean;
  /** There was a sign-in, and the server ended it. */
  ended: boolean;
  email: string | null;
  suggestedName: string | null;
  hasGooglePicture: boolean;
  profile: Profile | null;
}

export interface Profile {
  username: string;
  displayName: string;
  picture: string | null;
  since: string;
}

/** Shape every rejected command carries. */
export interface BackendError {
  kind:
    | "database"
    | "io"
    | "json"
    | "tauri"
    | "user"
    | "missing_exe"
    | "not_installed"
    | "permission_denied"
    | "launch"
    | "sunshine"
    | "unknown_game"
    | "no_steam"
    | "discover_off"
    | "already_running"
    | "account"
    | "signed_out"
    | "sign_in_cancelled";
  message: string;
}

export function isBackendError(value: unknown): value is BackendError {
  return (
    typeof value === "object" &&
    value !== null &&
    "kind" in value &&
    "message" in value
  );
}

export function errorMessage(value: unknown): string {
  if (isBackendError(value)) return value.message;
  if (value instanceof Error) return value.message;
  return String(value);
}
