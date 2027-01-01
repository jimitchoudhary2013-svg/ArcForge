import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getVersion } from "@tauri-apps/api/app";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../lib/api";
import type { Switch as SwitchName } from "../lib/api";
import { errorMessage } from "../lib/types";
import type { Launcher, ScanFolder } from "../lib/types";
import type { ThemePreference } from "../lib/theme";
import { Section, Switch } from "./Controls";
import { Dialog, dangerButton, ghostButton } from "./Dialog";
import { CloseIcon, FolderIcon, PlusIcon, WarningIcon } from "./Icons";
import { LauncherIcon } from "./LauncherIcon";

interface SettingsPageProps {
  launchers: Launcher[];
  problems: string[];
  theme: ThemePreference;
  onThemeChange: (theme: ThemePreference) => void;
  onIncludeLauncher: (launcher: Launcher, included: boolean) => Promise<boolean>;
  onFindGames: () => void;
  onError: (message: string) => void;
}

/** What a switch shows until the user has touched it. */
const DEFAULTS: Record<SwitchName, boolean> = {
  find_games_automatically: true,
  download_covers: true,
  close_to_tray: false,
  discover_online: true,
};

export function SettingsPage({
  launchers,
  problems,
  theme,
  onThemeChange,
  onIncludeLauncher,
  onFindGames,
  onError,
}: SettingsPageProps) {
  const [switches, setSwitches] = useState(DEFAULTS);
  const [withWindows, setWithWindows] = useState(false);
  const [folders, setFolders] = useState<ScanFolder[]>([]);
  const [suggested, setSuggested] = useState<string[]>([]);
  const [found, setFound] = useState(0);
  const [clearing, setClearing] = useState(false);
  const [leaving, setLeaving] = useState<{ folder: ScanFolder; games: number } | null>(null);
  const [removed, setRemoved] = useState(0);
  const [version, setVersion] = useState("");

  const attempt = useCallback(
    async (action: () => Promise<void>) => {
      try {
        await action();
      } catch (err) {
        onError(errorMessage(err));
      }
    },
    [onError],
  );

  useEffect(() => {
    void attempt(async () => {
      const saved = await api.getSettings();
      setSwitches((current) => {
        const next = { ...current };
        for (const key of Object.keys(DEFAULTS) as SwitchName[]) {
          if (key in saved) next[key] = saved[key] === "1";
        }
        return next;
      });
      setFolders(await api.listScanFolders());
      setSuggested(await api.suggestedFolders());
      setRemoved(await api.removedGameCount());
      setWithWindows(await api.startsWithWindows());
      setVersion(await getVersion());
    });
  }, [attempt]);

  useEffect(() => {
    const count = () => void attempt(async () => setFound(await api.gamesInAllFolders()));
    count();
    const listening = listen("library-changed", count);
    return () => void listening.then((stop) => stop());
  }, [attempt, folders]);

  const removeAll = () =>
    attempt(async () => {
      setClearing(false);
      setFolders(await api.removeAllFolderGames());
      setSuggested(await api.suggestedFolders());
    });

  const flip = (key: SwitchName) => (on: boolean) =>
    void attempt(async () => {
      await api.setSwitch(key, on);
      setSwitches((current) => ({ ...current, [key]: on }));
    });

  const addFolder = (path: string) =>
    attempt(async () => {
      setFolders(await api.addScanFolder(path));
      setSuggested(await api.suggestedFolders());
      onFindGames();
    });

  const pickFolder = async () => {
    const picked = await open({
      multiple: false,
      directory: true,
      title: "Choose a folder with games in it",
    });
    if (typeof picked === "string") await addFolder(picked);
  };

  const stopLooking = (folder: ScanFolder, removeGames: boolean) =>
    attempt(async () => {
      setLeaving(null);
      setFolders(await api.removeScanFolder(folder.id, removeGames));
    });

  // Only ask about the games when there are some to ask about.
  const askToRemove = (folder: ScanFolder) =>
    attempt(async () => {
      const games = await api.gamesInScanFolder(folder.id);
      if (games === 0) await stopLooking(folder, false);
      else setLeaving({ folder, games });
    });

  const installed = launchers.filter((launcher) => launcher.installed);
  const missing = launchers.filter((launcher) => !launcher.installed);

  return (
    <div className="max-w-3xl pb-10">
      <h1 className="shout text-[clamp(2.8rem,7vw,6rem)] text-ink-1">Settings</h1>

      <div className="mt-6">
        <Section
          title="Launchers"
          intro="Games you install through these appear in your library by themselves. Galideck only reads the lists they keep on this PC. It never signs in to them."
        >
          {problems.length > 0 && (
            <ul className="mb-4 space-y-2">
              {problems.map((problem) => (
                <li
                  key={problem}
                  className="flex gap-3 rounded-xl bg-surface-2 px-4 py-3 text-sm leading-relaxed text-ink-1"
                >
                  <WarningIcon className="mt-0.5 shrink-0 text-warn" />
                  {problem}
                </li>
              ))}
            </ul>
          )}
          <div className="divide-y divide-line">
            {installed.map((launcher) => (
              <Switch
                key={launcher.id}
                icon={<LauncherIcon launcher={launcher} />}
                label={launcher.name}
                checked={launcher.included}
                onChange={(on) =>
                  void onIncludeLauncher(launcher, on).then((done) => {
                    if (done && on) onFindGames();
                  })
                }
              />
            ))}
          </div>
          {missing.length > 0 && (
            <p className="mt-3 max-w-prose text-xs leading-relaxed text-ink-2">
              {installed.length === 0 ? "None were found on this PC. " : "Not found on this PC: "}
              {installed.length === 0 && "Galideck knows "}
              {list(missing.map((launcher) => launcher.name))}.
            </p>
          )}
        </Section>

        <Section
          title="Folders"
          intro="For games that don't come from a launcher. Every game inside gets its own entry."
        >
          {folders.length > 0 && (
            <ul className="mb-3 divide-y divide-line">
              {folders.map((folder) => (
                <li key={folder.id} className="flex items-center gap-3 py-2.5 text-sm text-ink-1">
                  <FolderIcon className="shrink-0 text-ink-3" />
                  <span className="min-w-0 flex-1 truncate" title={folder.path}>
                    {folder.path}
                  </span>
                  <button
                    type="button"
                    aria-label={`Stop looking in ${folder.path}`}
                    title="Remove this folder"
                    onClick={() => void askToRemove(folder)}
                    className="focusable rounded-md p-1.5 text-ink-3 hover:bg-surface-2 hover:text-ink-1"
                  >
                    <CloseIcon />
                  </button>
                </li>
              ))}
            </ul>
          )}
          <div className="flex flex-wrap gap-2">
            <button type="button" onClick={() => void pickFolder()} className={ghostButton}>
              <FolderIcon /> Choose a folder
            </button>
            {suggested.map((path) => (
              <button
                key={path}
                type="button"
                onClick={() => void addFolder(path)}
                className={ghostButton}
              >
                <PlusIcon /> {path}
              </button>
            ))}
          </div>
          {found > 0 && (
            <button
              type="button"
              onClick={() => setClearing(true)}
              className={`${dangerButton} mt-3`}
            >
              {found === 1
                ? "Remove the game found in folders"
                : `Remove all ${found} games found in folders`}
            </button>
          )}
        </Section>

        {clearing && (
          <Dialog
            title="Remove games found in folders"
            onClose={() => setClearing(false)}
            footer={
              <>
                <button type="button" className={ghostButton} onClick={() => setClearing(false)}>
                  Cancel
                </button>
                <button type="button" className={dangerButton} onClick={() => void removeAll()}>
                  {found === 1 ? "Yes, remove it" : `Yes, remove all ${found}`}
                </button>
              </>
            }
          >
            <p className="text-sm leading-relaxed text-ink-1">
              They leave Galideck, along with their playtime, and the folders come off the list so
              they aren&apos;t added again. No files on your PC are deleted. Games from launchers and
              ones you added by hand stay.
            </p>
          </Dialog>
        )}

        {leaving && (
          <Dialog
            title="Remove this folder"
            description={leaving.folder.path}
            onClose={() => setLeaving(null)}
            footer={
              <>
                <button
                  type="button"
                  className={ghostButton}
                  onClick={() => void stopLooking(leaving.folder, false)}
                >
                  Keep the games
                </button>
                <button
                  type="button"
                  className={dangerButton}
                  onClick={() => void stopLooking(leaving.folder, true)}
                >
                  {leaving.games === 1 ? "Remove 1 game" : `Remove all ${leaving.games} games`}
                </button>
              </>
            }
          >
            <p className="text-sm leading-relaxed text-ink-1">
              Removing the games only takes them out of Galideck, along with their playtime. No files
              on your PC are deleted.
            </p>
          </Dialog>
        )}

        <Section title="Library">
          <Switch
            label="Look for new games automatically"
            hint="When Galideck opens, when you come back to it, and now and then in the background. Never while you're playing."
            checked={switches.find_games_automatically}
            onChange={flip("find_games_automatically")}
          />
          <Switch
            label="Download missing covers"
            hint="Galideck uses the artwork your launchers already have on this PC. For what's missing, it asks Steam's and Epic's own picture servers, which then see which game it's for."
            checked={switches.download_covers}
            onChange={flip("download_covers")}
          />
          {removed > 0 && (
            <div className="flex flex-wrap items-center gap-3 py-2.5 text-sm text-ink-1">
              <span className="min-w-0 flex-1">
                {removed === 1 ? "1 game you removed stays" : `${removed} games you removed stay`}{" "}
                out of your library.
              </span>
              <button
                type="button"
                className={ghostButton}
                onClick={() =>
                  void attempt(async () => {
                    await api.restoreRemovedGames();
                    setRemoved(0);
                    onFindGames();
                  })
                }
              >
                Bring {removed === 1 ? "it" : "them"} back
              </button>
            </div>
          )}
        </Section>

        <Section title="Discover">
          <Switch
            label="Show what the stores have"
            hint="Galideck asks Steam, Epic and GOG for their public lists, artwork and prices. They see your internet address, like any website does, but not who you are or what's in your library, except that a Steam game's page here asks Steam about that game."
            checked={switches.discover_online}
            onChange={flip("discover_online")}
          />
        </Section>

        <Section title="Window">
          <Switch
            label="Start with Windows"
            hint="Galideck waits quietly in the notification area until you open it."
            checked={withWindows}
            onChange={(on) =>
              void attempt(async () => setWithWindows(await api.startWithWindows(on)))
            }
          />
          <Switch
            label="Keep running when I close the window"
            hint="It moves to the notification area, next to the clock. Right-click its icon there to quit."
            checked={switches.close_to_tray}
            onChange={flip("close_to_tray")}
          />
          <div
            role="radiogroup"
            aria-labelledby="colours"
            className="flex flex-wrap items-center justify-between gap-3 py-2.5"
          >
            <span id="colours" className="text-sm text-ink-1">
              Colours
            </span>
            <div className="flex rounded-lg border border-line bg-surface-1 p-0.5">
              {(
                [
                  ["dark", "Dark"],
                  ["light", "Light"],
                  ["system", "Same as Windows"],
                ] as const
              ).map(([value, label]) => (
                <label
                  key={value}
                  className={`cursor-pointer rounded-md px-3 py-1.5 text-sm has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-accent ${
                    theme === value ? "bg-surface-3 text-ink-1" : "text-ink-2 hover:text-ink-1"
                  }`}
                >
                  <input
                    type="radio"
                    name="theme"
                    value={value}
                    checked={theme === value}
                    onChange={() => onThemeChange(value)}
                    className="sr-only"
                  />
                  {label}
                </label>
              ))}
            </div>
          </div>
        </Section>

        <p className="border-t border-line pt-5 text-xs text-ink-3">
          Galideck {version}. Your library stays on this PC.
        </p>
      </div>
    </div>
  );
}

function list(names: string[]): string {
  if (names.length < 2) return names.join("");
  return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}
