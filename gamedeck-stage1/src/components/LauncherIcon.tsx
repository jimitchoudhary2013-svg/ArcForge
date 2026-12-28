import { convertFileSrc } from "@tauri-apps/api/core";
import type { Launcher } from "../lib/types";

/** The icon Windows itself shows for the launcher, read from the user's copy. */
export function LauncherIcon({ launcher }: { launcher: Launcher }) {
  if (launcher.iconPath) {
    return (
      <img src={convertFileSrc(launcher.iconPath)} alt="" className="h-5 w-5 object-contain" />
    );
  }
  return (
    <span
      aria-hidden="true"
      className="flex h-5 w-5 items-center justify-center rounded bg-surface-3 text-[11px] font-semibold text-ink-1"
    >
      {launcher.name[0]}
    </span>
  );
}
