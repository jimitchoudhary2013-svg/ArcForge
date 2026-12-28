import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { formatLastPlayed, formatPlaytime, formatSize } from "../lib/format";
import type { GameUpdate, GameView } from "../lib/types";
import { isAway, isFavorite, isFromLauncher, ownTags, withFavorite } from "../lib/views";
import { Switch } from "./Controls";
import {
  Dialog,
  Field,
  dangerButton,
  ghostButton,
  inputClass,
  primaryButton,
} from "./Dialog";
import { Cover } from "./GameCard";
import { FolderIcon, PictureIcon, TrashIcon } from "./Icons";

export const PICTURES = ["jpg", "jpeg", "png", "webp"];

interface GameDetailsDialogProps {
  game: GameView;
  isRunning: boolean;
  /** Sunshine is on this PC, so a game can be offered to Moonlight. */
  canStream: boolean;
  onClose: () => void;
  /**
   * These resolve false on failure, and the dialog stays open. Switches take
   * effect at once; what is typed waits for "Save changes".
   */
  onSave: (gameId: number, patch: GameUpdate) => Promise<boolean>;
  onLocate: (gameId: number, exePath: string) => Promise<boolean>;
  onCover: (gameId: number, picture: string) => Promise<boolean>;
  onStartDirectly: (gameId: number, direct: boolean) => Promise<boolean>;
  onStream: (gameId: number, streamed: boolean) => Promise<boolean>;
  onDelete: (gameId: number) => Promise<boolean>;
  onOpenFolder: (gameId: number) => Promise<boolean>;
}

