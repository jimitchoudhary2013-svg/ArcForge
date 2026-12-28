import { Dialog, dangerButton, ghostButton } from "./Dialog";

interface ForceQuitDialogProps {
  title: string;
  onCancel: () => void;
  onConfirm: () => void;
}

export function ForceQuitDialog({ title, onCancel, onConfirm }: ForceQuitDialogProps) {
  return (
    <Dialog
      title={`Force quit ${title}?`}
      onClose={onCancel}
      footer={
        <>
          <button type="button" className={dangerButton} onClick={onConfirm}>
            Force quit
          </button>
          <button type="button" data-autofocus className={ghostButton} onClick={onCancel}>
            Keep playing
          </button>
        </>
      }
    >
      <p className="text-sm text-ink-1">
        The game closes immediately, and anything you haven't saved in it is lost.
      </p>
    </Dialog>
  );
}
