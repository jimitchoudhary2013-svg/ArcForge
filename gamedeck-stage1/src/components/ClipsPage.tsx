import { useCallback, useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { clipSource, clipsApi } from "../lib/clips";
import type { Clip, ClipSettings, ClipsOverview } from "../lib/clips";
import { formatElapsed, formatLastPlayed, formatSize } from "../lib/format";
import { errorMessage } from "../lib/types";
import { Section, Switch } from "./Controls";
import { Dialog, dangerButton, ghostButton, inputClass, primaryButton } from "./Dialog";
import { FolderIcon, HeartIcon, PencilIcon, PlayIcon, TrashIcon, WarningIcon } from "./Icons";

export function ClipsPage({ onError }: { onError: (message: string) => void }) {
  const [overview, setOverview] = useState<ClipsOverview | null>(null);
  const [game, setGame] = useState("");
  const [onlyFavourites, setOnlyFavourites] = useState(false);
  const [openId, setOpenId] = useState<string | null>(null);
  const [report, setReport] = useState<string | null>(null);

  const run = useCallback(
    async (ask: Promise<ClipsOverview>) => {
      try {
        setOverview(await ask);
        return true;
      } catch (err) {
        onError(errorMessage(err));
        return false;
      }
    },
    [onError],
  );

  useEffect(() => {
    void run(clipsApi.overview());
    const unlisten = listen("clips-changed", () => void run(clipsApi.overview()));
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, [run]);

  if (!overview) return null;
  const { settings, clips } = overview;
  const change = (next: Partial<ClipSettings>) => void run(clipsApi.change({ ...settings, ...next }));
  const games = [...new Set(clips.map((clip) => clip.game))].sort((a, b) => a.localeCompare(b));
  const shown = clips.filter(
    (clip) => (!game || clip.game === game) && (!onlyFavourites || clip.favourite),
  );
  // A deleted clip has nothing left to show.
  const opened = clips.find((clip) => clip.id === openId);

  return (
    <div className="max-w-6xl">
      <h1 className="shout text-[clamp(2.8rem,7vw,6rem)] text-ink-1">Clips</h1>
      <p className="mt-3 max-w-prose text-[15px] leading-relaxed text-ink-2">
        While you play, Radium keeps the last few seconds ready. Press the key to keep them. Clips
        stay on this PC.
      </p>

      {!overview.supported ? (
        <p className="mt-7 text-sm text-warn">Clips need Windows.</p>
      ) : (
        <Now
          overview={overview}
          onTurnOn={() => change({ on: true })}
          onSave={() => void clipsApi.saveNow().catch((err) => onError(errorMessage(err)))}
        />
      )}

      {clips.length > 0 ? (
        <>
          <div className="mt-10 flex flex-wrap items-center gap-3">
            <select
              aria-label="Show clips from"
              value={game}
              onChange={(event) => setGame(event.target.value)}
              className={`${inputClass} w-auto!`}
            >
              <option value="">Every game</option>
              {games.map((name) => (
                <option key={name}>{name}</option>
              ))}
            </select>
            <button
              type="button"
              aria-pressed={onlyFavourites}
              onClick={() => setOnlyFavourites(!onlyFavourites)}
              className={onlyFavourites ? primaryButton : ghostButton}
            >
              <HeartIcon filled={onlyFavourites} /> Favourites
            </button>
          </div>
          {shown.length === 0 && <p className="mt-6 text-sm text-ink-2">No clips match.</p>}
          <ul className="mt-5 grid grid-cols-[repeat(auto-fill,minmax(17rem,1fr))] gap-x-5 gap-y-7">
            {shown.map((clip) => (
              <li key={clip.id}>
                <button
                  type="button"
                  onClick={() => setOpenId(clip.id)}
                  aria-label={`Play ${clip.name}`}
                  className="focusable group relative block aspect-video w-full overflow-hidden rounded-card bg-black"
                >
                  <video
                    src={`${clipSource(clip)}#t=1`}
                    preload="metadata"
                    muted
                    tabIndex={-1}
                    className="h-full w-full object-contain transition-[filter] group-hover:brightness-75"
                  />
                  <span className="absolute inset-0 flex items-center justify-center text-4xl text-white opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100">
                    <PlayIcon />
                  </span>
                  <span className="absolute bottom-2 right-2 rounded-md bg-black/70 px-1.5 py-0.5 text-xs tabular-nums text-white">
                    {formatElapsed(Math.round(clip.seconds))}
                  </span>
                </button>
                <p className="title mt-2 flex items-center gap-1.5 text-sm text-ink-1">
                  {clip.favourite && <HeartIcon filled className="shrink-0 text-hot" />}
                  <span className="truncate">{clip.name}</span>
                </p>
                <p className="truncate text-xs text-ink-2">
                  {clip.game}, {formatLastPlayed(clip.created)}, {formatSize(clip.size)}
                </p>
              </li>
            ))}
          </ul>
        </>
      ) : (
        <p className="mt-10 text-sm text-ink-2">
          No clips yet. Play a game from your library with Clips on, then press {settings.hotkey}.
        </p>
      )}

      {overview.supported && (
        <div className="mt-14 max-w-2xl">
          <Section title="Recording">
            <Switch
              label="Keep the last moments while I play"
              hint="Uses some of your graphics card while a game runs. Nothing is saved until you press the key."
              checked={settings.on}
              onChange={(on) => change({ on })}
            />
            <Switch
              label="Include sound"
              hint="Records everything your speakers or headphones play, so voice chat from other apps is in it too. Your microphone is not recorded."
              checked={settings.sound}
              onChange={(sound) => change({ sound })}
            />
            <div className="mt-3 grid gap-4 sm:grid-cols-2">
              <Choice label="Length" value={settings.seconds} onChange={(seconds) => change({ seconds: Number(seconds) })}
                options={[[15, "15 seconds"], [30, "30 seconds"], [60, "1 minute"], [120, "2 minutes"]]} />
              <Choice label="Key that saves a clip" value={settings.hotkey} onChange={(hotkey) => change({ hotkey })}
                options={["Alt+C", "Alt+F10", "Alt+F9", "Alt+F8", "Ctrl+Shift+S", "F8"].map((key) => [key, key])} />
              <Choice label="Quality" value={settings.height} onChange={(height) => change({ height: Number(height) })}
                options={[[720, "720p"], [1080, "1080p"], [1440, "1440p"], [0, "Same as the game"]]} />
              <Choice label="Frames a second" value={settings.fps} onChange={(fps) => change({ fps: Number(fps) })}
                options={[[30, "30"], [60, "60"]]} />
            </div>
          </Section>
          <Section
            title="Space"
            intro={`Clips use ${overview.used > 0 ? formatSize(overview.used) : "nothing"} of the ${settings.limitGb} GB you allow. When it is full, new clips are not saved; nothing is deleted for you.`}
          >
            <Choice label="Most room for clips" value={settings.limitGb} onChange={(limitGb) => change({ limitGb: Number(limitGb) })}
              options={[...new Set([2, 5, 10, 25, 50, 100, 250, settings.limitGb])].sort((a, b) => a - b).map((gb) => [gb, `${gb} GB`])} />
            <p className="mt-4 break-all text-xs text-ink-2">{overview.folder}</p>
            <div className="mt-3 flex flex-wrap gap-2">
              <button type="button" className={ghostButton}
                onClick={() => void clipsApi.openFolder().catch((err) => onError(errorMessage(err)))}>
                <FolderIcon /> Open the folder
              </button>
              <button type="button" className={ghostButton}
                onClick={() =>
                  void open({ directory: true, title: "Choose where new clips go" }).then((picked) => {
                    if (typeof picked === "string") change({ folder: picked });
                  })
                }>
                Save somewhere else
              </button>
            </div>
          </Section>
        </div>
      )}

      {overview.supported && (
        <div className="mt-4 max-w-2xl">
          <Section
            title="Clips not working?"
            intro="This shows what the recorder did since Radium opened. It stays on this PC unless you send it to someone."
          >
            <button type="button" className={ghostButton}
              onClick={() =>
                void clipsApi.report().then(setReport).catch((err) => onError(errorMessage(err)))
              }>
              Show the report
            </button>
          </Section>
        </div>
      )}

      {report !== null && <Report text={report} onClose={() => setReport(null)} />}

      {opened && (
        <Player key={opened.id} clip={opened} onClose={() => setOpenId(null)} onRun={run} onError={onError} />
      )}
    </div>
  );
}

/** What the recorder is doing at this moment. */
function Now({
  overview,
  onTurnOn,
  onSave,
}: {
  overview: ClipsOverview;
  onTurnOn: () => void;
  onSave: () => void;
}) {
  const { status, settings, hotkeyTaken } = overview;
  if (status.state === "off") {
    return (
      <button type="button" onClick={onTurnOn} className={`${primaryButton} mt-6`}>
        Turn on Clips
      </button>
    );
  }
  const problem =
    status.state === "problem"
      ? status.message
      : hotkeyTaken
        ? `Another program uses ${settings.hotkey} too, so both will react to it. To avoid that, pick a different key below.`
        : status.state === "recording"
          ? status.soundProblem
          : null;
  return (
    <div className="mt-6" role="status">
      {status.state === "waiting" && (
        <p className="text-sm text-ink-1">Clips are on. Play any game from your library and it begins.</p>
      )}
      {status.state === "starting" && (
        <p className="text-sm text-ink-1">Getting ready to record {status.game}…</p>
      )}
      {status.state === "recording" && (
        <>
          <p className="title flex items-center gap-2.5 text-lg text-ink-1">
            <span className="h-2.5 w-2.5 rounded-full bg-danger" />
            Ready: press {settings.hotkey} to keep the last {settings.seconds} seconds of{" "}
            {status.game}
          </p>
          <p className="mt-1 text-xs text-ink-2">
            {status.width} × {status.height} at {status.fps} fps, {status.sound ? "with sound" : "no sound"},{" "}
            {status.hardware ? "encoded by your graphics card" : "encoded by your processor, which may slow the game"}
          </p>
          <button type="button" onClick={onSave} className={`${primaryButton} mt-4`}>
            Save a clip now
          </button>
        </>
      )}
      {problem && (
        <p className="mt-2 flex gap-2 text-sm text-warn">
          <WarningIcon className="mt-0.5 shrink-0" />
          {problem}
        </p>
      )}
    </div>
  );
}

function Report({ text, onClose }: { text: string; onClose: () => void }) {
  const [copied, setCopied] = useState(false);
  return createPortal(
    <Dialog
      title="Clips report"
      onClose={onClose}
      wide
      footer={
        <button type="button" className={primaryButton}
          onClick={() => void navigator.clipboard.writeText(text).then(() => setCopied(true), () => setCopied(false))}>
          {copied ? "Copied" : "Copy"}
        </button>
      }
    >
      <textarea
        readOnly
        aria-label="Report"
        value={text}
        rows={16}
        onFocus={(event) => event.currentTarget.select()}
        className={`${inputClass} resize-none font-mono text-xs leading-relaxed`}
      />
    </Dialog>,
    document.body,
  );
}

function Choice({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: string | number;
  options: (string | number)[][];
  onChange: (value: string) => void;
}) {
  return (
    <label className="block">
      <span className="mb-1.5 block text-sm text-ink-1">{label}</span>
      <select value={value} onChange={(event) => onChange(event.target.value)} className={inputClass}>
        {options.map(([option, text]) => (
          <option key={option} value={option}>
            {text}
          </option>
        ))}
      </select>
    </label>
  );
}

function Player({
  clip,
  onClose,
  onRun,
  onError,
}: {
  clip: Clip;
  onClose: () => void;
  onRun: (ask: Promise<ClipsOverview>) => Promise<boolean>;
  onError: (message: string) => void;
}) {
  const [name, setName] = useState<string | null>(null);
  const [deleting, setDeleting] = useState(false);
  // On the page's own layer the menu at the bottom would cover it.
  return createPortal(
    <Dialog
      title={clip.name}
      description={`${clip.game}, ${clip.width} × ${clip.height}, ${formatSize(clip.size)}`}
      onClose={onClose}
      wide
      footer={
        deleting ? (
          <>
            <p className="mr-auto self-center text-sm text-ink-1">Move this clip to the Recycle Bin?</p>
            <button type="button" className={ghostButton} onClick={() => setDeleting(false)}>
              Keep it
            </button>
            <button type="button" className={dangerButton} onClick={() => void onRun(clipsApi.remove(clip.id))}>
              <TrashIcon /> Delete
            </button>
          </>
        ) : (
          <>
            <button type="button" className={ghostButton} aria-pressed={clip.favourite}
              onClick={() => void onRun(clipsApi.favourite(clip.id, !clip.favourite))}>
              <HeartIcon filled={clip.favourite} /> Favourite
            </button>
            <button type="button" className={ghostButton} onClick={() => setName(clip.name)}>
              <PencilIcon /> Rename
            </button>
            <button type="button" className={ghostButton}
              onClick={() => void clipsApi.show(clip.id).catch((err) => onError(errorMessage(err)))}>
              <FolderIcon /> Show file
            </button>
            <button type="button" className={dangerButton} onClick={() => setDeleting(true)}>
              <TrashIcon /> Delete
            </button>
          </>
        )
      }
    >
      {/* Let go of the file while it is being renamed or deleted. */}
      {name === null && !deleting ? (
        <video src={clipSource(clip)} controls autoPlay className="aspect-video w-full rounded-card bg-black" />
      ) : name === null ? (
        <div className="aspect-video w-full rounded-card bg-black" />
      ) : (
        <form
          className="flex gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            void onRun(clipsApi.rename(clip.id, name)).then((done) => done && setName(null));
          }}
        >
          <input
            aria-label="Name of the clip"
            autoFocus
            value={name}
            maxLength={80}
            onChange={(event) => setName(event.target.value)}
            className={inputClass}
          />
          <button type="submit" className={primaryButton}>
            Save name
          </button>
        </form>
      )}
    </Dialog>,
    document.body,
  );
}
