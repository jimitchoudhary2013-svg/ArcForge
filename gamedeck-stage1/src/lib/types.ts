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
  /** The launcher that starts it, by name. Null when GameDeck runs the file. */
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
    | "already_running";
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
