import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { formatLastPlayed, formatPlaytime, formatSize } from "../lib/format";
import type { GameUpdate, GameView } from "../lib/types";
import {
  Dialog,
  Field,
  dangerButton,
  ghostButton,
  inputClass,
  primaryButton,
} from "./Dialog";
import { FolderIcon, TrashIcon } from "./Icons";

interface GameDetailsDialogProps {
  game: GameView;
  isRunning: boolean;
  onClose: () => void;
  /** These resolve false on failure, and the dialog stays open. */
  onSave: (gameId: number, patch: GameUpdate) => Promise<boolean>;
  onLocate: (gameId: number, exePath: string) => Promise<boolean>;
  onDelete: (gameId: number) => Promise<boolean>;
  onOpenFolder: (gameId: number) => Promise<boolean>;
}

export function GameDetailsDialog({
  game,
  isRunning,
  onClose,
  onSave,
  onLocate,
  onDelete,
  onOpenFolder,
}: GameDetailsDialogProps) {
  const [title, setTitle] = useState(game.title);
  const [launchArgs, setLaunchArgs] = useState(game.launchArgs);
  const [workingDir, setWorkingDir] = useState(game.workingDir ?? "");
  const [runAsAdmin, setRunAsAdmin] = useState(game.runAsAdmin);
  const [hidden, setHidden] = useState(game.hidden);
  const [tags, setTags] = useState(game.tags.join(", "));
  const [primaryExeId, setPrimaryExeId] = useState(game.primaryExeId ?? 0);
  const [preLaunchCmd, setPreLaunchCmd] = useState(game.preLaunchCmd ?? "");
  const [postExitCmd, setPostExitCmd] = useState(game.postExitCmd ?? "");
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [busy, setBusy] = useState(false);

  const save = async () => {
    setBusy(true);
    const patch: GameUpdate = {
      title,
      launchArgs,
      workingDir,
      runAsAdmin,
      hidden,
      preLaunchCmd,
      postExitCmd,
      tags: tags
        .split(",")
        .map((tag) => tag.trim())
        .filter(Boolean),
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

  const remove = async () => {
    if (await onDelete(game.id)) onClose();
  };

  // Locating a file changes the choice outside this form; follow it.
  useEffect(() => setPrimaryExeId(game.primaryExeId ?? 0), [game.primaryExeId]);

  const pickWorkingDir = async () => {
    const picked = await open({ multiple: false, directory: true });
    if (typeof picked === "string") setWorkingDir(picked);
  };

  return (
    <Dialog
      title={game.title}
      description={
        game.lastPlayedAt === null
          ? "Never played"
          : `${formatPlaytime(game.playtimeS)} played · ${formatLastPlayed(game.lastPlayedAt)}`
      }
      onClose={onClose}
      footer={
        <>
          {confirmDelete ? (
            <>
              <span className="mr-auto self-center text-sm text-ink-2">
                Remove from the library? The files stay on disk.
              </span>
              <button
                type="button"
                className={ghostButton}
                onClick={() => setConfirmDelete(false)}
              >
                Keep
              </button>
              <button
                type="button"
                className={dangerButton}
                onClick={() => void remove()}
              >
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
              <button
                type="submit"
                form="game-details"
                className={primaryButton}
                disabled={busy}
              >
                {busy ? "Saving…" : "Save changes"}
              </button>
            </>
          )}
        </>
      }
    >
      {!game.exeExists && (
        <div className="mb-4 rounded-lg border border-danger/40 bg-surface-2 px-3 py-3 text-sm text-ink-1">
          <p>
            This game's file is missing. It may have been uninstalled or moved, or its
            drive is not connected.
          </p>
          <button
            type="button"
            onClick={() => void locate()}
            className={`${ghostButton} mt-2.5`}
          >
            <FolderIcon /> Locate the game
          </button>
        </div>
      )}

      <dl className="mb-5 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
        <dt className="text-ink-2">Source</dt>
        <dd className="text-ink-1 capitalize">{game.source}</dd>
        <dt className="text-ink-2">Install path</dt>
        <dd className="truncate text-ink-1" title={game.installPath ?? ""}>
          {game.installPath ?? "Unknown"}
        </dd>
        {game.installSize !== null && (
          <>
            <dt className="text-ink-2">Install size</dt>
            <dd className="text-ink-1">{formatSize(game.installSize)}</dd>
          </>
        )}
        <dt className="text-ink-2">Sessions</dt>
        <dd className="text-ink-1">{game.sessionCount}</dd>
      </dl>

      <div className="mb-5 flex flex-wrap gap-2">
        <button
          type="button"
          onClick={() => void onOpenFolder(game.id)}
          className={ghostButton}
        >
          <FolderIcon /> Open folder
        </button>
        {game.exeExists && (
          <button
            type="button"
            onClick={() => void locate()}
            disabled={isRunning}
            className={ghostButton}
          >
            Use a different file
          </button>
        )}
      </div>

      <form
        id="game-details"
        onSubmit={(event) => {
          event.preventDefault();
          if (!busy) void save();
        }}
      >
        <Field label="Title">
          <input
            value={title}
            onChange={(event) => setTitle(event.target.value)}
            className={inputClass}
          />
        </Field>

        {game.executables.length > 1 && (
          <Field label="File to launch">
            <select
              value={primaryExeId}
              onChange={(event) => setPrimaryExeId(Number(event.target.value))}
              className={inputClass}
            >
              {game.executables.map((exe) => (
                <option key={exe.id} value={exe.id}>
                  {exe.path}
                </option>
              ))}
            </select>
          </Field>
        )}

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

        <Field label="Tags" hint="Comma separated, e.g. co-op, couch, backlog">
          <input
            value={tags}
            onChange={(event) => setTags(event.target.value)}
            className={inputClass}
          />
        </Field>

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

        <div className="space-y-2.5">
          <label className="flex items-center gap-2.5 text-sm text-ink-1">
            <input
              type="checkbox"
              checked={runAsAdmin}
              onChange={(event) => setRunAsAdmin(event.target.checked)}
              className="focusable h-4 w-4 accent-[var(--color-accent)]"
            />
            Run as administrator
          </label>
          <label className="flex items-center gap-2.5 text-sm text-ink-1">
            <input
              type="checkbox"
              checked={hidden}
              onChange={(event) => setHidden(event.target.checked)}
              className="focusable h-4 w-4 accent-[var(--color-accent)]"
            />
            Hide from the library
          </label>
        </div>
      </form>
    </Dialog>
  );
}
