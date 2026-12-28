export type ThemePreference = "system" | "dark" | "light";

const STORAGE_KEY = "gamedeck.theme";

function systemPrefersDark(): boolean {
  return window.matchMedia?.("(prefers-color-scheme: dark)").matches ?? true;
}

export function readPreference(): ThemePreference {
  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    if (stored === "dark" || stored === "light" || stored === "system") {
      return stored;
    }
  } catch {
    // Private mode or a wiped profile: fall through to the default.
  }
  // Artwork glows on dark, so that is what it starts with.
  return "dark";
}

export function applyTheme(preference: ThemePreference): void {
  const dark = preference === "dark" || (preference === "system" && systemPrefersDark());
  document.documentElement.classList.toggle("dark", dark);
}

export function setPreference(preference: ThemePreference): void {
  try {
    localStorage.setItem(STORAGE_KEY, preference);
  } catch {
    // Persisting is a convenience; the theme still applies this session.
  }
  applyTheme(preference);
}

/** Applied before React mounts so there is no flash of the wrong theme. */
export function initTheme(): void {
  applyTheme(readPreference());
  window
    .matchMedia?.("(prefers-color-scheme: dark)")
    .addEventListener("change", () => {
      if (readPreference() === "system") applyTheme("system");
    });
}
