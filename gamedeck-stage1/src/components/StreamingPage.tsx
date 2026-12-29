import { useState } from "react";
import type { ReactNode } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api } from "../lib/api";
import type { SunshineStatus } from "../lib/types";
import type { Streaming } from "../hooks/useStreaming";
import { Section, Switch } from "./Controls";
import { Dialog, Field, dangerButton, ghostButton, inputClass, primaryButton } from "./Dialog";
import { CheckIcon, OpenIcon, SpinnerIcon, WarningIcon } from "./Icons";

const GET_SUNSHINE = "https://github.com/LizardByte/Sunshine/releases/latest";
const GET_MOONLIGHT = "https://moonlight-stream.org";

export function StreamingPage({
  streaming,
  onError,
}: {
  streaming: Streaming;
  onError: (message: string) => void;
}) {
  const { status, open } = streaming;
  const visit = (url: string) => () =>
    void openUrl(url).catch(() => onError(`Your browser could not be opened. The page is ${url}`));

  if (!status) return <p className="text-sm text-ink-2">Checking Sunshine and Moonlight…</p>;
  const { sunshine } = status;

  return (
    <div className="max-w-3xl pb-10">
      <h1 className="shout text-[clamp(2.8rem,7vw,6rem)] text-ink-1">Play on your TV</h1>
      <p className="mt-5 max-w-prose text-[15px] leading-relaxed text-ink-2">
        Your PC runs the game and sends the picture to a TV, phone, tablet or another PC.
        Sunshine does the sending, Moonlight does the receiving. Both are free.
      </p>

      <div className="mt-7">
        <Section
          title="Send games from this PC"
          intro={sunshine ? undefined : "Install Sunshine here, then come back to this page."}
        >
          {sunshine ? (
            <Sunshine sunshine={sunshine} streaming={streaming} />
          ) : (
            <button type="button" onClick={visit(GET_SUNSHINE)} className={primaryButton}>
              <OpenIcon /> Get Sunshine
            </button>
          )}
        </Section>

        <Section
          title="Connect your TV or phone"
          intro="You only do this once for each device."
        >
          <ol className="max-w-prose list-decimal space-y-2 pl-5 text-sm leading-relaxed text-ink-1 marker:text-ink-3">
            <li>
              Install Moonlight on it from its app store. Both devices need to be on the same
              network.
            </li>
            <li>Open Moonlight and pick this PC. It shows a PIN.</li>
            <li>
              Enter that PIN on{" "}
              {sunshine ? (
                <button
                  type="button"
                  onClick={() => void open(api.openSunshine)}
                  className="focusable rounded font-medium text-accent underline underline-offset-2"
                >
                  Sunshine's page
                </button>
              ) : (
                "Sunshine's page"
              )}
              , under PIN. Your browser warns about its certificate, because Sunshine makes its
              own. That is expected here.
            </li>
            <li>Pick a game in Moonlight.</li>
          </ol>
        </Section>

        <Section
          title="Play games from another PC here"
          intro={
            status.moonlightInstalled
              ? "Moonlight is installed. Open it and pick the PC that has the game."
              : "Install Moonlight on this PC to play games that run on another one."
          }
        >
          {status.moonlightInstalled ? (
            <button
              type="button"
              onClick={() => void open(api.openMoonlight)}
              className={ghostButton}
            >
              <OpenIcon /> Open Moonlight
            </button>
          ) : (
            <button type="button" onClick={visit(GET_MOONLIGHT)} className={ghostButton}>
              <OpenIcon /> Get Moonlight
            </button>
          )}
        </Section>
      </div>
    </div>
  );
}

