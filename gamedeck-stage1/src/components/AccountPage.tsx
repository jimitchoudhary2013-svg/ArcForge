import { useMemo, useState } from "react";
import type { FormEvent, ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import logo from "../assets/icon.svg";
import type { Account } from "../hooks/useAccount";
import { monthOf, usernameProblem } from "../lib/account";
import { api } from "../lib/api";
import { play } from "../lib/sound";
import type { AccountStatus, GameView, Profile } from "../lib/types";
import { Avatar } from "./Avatar";
import { Section } from "./Controls";
import { buttonClass, dangerButton, Dialog, ghostButton, inputClass, primaryButton } from "./Dialog";
import { Cover } from "./GameCard";
import { SpinnerIcon, WarningIcon } from "./Icons";

interface AccountPageProps {
  account: Account;
  games: GameView[];
  onSignIn: () => void;
  onLeave: () => void;
}

/** Signing in, choosing a name, or the profile, whichever comes next. */
export function AccountPage({ account, games, onSignIn, onLeave }: AccountPageProps) {
  const { status } = account;
  if (!status) {
    return (
      <p className="flex min-h-screen items-center gap-3 px-9 text-sm text-ink-2" role="status">
        <SpinnerIcon className="text-accent" /> Looking for your account…
      </p>
    );
  }
  if (!status.signedIn) {
    return <SignIn account={account} games={games} onSignIn={onSignIn} onLeave={onLeave} />;
  }
  if (status.profile) {
    return <ProfilePage account={account} status={status} profile={status.profile} />;
  }
  return status.offline ? (
    <div className="flex min-h-screen max-w-2xl flex-col justify-center px-9 pb-32">
      <h1 className="shout text-[clamp(2.8rem,6.5vw,5.5rem)] text-ink-1">No connection</h1>
      <p className="mt-6 max-w-prose text-[15px] leading-relaxed text-ink-2">
        You're signed in, but ARCFORGE's server can't be reached. Your games work as always.
      </p>
      <div className="mt-8">
        <button type="button" onClick={() => void account.refresh()} className={primaryButton}>
          Try again
        </button>
      </div>
    </div>
  ) : (
    <ChooseName account={account} status={status} games={games} onLeave={onLeave} />
  );
}

/** Words on the left, the person's own shelf on the right. */
function Stage({ games, children }: { games: GameView[]; children: ReactNode }) {
  return (
    <div className="relative flex min-h-screen items-center overflow-hidden">
      <Shelf games={games} />
      <div className="relative w-[min(34rem,100%)] px-9 py-10 lg:ml-[4vw]">{children}</div>
    </div>
  );
}

function Shelf({ games }: { games: GameView[] }) {
  const columns = useMemo(() => {
    const covers = games.filter((game) => game.coverPath && !game.hidden).slice(0, 24);
    if (covers.length < 4) return null;
    return [0, 1, 2, 3].map((column) =>
      Array.from({ length: 5 }, (_, row) => covers[(row * 4 + column + row) % covers.length]),
    );
  }, [games]);
  if (!columns) {
    return (
      <img
        src={logo}
        alt=""
        className="absolute -right-[6vw] top-1/2 h-[92vh] -translate-y-1/2 opacity-90 max-lg:opacity-15"
      />
    );
  }
  return (
    <div
      aria-hidden="true"
      className="hero-in pointer-events-none absolute -right-[7vw] -top-[22vh] flex h-[145vh] w-[62vw] rotate-[9deg] gap-5 [mask-image:linear-gradient(100deg,transparent_4%,#000_48%)] max-lg:opacity-25"
    >
      {columns.map((column, index) => (
        <div
          key={index}
          className="flex flex-1 flex-col gap-5"
          style={{ transform: `translateY(${[-6, 5, -11, 1][index]}vh)` }}
        >
          {column.map((game, row) => (
            <div key={row} className="aspect-[2/3] overflow-hidden rounded-card">
              <Cover game={game} />
            </div>
          ))}
        </div>
      ))}
    </div>
  );
}

function Problem({ text }: { text: string | null }) {
  if (!text) return null;
  return (
    <p
      role="alert"
      className="mt-6 flex items-start gap-3 rounded-2xl bg-surface-2 px-4 py-3 text-sm leading-relaxed text-ink-1"
    >
      <WarningIcon className="mt-0.5 shrink-0 text-danger" /> {text}
    </p>
  );
}

const quiet = `${buttonClass} text-ink-2 hover:bg-surface-2 hover:text-ink-1`;

function SignIn({ account, games, onSignIn, onLeave }: AccountPageProps) {
  if (account.waiting) {
    return (
      <Stage games={games}>
        <div key="waiting" className="page-in">
          <h1 className="shout text-[clamp(2.6rem,min(6.4vw,10.5vh),6rem)] text-ink-1">Over to your browser</h1>
          <p className="mt-7 flex items-start gap-3 text-[15px] leading-relaxed text-ink-2" role="status">
            <SpinnerIcon className="mt-1 shrink-0 text-accent" />
            Choose your Google account there. ARCFORGE goes on by itself as soon as you're done.
          </p>
          <div className="mt-9 flex flex-wrap gap-2.5">
            <button type="button" onClick={account.openPage} className={ghostButton}>
              Open the page again
            </button>
            <button type="button" onClick={account.cancel} className={quiet}>
              Cancel
            </button>
          </div>
          <Problem text={account.problem} />
        </div>
      </Stage>
    );
  }
  return (
    <Stage games={games}>
      <h1 className="shout text-[clamp(3rem,min(7.6vw,12.5vh),7.4rem)] text-ink-1">Put your name on it</h1>
      <p className="mt-7 max-w-md text-[15px] leading-relaxed text-ink-2">
        Sign in to get your own ARCFORGE name and picture. Your games and playtime stay on this PC,
        with or without an account.
      </p>
      <Problem text={account.problem} />
      <div className="mt-9 flex flex-wrap items-center gap-2.5">
        <button
          type="button"
          onClick={() => {
            play("tap");
            onSignIn();
          }}
          className="charged focusable rounded-full px-8 py-4 text-base font-bold"
        >
          Continue with Google
        </button>
        <button type="button" onClick={onLeave} className={quiet}>
          Not now
        </button>
      </div>
      <p className="mt-6 max-w-sm text-xs leading-relaxed text-ink-2">
        This opens your browser. ARCFORGE never sees your Google password.
      </p>
    </Stage>
  );
}

function ChooseName({
  account,
  status,
  games,
  onLeave,
}: {
  account: Account;
  status: AccountStatus;
  games: GameView[];
  onLeave: () => void;
}) {
  const [username, setUsername] = useState("");
  const [name, setName] = useState([...(status.suggestedName ?? "")].slice(0, 32).join(""));
  const [oldEnough, setOldEnough] = useState(false);
  const [tried, setTried] = useState(false);
  const wrong = usernameProblem(username);
  const nameless = name.trim() === "";
  // Someone still typing isn't wrong yet.
  const showWrong = wrong && (tried || (username.length > 0 && !wrong.startsWith("Use at least")));

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setTried(true);
    if (wrong || nameless || !oldEnough) return;
    if (await account.change(() => api.createProfile(username, name.trim(), oldEnough))) play("open");
  };

  return (
    <Stage games={games}>
      <form onSubmit={(event) => void submit(event)} noValidate>
        <h1 className="shout text-[clamp(2.6rem,min(6.4vw,10.5vh),6rem)] text-ink-1">Who's playing?</h1>
        <label className="mt-9 block max-w-md">
          <span className="mb-1.5 block text-sm font-medium text-ink-1">Username</span>
          <span className="relative block">
            <span className="pointer-events-none absolute left-3.5 top-1/2 -translate-y-1/2 text-ink-3">
              @
            </span>
            <input
              value={username}
              onChange={(event) => {
                setUsername(event.target.value.toLowerCase());
                account.forgive();
              }}
              autoFocus
              spellCheck={false}
              autoComplete="off"
              maxLength={30}
              aria-invalid={Boolean(showWrong)}
              aria-describedby="username-hint"
              className={`${inputClass} py-3 pl-8 text-base`}
            />
          </span>
          <span
            id="username-hint"
            className={`mt-1.5 block text-xs ${showWrong ? "text-danger" : "text-ink-2"}`}
          >
            {showWrong ? wrong : "This one is only yours, and you can't change it later."}
          </span>
        </label>
        <label className="mt-5 block max-w-md">
          <span className="mb-1.5 block text-sm font-medium text-ink-1">Name people see</span>
          <input
            value={name}
            onChange={(event) => setName(event.target.value)}
            maxLength={32}
            autoComplete="off"
            aria-invalid={tried && nameless}
            className={`${inputClass} py-3 text-base`}
          />
          <span className={`mt-1.5 block text-xs ${tried && nameless ? "text-danger" : "text-ink-2"}`}>
            {tried && nameless
              ? "Write a name."
              : "Anyone with an account can see this. It doesn't have to be your real name."}
          </span>
        </label>
        <label className="mt-6 flex max-w-md items-start gap-3 text-sm text-ink-1">
          <input
            type="checkbox"
            checked={oldEnough}
            onChange={(event) => setOldEnough(event.target.checked)}
            className="focusable mt-0.5 h-4.5 w-4.5 shrink-0 accent-accent"
          />
          <span>
            I'm 13 or older.
            {tried && !oldEnough && (
              <span className="mt-0.5 block text-xs text-danger">
                You need to be at least 13 to have an account.
              </span>
            )}
          </span>
        </label>
        <Problem text={account.problem} />
        <div className="mt-8 flex flex-wrap items-center gap-2.5">
          <button
            type="submit"
            disabled={account.busy}
            className="charged focusable flex items-center gap-2 rounded-full px-8 py-4 text-base font-bold disabled:cursor-progress"
          >
            {account.busy && <SpinnerIcon />} Create profile
          </button>
          <button type="button" onClick={onLeave} className={quiet}>
            Later
          </button>
        </div>
        <p className="mt-6 text-xs text-ink-2">
          Signed in as {status.email}.{" "}
          <button
            type="button"
            onClick={() => void account.change(() => api.signOut(false))}
            className="focusable rounded underline underline-offset-2 hover:text-ink-1"
          >
            Use another account
          </button>
        </p>
      </form>
    </Stage>
  );
}

