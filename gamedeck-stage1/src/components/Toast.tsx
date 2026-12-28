import { useEffect } from "react";
import { CloseIcon, WarningIcon } from "./Icons";

interface ToastProps {
  message: string;
  tone: "error" | "info";
  onDismiss: () => void;
}

export function Toast({ message, tone, onDismiss }: ToastProps) {
  // Information disappears on its own; errors stay until acknowledged.
  useEffect(() => {
    if (tone !== "info") return;
    const id = window.setTimeout(onDismiss, 4000);
    return () => window.clearTimeout(id);
  }, [tone, message, onDismiss]);

  return (
    <div
      role={tone === "error" ? "alert" : "status"}
      className={`pointer-events-auto flex max-w-md items-start gap-3 page-in rounded-2xl border px-4 py-3 shadow-2xl ${
        tone === "error"
          ? "border-danger/40 bg-surface-1 text-ink-1"
          : "border-line bg-surface-1 text-ink-1"
      }`}
    >
      {tone === "error" && <WarningIcon className="mt-0.5 shrink-0 text-danger" />}
      <p className="flex-1 text-sm leading-snug">{message}</p>
      <button
        type="button"
        onClick={onDismiss}
        aria-label="Dismiss"
        className="focusable -mr-1 rounded-md p-1 text-ink-3 transition hover:bg-surface-2 hover:text-ink-1"
      >
        <CloseIcon />
      </button>
    </div>
  );
}
