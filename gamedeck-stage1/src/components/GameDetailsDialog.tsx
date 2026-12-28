import { useState } from "react";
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
  onSave: (gameId: number, patch: GameUpdate) => Promise<void>;
  onDelete: (gameId: number) => Promise<void>;
  onOpenFolder: (gameId: number) => Promise<void>;
}

export function GameDetailsDialog({
  game,
  isRunning,
  onClose,
  onSave,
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
    await onSave(game.id, patch);
    setBusy(false);
    onClose();
  };

  const pickWorkingDir = async () => {
    const picked = await open({ multiple: false, directory: true });
    if (typeof picked === "string") setWorkingDir(picked);
  };

  return (
    <Dialog
      title={game.title}
      description={`${formatPlaytime(game.playtimeS)} · ${formatLastPlayed(
        game.lastPlayedAt,
      )} · launched ${game.launchCount}×`}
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
                onClick={() => void onDelete(game.id).then(onClose)}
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
                type="button"
                className={primaryButton}
                onClick={() => void save()}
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
        <p className="mb-4 rounded-lg border border-danger/40 bg-surface-2 px-3 py-2 text-sm text-ink-1">
          The selected executable was not found on disk. The game may have been
          uninstalled, or its drive is not connected. Pick a different executable
          below if one is available.
        </p>
      )}

      <dl className="mb-5 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
        <dt className="text-ink-3">Source</dt>
        <dd className="text-ink-1 capitalize">{game.source}</dd>
        <dt className="text-ink-3">Install path</dt>
        <dd className="truncate text-ink-1" title={game.installPath ?? ""}>
          {game.installPath ?? "Unknown"}
        </dd>
        <dt className="text-ink-3">Install size</dt>
        <dd className="text-ink-1">{formatSize(game.installSize)}</dd>
        <dt className="text-ink-3">Sessions</dt>
        <dd className="text-ink-1">{game.sessionCount}</dd>
      </dl>

      <button
        type="button"
        onClick={() => void onOpenFolder(game.id)}
        className={`${ghostButton} mb-5`}
      >
        <FolderIcon /> Open install folder
      </button>

      <Field label="Title">
        <input
          value={title}
          onChange={(event) => setTitle(event.target.value)}
          className={inputClass}
        />
      </Field>

      {game.executables.length > 0 && (
        <Field
          label="Executable to launch"
          hint={
            game.executables.length > 1
              ? "The scanner keeps every candidate it found, best guess first."
              : undefined
          }
        >
          <select
            value={primaryExeId}
            onChange={(event) => setPrimaryExeId(Number(event.target.value))}
            className={inputClass}
          >
            {game.executables.map((exe) => (
              <option key={exe.id} value={exe.id}>
                {exe.path}
                {exe.rankReason ? ` — ${exe.rankReason}` : ""}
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
            placeholder="Same folder as the executable"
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
          placeholder="Restore display settings"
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
    </Dialog>
  );
}
