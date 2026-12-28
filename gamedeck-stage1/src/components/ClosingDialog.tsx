import { Dialog, ghostButton, primaryButton } from "./Dialog";

interface ClosingDialogProps {
  /** Titles of the games still running. */
  playing: string[];
  onCancel: () => void;
  onKeepCounting: () => void;
  onQuit: () => void;
}

/** Shown when GameDeck is closed while a game is still running. */
export function ClosingDialog({
  playing,
  onCancel,
  onKeepCounting,
  onQuit,
}: ClosingDialogProps) {
  const subject = playing.length === 1 ? playing[0] : `${playing.length} games`;
  const verb = playing.length === 1 ? "is" : "are";

  return (
    <Dialog
      title={`${subject} ${verb} still running`}
      onClose={onCancel}
      footer={
        <>
          <button type="button" className={ghostButton} onClick={onQuit}>
            Quit now
          </button>
          <button
            type="button"
            data-autofocus
            className={primaryButton}
            onClick={onKeepCounting}
          >
            Keep counting playtime
          </button>
        </>
      }
    >
      <p className="text-sm text-ink-1">
        GameDeck can stay in the background, keep counting, and close itself when you
        stop playing. Open it again at any time to bring this window back.
      </p>
      <p className="mt-2 text-sm text-ink-2">
        If you quit now, your playtime so far is saved and the game keeps running, but
        the rest of this session is not counted.
      </p>
    </Dialog>
  );
}
