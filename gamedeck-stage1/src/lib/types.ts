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
}

export interface GameExited {
  gameId: number;
  sessionId: number;
  durationS: number;
  exitCode: number | null;
  endedReason: string;
}

export interface ScanFolder {
  id: number;
  path: string;
  maxDepth: number;
  enabled: boolean;
  addedAt: number;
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
    | "permission_denied"
    | "launch"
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
