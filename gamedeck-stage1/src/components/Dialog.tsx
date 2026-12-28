import { useEffect, useRef } from "react";
import type { ReactNode } from "react";
import { CloseIcon } from "./Icons";

interface DialogProps {
  title: string;
  description?: string;
  onClose: () => void;
  children: ReactNode;
  footer?: ReactNode;
  /** For dialogs with more than a column of fields. */
  wide?: boolean;
}

const FOCUSABLE =
  "input:not([disabled]), select:not([disabled]), textarea:not([disabled]), button:not([disabled])";

/**
 * Modal shell. Escape closes it and focus stays inside until it does. Clicking
 * the backdrop deliberately does nothing: these dialogs hold typed-in changes,
 * and a stray click should not throw them away.
 */
export function Dialog({
  title,
  description,
  onClose,
  children,
  footer,
  wide,
}: DialogProps) {
  const panel = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const dialogs = document.querySelectorAll('[role="dialog"]');
      if (!panel.current || dialogs[dialogs.length - 1] !== panel.current) return;

      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
      } else if (event.key === "Tab") {
        const items = [...panel.current.querySelectorAll<HTMLElement>(FOCUSABLE)];
        const first = items[0];
        const last = items[items.length - 1];
        const active = document.activeElement;
        const inside = panel.current.contains(active);
        if (event.shiftKey && (!inside || active === first)) {
          event.preventDefault();
          last?.focus();
        } else if (!event.shiftKey && (!inside || active === last)) {
          event.preventDefault();
          first?.focus();
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  // Start on the first field (or the suggested button), and give focus back
  // to wherever it was afterwards.
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    const target =
      panel.current?.querySelector<HTMLElement>("[data-autofocus]") ??
      panel.current?.querySelector<HTMLElement>("input, select, textarea") ??
      panel.current?.querySelector<HTMLElement>("button");
    target?.focus();
    return () => before?.focus();
  }, []);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center fade-in bg-[rgb(5_2_12/0.72)] p-6 [animation-duration:160ms]">
      <div
        ref={panel}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className={`flex max-h-full w-full flex-col overflow-hidden page-in rounded-[1.6rem] bg-surface-1 shadow-2xl ${
          wide ? "max-w-3xl" : "max-w-lg"
        }`}
      >
        <div className="flex items-start justify-between gap-4 px-6 pb-2 pt-5">
          <div className="min-w-0">
            <h2 className="title truncate text-lg text-ink-1">{title}</h2>
            {description && <p className="mt-0.5 text-sm text-ink-2">{description}</p>}
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close"
            className="focusable rounded-md p-1 text-ink-2 transition hover:bg-surface-2 hover:text-ink-1"
          >
            <CloseIcon />
          </button>
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-4">{children}</div>

        {footer && (
          <div className="flex flex-wrap justify-end gap-2 bg-surface-2/50 px-6 py-4">
            {footer}
          </div>
        )}
      </div>
    </div>
  );
}

export function Field({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: string;
  children: ReactNode;
}) {
  return (
    <div className="mb-4">
      <label className="block">
        <span className="mb-1.5 block text-sm font-medium text-ink-1">{label}</span>
        {children}
      </label>
      {hint && <span className="mt-1 block text-xs text-ink-2">{hint}</span>}
    </div>
  );
}

export const inputClass =
  "focusable w-full min-w-0 rounded-xl border border-line bg-surface-0 px-3 py-2 text-sm text-ink-1 placeholder:text-ink-3 transition focus:border-accent";

export const buttonClass =
  "focusable inline-flex items-center gap-2 whitespace-nowrap rounded-full px-4.5 py-2.5 text-sm font-semibold transition-colors disabled:cursor-not-allowed disabled:opacity-50";

export const primaryButton = `${buttonClass} bg-accent text-on-accent hover:brightness-110`;
export const ghostButton = `${buttonClass} bg-surface-2 text-ink-1 hover:bg-surface-3`;
export const dangerButton = `${buttonClass} bg-surface-2 text-danger hover:bg-surface-3`;