function ProfilePage({
  account,
  status,
  profile,
}: {
  account: Account;
  status: AccountStatus;
  profile: Profile;
}) {
  const [name, setName] = useState(profile.displayName);
  const [leavingAll, setLeavingAll] = useState(false);
  const off = account.busy || status.offline;
  const renamed = name.trim() !== "" && name.trim() !== profile.displayName;

  const choosePicture = async () => {
    const picked = await open({
      multiple: false,
      title: "Choose your picture",
      filters: [{ name: "Pictures", extensions: ["jpg", "jpeg", "png", "webp"] }],
    });
    if (typeof picked === "string") await account.change(() => api.setProfilePicture(picked));
  };

  return (
    <div className="max-w-4xl px-9 pb-36 pt-32">
      <div className="flex flex-wrap items-center gap-x-10 gap-y-6">
        <div className="relative">
          <Avatar
            profile={profile}
            className="h-44 w-44 shadow-[0_0_0_5px_var(--color-surface-0),0_0_0_8px_var(--color-accent)]"
          />
          {account.busy && (
            <span className="absolute inset-0 flex items-center justify-center rounded-full bg-black/55 text-3xl text-white">
              <SpinnerIcon />
            </span>
          )}
        </div>
        <div className="min-w-0 flex-1">
          <h1 className="shout break-words text-[clamp(2.6rem,6vw,5.4rem)] text-ink-1">
            {profile.displayName}
          </h1>
          <p className="mt-4 text-base text-ink-2">@{profile.username}</p>
          <p className="mt-1 text-sm text-ink-2">On ARCFORGE since {monthOf(profile.since)}</p>
        </div>
      </div>

      {status.offline && (
        <p className="mt-8 text-sm text-ink-2" role="status">
          There's no connection to ARCFORGE's server, so your profile can't be changed right now.
        </p>
      )}
      <Problem text={account.problem} />

      <div className="mt-10">
        <Section title="Picture">
          <div className="flex flex-wrap gap-2.5">
            <button type="button" disabled={off} onClick={() => void choosePicture()} className={ghostButton}>
              Choose a picture
            </button>
            {status.hasGooglePicture && (
              <button
                type="button"
                disabled={off}
                onClick={() => void account.change(api.useGooglePicture)}
                className={ghostButton}
              >
                Use my Google picture
              </button>
            )}
            {profile.picture && (
              <button
                type="button"
                disabled={off}
                onClick={() => void account.change(api.removeProfilePicture)}
                className={dangerButton}
              >
                Remove
              </button>
            )}
          </div>
          <p className="mt-3 max-w-prose text-xs leading-relaxed text-ink-2">
            Anyone who has the link to your picture can open it.
          </p>
        </Section>

        <Section title="Name people see">
          <form
            className="flex max-w-lg gap-2.5"
            onSubmit={(event) => {
              event.preventDefault();
              if (renamed) void account.change(() => api.renameProfile(name.trim()));
            }}
          >
            <input
              value={name}
              onChange={(event) => setName(event.target.value)}
              maxLength={32}
              disabled={off}
              aria-label="Name people see"
              className={inputClass}
            />
            <button type="submit" disabled={off || !renamed} className={primaryButton}>
              Save
            </button>
          </form>
        </Section>

        <Section
          title="Sign-in"
          intro={
            status.email
              ? `You sign in with Google as ${status.email}. Only you can see that address here.`
              : "You sign in with Google."
          }
        >
          <div className="flex flex-wrap gap-2.5">
            <button
              type="button"
              disabled={account.busy}
              onClick={() => void account.change(() => api.signOut(false))}
              className={ghostButton}
            >
              Sign out
            </button>
            <button type="button" disabled={off} onClick={() => setLeavingAll(true)} className={dangerButton}>
              Sign out on every PC
            </button>
          </div>
        </Section>
      </div>

      {leavingAll && (
        <Dialog
          title="Sign out on every PC?"
          onClose={() => setLeavingAll(false)}
          footer={
            <>
              <button type="button" onClick={() => setLeavingAll(false)} className={ghostButton}>
                Cancel
              </button>
              <button
                type="button"
                data-autofocus
                onClick={() => {
                  setLeavingAll(false);
                  void account.change(() => api.signOut(true));
                }}
                className={primaryButton}
              >
                Sign out everywhere
              </button>
            </>
          }
        >
          <p className="text-sm leading-relaxed text-ink-2">
            This PC signs out now. Other PCs can stay signed in for up to an hour. Your games,
            profile and picture stay as they are.
          </p>
        </Dialog>
      )}
    </div>
  );
}
