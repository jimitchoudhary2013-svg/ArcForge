import { useId } from "react";
import type { ReactNode } from "react";

interface SwitchProps {
  label: string;
  hint?: ReactNode;
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
  /** Shown in front of the label. */
  icon?: ReactNode;
}

/** A setting that takes effect the moment it is switched. */
export function Switch({ label, hint, checked, disabled, onChange, icon }: SwitchProps) {
  const id = useId();
  return (
    <div className={`flex gap-4 py-2.5 ${hint ? "items-start" : "items-center"}`}>
      {icon && <span className="shrink-0">{icon}</span>}
      <div className="min-w-0 flex-1">
        <label htmlFor={id} className="block text-sm text-ink-1">
          {label}
        </label>
        {hint && <p className="mt-0.5 max-w-prose text-xs leading-relaxed text-ink-2">{hint}</p>}
      </div>
      <button
        id={id}
        type="button"
        role="switch"
        aria-checked={checked}
        disabled={disabled}
        onClick={() => onChange(!checked)}
        className={`focusable relative h-6 w-11 shrink-0 rounded-full border transition-colors disabled:cursor-not-allowed disabled:opacity-50 ${
          checked ? "border-accent bg-accent" : "border-ink-3 bg-surface-2"
        }`}
      >
        <span
          className={`absolute top-1/2 h-4 w-4 -translate-y-1/2 rounded-full transition-[left] ${
            checked ? "left-[1.4rem] bg-on-accent" : "left-1 bg-ink-2"
          }`}
        />
      </button>
    </div>
  );
}

/** One topic on a settings page. */
export function Section({
  title,
  intro,
  children,
}: {
  title: string;
  intro?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="border-t border-line py-7 first:border-t-0 first:pt-2">
      <h2 className="title text-lg text-ink-1">{title}</h2>
      {intro && (
        <p className="mt-1.5 max-w-prose text-sm leading-relaxed text-ink-2">{intro}</p>
      )}
      <div className="mt-4">{children}</div>
    </section>
  );
}