export function GameDetailsDialog({
  game,
  isRunning,
  canStream,
  onClose,
  onSave,
  onLocate,
  onCover,
  onStartDirectly,
  onStream,
  onDelete,
  onOpenFolder,
}: GameDetailsDialogProps) {
  const [title, setTitle] = useState(game.title);
  const [launchArgs, setLaunchArgs] = useState(game.launchArgs);
  const [workingDir, setWorkingDir] = useState(game.workingDir ?? "");
  const [tags, setTags] = useState(ownTags(game).join(", "));
  const [primaryExeId, setPrimaryExeId] = useState(game.primaryExeId ?? 0);
  const [preLaunchCmd, setPreLaunchCmd] = useState(game.preLaunchCmd ?? "");
  const [postExitCmd, setPostExitCmd] = useState(game.postExitCmd ?? "");
  const [streamed, setStreamed] = useState(game.inSunshine);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [busy, setBusy] = useState(false);

  /** The launcher that starts it, unless the user chose to skip that. */
  const launcher = game.startDirectly ? null : game.startsWith;
  const away = isAway(game);
  const fileMissing = !away && !game.ready;

  const save = async () => {
    setBusy(true);
    const patch: GameUpdate = {
      title,
      launchArgs,
      workingDir,
      preLaunchCmd,
      postExitCmd,
      tags: withFavorite(
        tags
          .split(",")
          .map((tag) => tag.trim())
          .filter(Boolean),
        isFavorite(game),
      ),
    };
    if (primaryExeId) patch.primaryExeId = primaryExeId;
    const saved = await onSave(game.id, patch);
    setBusy(false);
    if (saved) onClose();
  };

  const locate = async () => {
    const picked = await open({
      multiple: false,
      directory: false,
      title: `Locate ${game.title}`,
      filters: [{ name: "Programs", extensions: ["exe", "bat", "cmd"] }],
    });
    if (typeof picked === "string") await onLocate(game.id, picked);
  };

  const pickCover = async () => {
    const picked = await open({
      multiple: false,
      directory: false,
      title: `Choose a cover for ${game.title}`,
      filters: [{ name: "Pictures", extensions: PICTURES }],
    });
    if (typeof picked === "string") await onCover(game.id, picked);
  };

  const remove = async () => {
    if (await onDelete(game.id)) onClose();
  };

  const stream = async (on: boolean) => {
    setStreamed(on);
    if (!(await onStream(game.id, on))) setStreamed(!on);
  };

  // Locating a file changes the choice outside this form; follow it.
  useEffect(() => {
    setPrimaryExeId(game.primaryExeId ?? 0);
  }, [game.primaryExeId]);

  const pickWorkingDir = async () => {
    const picked = await open({ multiple: false, directory: true });
    if (typeof picked === "string") setWorkingDir(picked);
  };

  return (
    <Dialog
      wide
      title={game.title}
      description={
        game.sessionCount === 0
          ? game.lastPlayedAt === null
            ? "Not played yet"
            : `Last played ${formatLastPlayed(game.lastPlayedAt).toLowerCase()}`
          : `${formatPlaytime(game.playtimeS)} played over ${game.sessionCount} ${
              game.sessionCount === 1 ? "session" : "sessions"
            }`
      }
      onClose={onClose}
      footer={
        confirmDelete ? (
          <>
            <span className="min-w-48 flex-1 self-center text-sm text-ink-2">
              Remove it with its playtime? The game itself stays on your PC.
              {isFromLauncher(game) && " It won't be added again."}
            </span>
            <button type="button" className={ghostButton} onClick={() => setConfirmDelete(false)}>
              Keep
            </button>
            <button type="button" className={dangerButton} onClick={() => void remove()}>
              Remove
            </button>
          </>
        ) : (
          <>
            <button
              type="button"
              className={`${dangerButton} mr-auto`}
              onClick={() => setConfirmDelete(true)}
              disabled={isRunning}
              title={isRunning ? "Stop the game first" : undefined}
            >
              <TrashIcon /> Remove
            </button>
            <button type="button" className={ghostButton} onClick={onClose}>
              Cancel
            </button>
            <button type="submit" form="game-details" className={primaryButton} disabled={busy}>
              {busy ? "Saving…" : "Save changes"}
            </button>
          </>
        )
      }
    >
      <div className="flex flex-col gap-6 sm:flex-row">
        <div className="w-40 shrink-0">
          <div className="aspect-[2/3] overflow-hidden rounded-card">
            <Cover game={game} />
          </div>
          <button
            type="button"
            onClick={() => void pickCover()}
            className={`${ghostButton} mt-3 w-full justify-center`}
          >
            <PictureIcon /> Change cover
          </button>
          {game.coverPath && (
            <button
              type="button"
              onClick={() => void onCover(game.id, "")}
              className="focusable mt-2 w-full rounded-md py-1 text-xs text-ink-2 hover:text-ink-1"
            >
              Remove cover
            </button>
          )}
        </div>

        <form
          id="game-details"
          className="min-w-0 flex-1"
          onSubmit={(event) => {
            event.preventDefault();
            if (!busy) void save();
          }}
        >
          {away && (
            <Alert>
              This game isn't installed. Install it again in {game.startsWith ?? "its launcher"} and
              it will be ready here too, with your playtime.
            </Alert>
          )}
          {fileMissing && (
            <Alert>
              This game's file is missing. It may have been uninstalled or moved, or its drive is
              not connected.
              <button
                type="button"
                onClick={() => void locate()}
                className={`${ghostButton} mt-2.5`}
              >
                <FolderIcon /> Locate the game
              </button>
            </Alert>
          )}

          <Field label="Title">
            <input
              value={title}
              onChange={(event) => setTitle(event.target.value)}
              className={inputClass}
            />
          </Field>
          <Field label="Tags" hint="Separate them with commas. You can search for them.">
            <input
              value={tags}
              onChange={(event) => setTags(event.target.value)}
              placeholder="co-op, couch, backlog"
              className={inputClass}
            />
          </Field>

          <div className="divide-y divide-line border-y border-line">
            {canStream && (
              <Switch
                label="Show in Moonlight"
                hint="Lets you start it from your TV or phone."
                checked={streamed}
                onChange={(on) => void stream(on)}
              />
            )}
            {game.startsWith && (
              <Switch
                label={`Start without ${game.startsWith}`}
                hint={`Runs the game's own file. Some games open ${game.startsWith} anyway, or refuse to start without it.`}
                checked={game.startDirectly}
                disabled={isRunning || game.executables.length === 0}
                onChange={(on) => void onStartDirectly(game.id, on)}
              />
            )}
            <Switch
              label="Hide from the library"
              checked={game.hidden}
              onChange={(hidden) => void onSave(game.id, { hidden })}
            />
          </div>

          <dl className="my-5 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
            {game.installPath && (
              <>
                <dt className="text-ink-2">Folder</dt>
                <dd className="flex min-w-0 items-center gap-2 text-ink-1">
                  <span className="truncate" title={game.installPath}>
                    {game.installPath}
                  </span>
                  <button
                    type="button"
                    onClick={() => void onOpenFolder(game.id)}
                    className="focusable shrink-0 rounded font-medium text-accent underline underline-offset-2"
                  >
                    Open
                  </button>
                </dd>
              </>
            )}
            {game.installSize !== null && (
              <>
                <dt className="text-ink-2">Size</dt>
                <dd className="text-ink-1">{formatSize(game.installSize)}</dd>
              </>
            )}
          </dl>

          {launcher ? (
            <p className="text-sm leading-relaxed text-ink-2">
              {launcher} starts this game, so its launch options are set there.
            </p>
          ) : (
            <>
              {game.executables.length > 1 && (
                <Field
                  label="File to start"
                  hint={game.executables.find((exe) => exe.id === primaryExeId)?.rankReason}
                >
                  <select
                    value={primaryExeId}
                    onChange={(event) => setPrimaryExeId(Number(event.target.value))}
                    className={`${inputClass} select`}
                  >
                    {game.executables.map((exe) => (
                      <option key={exe.id} value={exe.id}>
                        {shorten(exe.path, game.installPath)}
                        {exe.fileSize ? ` (${formatSize(exe.fileSize)})` : ""}
                      </option>
                    ))}
                  </select>
                </Field>
              )}
              {game.exeExists && (
                <button
                  type="button"
                  onClick={() => void locate()}
                  disabled={isRunning}
                  className={ghostButton}
                >
                  <FolderIcon /> Use a different file
                </button>
              )}
            </>
          )}

          <details className="mt-5">
            <summary className="focusable mb-4 w-fit cursor-pointer rounded-md text-sm font-medium text-ink-2 hover:text-ink-1">
              Advanced options
            </summary>
            {!launcher && (
              <>
                <Field label="Launch arguments">
                  <input
                    value={launchArgs}
                    onChange={(event) => setLaunchArgs(event.target.value)}
                    placeholder="-windowed -novid"
                    className={inputClass}
                  />
                </Field>
                <Field label="Working directory">
                  <div className="flex gap-2">
                    <input
                      value={workingDir}
                      onChange={(event) => setWorkingDir(event.target.value)}
                      placeholder="Same folder as the game"
                      className={inputClass}
                    />
                    <button
                      type="button"
                      onClick={() => void pickWorkingDir()}
                      className={`${ghostButton} shrink-0`}
                    >
                      <FolderIcon /> Browse
                    </button>
                  </div>
                </Field>
              </>
            )}
            <Field
              label="Before launch"
              hint="Shell command run before the game starts. Must finish within 20 seconds."
            >
              <input
                value={preLaunchCmd}
                onChange={(event) => setPreLaunchCmd(event.target.value)}
                placeholder="taskkill /IM SomeOverlay.exe /F"
                className={inputClass}
              />
            </Field>
            <Field label="After exit" hint="Shell command run once the game closes.">
              <input
                value={postExitCmd}
                onChange={(event) => setPostExitCmd(event.target.value)}
                placeholder="start SomeOverlay.exe"
                className={inputClass}
              />
            </Field>
            {!launcher && (
              <Switch
                label="Run as administrator"
                hint="Windows asks for permission every time you start or force quit it. Only turn it on if the game needs it."
                checked={game.runAsAdmin}
                onChange={(runAsAdmin) => void onSave(game.id, { runAsAdmin })}
              />
            )}
          </details>
        </form>
      </div>
    </Dialog>
  );
}

function Alert({ children }: { children: React.ReactNode }) {
  return (
    <div className="mb-5 rounded-lg border border-danger/40 bg-surface-2 px-3.5 py-3 text-sm leading-relaxed text-ink-1">
      {children}
    </div>
  );
}

/** The part of a path that tells one file of a game from another. */
function shorten(path: string, folder: string | null): string {
  if (folder && path.toLowerCase().startsWith(folder.toLowerCase())) {
    return path.slice(folder.length).replace(/^[\\/]+/, "");
  }
  return path;
}
