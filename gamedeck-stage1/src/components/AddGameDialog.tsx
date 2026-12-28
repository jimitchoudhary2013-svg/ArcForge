import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import type { NewGame } from "../lib/types";
import {
  Dialog,
  Field,
  ghostButton,
  inputClass,
  primaryButton,
} from "./Dialog";
import { FolderIcon } from "./Icons";

interface AddGameDialogProps {
  onClose: () => void;
  onSubmit: (game: NewGame) => Promise<unknown>;
}

export function AddGameDialog({ onClose, onSubmit }: AddGameDialogProps) {
  const [exePath, setExePath] = useState("");
  const [title, setTitle] = useState("");
  const [launchArgs, setLaunchArgs] = useState("");
  const [workingDir, setWorkingDir] = useState("");
  const [runAsAdmin, setRunAsAdmin] = useState(false);
  const [busy, setBusy] = useState(false);

  const pickExe = async () => {
    const picked = await open({
      multiple: false,
      directory: false,
      title: "Choose the game's executable",
      filters: [{ name: "Programs", extensions: ["exe", "bat", "cmd", "lnk"] }],
    });
    if (typeof picked === "string") setExePath(picked);
  };

  const pickWorkingDir = async () => {
    const picked = await open({ multiple: false, directory: true });
    if (typeof picked === "string") setWorkingDir(picked);
  };

  const submit = async () => {
    if (!exePath || busy) return;
    setBusy(true);
    const payload: NewGame = { exePath };
    if (title.trim()) payload.title = title.trim();
    if (launchArgs.trim()) payload.launchArgs = launchArgs.trim();
    if (workingDir.trim()) payload.workingDir = workingDir.trim();
    if (runAsAdmin) payload.runAsAdmin = true;

    const created = await onSubmit(payload);
    setBusy(false);
    if (created) onClose();
  };

  return (
    <Dialog
      title="Add a game"
      description="Point GameDeck at the executable you would normally double-click."
      onClose={onClose}
      footer={
        <>
          <button type="button" className={ghostButton} onClick={onClose}>
            Cancel
          </button>
          <button
            type="button"
            className={primaryButton}
            onClick={() => void submit()}
            disabled={!exePath || busy}
          >
            {busy ? "Adding…" : "Add to library"}
          </button>
        </>
      }
    >
      <Field label="Executable" hint="Required. The .exe that starts the game.">
        <div className="flex gap-2">
          <input
            value={exePath}
            onChange={(event) => setExePath(event.target.value)}
            placeholder="D:\Games\Hades\Hades.exe"
            className={inputClass}
          />
          <button
            type="button"
            onClick={() => void pickExe()}
            className={`${ghostButton} shrink-0`}
          >
            <FolderIcon /> Browse
          </button>
        </div>
      </Field>

      <Field label="Title" hint="Leave blank to use the name of the file or its folder.">
        <input
          value={title}
          onChange={(event) => setTitle(event.target.value)}
          placeholder="Guessed from the path"
          className={inputClass}
        />
      </Field>

      <Field
        label="Launch arguments"
        hint={'Passed to the game. Quote values with spaces: --mod "My Mod"'}
      >
        <input
          value={launchArgs}
          onChange={(event) => setLaunchArgs(event.target.value)}
          placeholder="-windowed -novid"
          className={inputClass}
        />
      </Field>

      <Field
        label="Working directory"
        hint="Defaults to the folder the executable lives in."
      >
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

      <label className="flex items-start gap-2.5 text-sm text-ink-1">
        <input
          type="checkbox"
          checked={runAsAdmin}
          onChange={(event) => setRunAsAdmin(event.target.checked)}
          className="focusable mt-0.5 h-4 w-4 accent-[var(--color-accent)]"
        />
        <span>
          Run as administrator
          <span className="mt-0.5 block text-xs text-ink-3">
            Shows a UAC prompt on every launch. Playtime for elevated games is
            tracked by watching the install folder instead of the process tree,
            so it can be a little less precise.
          </span>
        </span>
      </label>
    </Dialog>
  );
}