function Sunshine({
  sunshine,
  streaming,
}: {
  sunshine: SunshineStatus;
  streaming: Streaming;
}) {
  const { busy, change, open } = streaming;
  const [askRestart, setAskRestart] = useState(false);
  /** Where the switch is going. The first time takes a while. */
  const [switching, setSwitching] = useState<boolean | null>(null);
  const games = (count: number) => `${count} ${count === 1 ? "game" : "games"}`;
  const nothingShared = !sunshine.automatic && sunshine.listed === 0 && sunshine.waiting === 0;

  return (
    <div className="space-y-5">
      <Switch
        label="Add my games to Moonlight automatically"
        hint="Everything in your library shows up in Moonlight with its cover, and new games follow by themselves. To leave one out, press Edit on its page."
        checked={switching ?? sunshine.automatic}
        disabled={busy}
        onChange={(on) => {
          setSwitching(on);
          void change(() => api.setSunshineAutomatic(on)).then(() => setSwitching(null));
        }}
      />

      {switching !== null ? (
        <p role="status" className="flex items-center gap-2.5 text-sm text-ink-2">
          <SpinnerIcon className="text-accent" />
          {switching ? "Adding your games and their covers…" : "Taking your games out…"}
        </p>
      ) : sunshine.problem ? (
        <Note tone="warn">
          {sunshine.problem}
          {sunshine.signedInAs && (
            <button
              type="button"
              disabled={busy}
              onClick={() => void change(api.updateSunshine)}
              className={`${ghostButton} mt-3`}
            >
              Try again
            </button>
          )}
        </Note>
      ) : sunshine.waiting > 0 ? (
        <Note tone="warn">
          {sunshine.waiting === 1 ? "1 change is" : `${sunshine.waiting} changes are`} ready to
          be saved to Sunshine. Its list is protected, so Windows will ask for permission.
          <button
            type="button"
            disabled={busy}
            onClick={() => void change(api.updateSunshine)}
            className={`${primaryButton} mt-3`}
          >
            {busy ? "Saving…" : "Save to Sunshine"}
          </button>
        </Note>
      ) : sunshine.needsRestart ? (
        <Note tone="warn">
          {games(sunshine.listed)} saved. This version of Sunshine shows changes after a restart.
          <button
            type="button"
            disabled={busy}
            onClick={() => setAskRestart(true)}
            className={`${primaryButton} mt-3`}
          >
            {busy ? "Restarting…" : "Restart Sunshine"}
          </button>
        </Note>
      ) : nothingShared ? null : (
        <Note tone="good">
          {games(sunshine.listed)} ready in Moonlight.
          {!sunshine.running && " Sunshine isn't running right now, so start it before you play."}
        </Note>
      )}

      {sunshine.signedInAs !== null && !sunshine.problem ? (
        <p className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-ink-2">
          Signed in to Sunshine as {sunshine.signedInAs}.
          <button
            type="button"
            disabled={busy}
            onClick={() => void change(api.signOutOfSunshine)}
            className="focusable rounded font-medium text-accent underline underline-offset-2"
          >
            Sign out
          </button>
        </p>
      ) : (
        <SignIn sunshine={sunshine} streaming={streaming} />
      )}

      <button type="button" onClick={() => void open(api.openSunshine)} className={ghostButton}>
        <OpenIcon /> {sunshine.running ? "Open Sunshine's page" : "Start Sunshine"}
      </button>

      {askRestart && (
        <Dialog
          title="Restart Sunshine?"
          onClose={() => setAskRestart(false)}
          footer={
            <>
              <button
                type="button"
                data-autofocus={sunshine.streamingNow || undefined}
                className={ghostButton}
                onClick={() => setAskRestart(false)}
              >
                Not now
              </button>
              <button
                type="button"
                data-autofocus={!sunshine.streamingNow || undefined}
                className={sunshine.streamingNow ? dangerButton : primaryButton}
                onClick={() => {
                  setAskRestart(false);
                  void change(api.restartSunshine);
                }}
              >
                {sunshine.streamingNow ? "End the stream and restart" : "Restart Sunshine"}
              </button>
            </>
          }
        >
          <p className="text-sm text-ink-1">
            {sunshine.streamingNow
              ? "Someone is playing over Moonlight right now. Restarting ends their stream and can close the game, so let them save first."
              : "It takes a few seconds. Nobody is playing over Moonlight right now."}
          </p>
        </Dialog>
      )}
    </div>
  );
}

/**
 * Signing in lets Galideck talk to Sunshine directly. It works without, but
 * then Windows asks for permission every time.
 */
function SignIn({
  sunshine,
  streaming,
}: {
  sunshine: SunshineStatus;
  streaming: Streaming;
}) {
  // A sign-in that stopped working only needs the password again.
  const again = sunshine.signedInAs;
  const [username, setUsername] = useState(again ?? "");
  const [password, setPassword] = useState("");
  const { busy, change } = streaming;

  return (
    <details
      open={again !== null}
      className="rounded-xl border border-line bg-surface-1 px-4 py-3"
    >
      <summary className="focusable cursor-pointer rounded text-sm font-medium text-ink-1">
        {again === null
          ? "Sign in to Sunshine, so Windows doesn't have to ask every time"
          : "Sign in to Sunshine again"}
      </summary>
      <form
        className="mt-4 max-w-sm"
        onSubmit={(event) => {
          event.preventDefault();
          void change(() => api.signInToSunshine(username, password)).then((done) => {
            if (done) setPassword("");
          });
        }}
      >
        <Field label="User name">
          <input
            value={username}
            onChange={(event) => setUsername(event.target.value)}
            autoComplete="off"
            spellCheck={false}
            className={inputClass}
          />
        </Field>
        <Field
          label="Password"
          hint="The ones you chose on Sunshine's page. The password is kept by Windows Credential Manager and only ever sent to Sunshine on this PC."
        >
          <input
            type="password"
            value={password}
            onChange={(event) => setPassword(event.target.value)}
            autoComplete="off"
            className={inputClass}
          />
        </Field>
        <button
          type="submit"
          disabled={busy || !username || !password || !sunshine.running}
          className={primaryButton}
        >
          {busy ? "Signing in…" : "Sign in"}
        </button>
        {!sunshine.running && (
          <p className="mt-2 text-xs text-ink-2">Start Sunshine first.</p>
        )}
      </form>
    </details>
  );
}

function Note({ tone, children }: { tone: "good" | "warn"; children: ReactNode }) {
  const Icon = tone === "good" ? CheckIcon : WarningIcon;
  return (
    <div className="flex gap-3 rounded-xl bg-surface-2 px-4 py-3.5 text-sm leading-relaxed text-ink-1">
      <Icon className={`mt-0.5 shrink-0 ${tone === "good" ? "text-good" : "text-warn"}`} />
      <div className="flex min-w-0 flex-col items-start">{children}</div>
    </div>
  );
}
