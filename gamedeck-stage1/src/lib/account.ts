// From when Galideck was called ARCFORGE. A new key would ask everyone again.
const ASKED = "arcforge.account-asked";

/** The sign-in screen comes up by itself once, never again after that. */
export function wasAsked(): boolean {
  try {
    return localStorage.getItem(ASKED) === "1";
  } catch {
    return true;
  }
}

export function rememberAsked(): void {
  try {
    localStorage.setItem(ASKED, "1");
  } catch {
    // Then it asks once more next time.
  }
}

/** What is wrong with a username, or null. The server has the same rules. */
export function usernameProblem(name: string): string | null {
  if (!/^[a-z0-9_]*$/i.test(name)) return "Only letters, numbers and _ work here.";
  if (name.length < 3) return "Use at least 3 characters.";
  if (name.length > 20) return "Use 20 characters at most.";
  return null;
}

/** "December 2026" */
export function monthOf(when: string): string {
  const date = new Date(when);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleDateString("en-GB", { month: "long", year: "numeric" });
}
