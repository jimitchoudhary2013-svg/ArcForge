# Galideck

A desktop game launcher for Windows: finds your installed games, shows them as
one library, and starts them on this PC or offers them to Moonlight.

Tauri 2 (Rust backend) + React + TypeScript + Tailwind, with a SQLite library
database.

---

## What works now

- **Finding games.** Steam, Epic, GOG, Xbox, EA, Ubisoft Connect, Battle.net,
  Riot, Rockstar, Amazon Games and itch, read from what those launchers keep on
  this PC. Also any folder of other games, with uninstallers, redistributables
  and crash handlers left out and the likeliest program picked.
- **Keeping up.** It looks again when it opens, when you come back to it, and now
  and then in the background, but never while a game is running. A game you
  remove stays removed. An uninstalled one moves to "Not installed" and keeps
  its playtime.
- **Starting games** through the launcher they belong to, or directly, with
  arguments, working directory, administrator rights and commands before and
  after. A live timer, and **Force quit**.
- **Playtime that is actually correct**, see *Following a game* below.
- **Sunshine**: one switch offers the whole library to Moonlight, one switch per
  game leaves it out. See *Sunshine* below.
- **Discover** (`src-tauri/src/shop`): public lists and pages of Steam, Epic and
  GOG, kept for a while so they are asked little. None of these addresses is a
  documented interface, so every field is optional and one store changing costs
  one shelf.
- **Downloads** (`src-tauri/src/downloads.rs`): `steam://install`, then only what
  Steam's own files say. Nothing here can pause, cancel or guess.
- Covers and banners from the launchers' own caches, favourites, tags, search,
  sorting, dark and light themes, a notification area icon, starting with
  Windows.

Planned: Moonlight hosts as tabs, gamepad navigation, a list view, SteamGridDB.

---

## Building it from source (developers only)

**Just want to use Galideck? [Download it here](../README.md#download) instead.**
You need none of the steps below.

To build it yourself you need three things once: the Microsoft C++ build tools,
Rust, and Node.js. After that, building Galideck is two commands.

### 1. Rust and the C++ build tools

Go to **https://rustup.rs** and run `rustup-init.exe`.

If Visual Studio is not already on the machine, rustup offers to install the
Microsoft C++ build tools for you — **accept**. That covers both requirements in
one go. Press Enter at the prompts to take the defaults, then close and reopen
the terminal so `cargo` is on PATH.

Already have Rust? Make sure it uses the Microsoft toolchain:

```powershell
rustup default stable-msvc
```

If you would rather install the build tools separately:

```powershell
winget install -e --id Microsoft.VisualStudio.2022.BuildTools `
  --override "--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

### 2. Node.js and pnpm

```powershell
winget install -e --id OpenJS.NodeJS.LTS
```

Reopen the terminal, then:

```powershell
npm install -g pnpm
```

### 3. Check it all landed

```powershell
cargo --version
node --version
pnpm --version
```

Three version numbers means you are ready. WebView2 is already part of
Windows 11, so there is nothing to do there.

### 4. Build and run

Unzip the project somewhere with no spaces or OneDrive syncing in the path —
`C:\Dev\gamedeck` is ideal. Then:

```powershell
cd C:\Dev\gamedeck
pnpm install
pnpm tauri dev
```

The first Rust build takes roughly 5–15 minutes and prints a lot of
`Compiling ...` lines; that is normal and happens only once. The window opens by
itself when it finishes. Later starts take seconds.

### 5. Make a real installer (optional)

```powershell
pnpm tauri build
```

This writes `Galideck_0.5.0_x64-setup.exe` to
`src-tauri\target\release\bundle\nsis\`. It installs per-user, so it needs
no administrator rights, and it runs on any Windows 11 machine without Rust or
Node installed.

Only NSIS is built by default. MSI is also possible, but it needs the VBSCRIPT
optional Windows feature, which Windows 11 ships disabled — add `"msi"` to
`bundle.targets` in `src-tauri\tauri.conf.json` only if you actually want it.

### If something goes wrong

| Symptom | Cause |
|---|---|
| `link.exe not found` or `MSVC not found` | The C++ build tools are missing. Rerun rustup and accept the prerequisite prompt, or run the winget command above. |
| `cargo` or `pnpm` not recognised | The terminal was open before the install. Close it and open a new one. |
| `error: linker ... exit code 1104` | Antivirus or OneDrive is holding a file in `src-tauri\target`. Move the project out of OneDrive. |
| Build fails on `msi` | Remove `"msi"` from `bundle.targets`, or enable VBSCRIPT in Settings → Apps → Optional features. |

## Where your data lives

```
%APPDATA%\dev.gamedeck.app\
  library.db           SQLite database (WAL mode)
  covers\ heroes\ icons\   Galideck's own copies of the artwork
  profile.json         your public profile as last seen, for when you're offline
  sunshine\            covers in the form Sunshine wants
  sunshine-backups\    Sunshine's list as it was before each change (last 20)
```

Sign-ins are in Windows Credential Manager: Sunshine's as `GameDeck/Sunshine`, and
your Galideck account's as `ARCFORGE/Account`, from when Galideck was called that.
Deleting `library.db` starts a fresh library; the games themselves are never
touched.

---

## How it is put together

```
src/                     React + TypeScript frontend
  lib/api.ts             the ONLY place that calls invoke()
  lib/types.ts           TypeScript mirrors of the Rust models
  lib/views.ts           which games a page shows, and in which order
  hooks/                 library and streaming state, events, dropped covers
  components/            UI
src-tauri/
  migrations/            versioned SQL, embedded into the binary
  src/
    commands.rs          every callable entry point
    library.rs           the search for games in the background
    stores/              one file per launcher: where its games are listed,
                         and how it is asked to start one
    finder.rs            folders of games without a launcher
    art/                 covers, banners and icons
    launcher/            starting games and following them until they close
    account/             signing in with Google, staying signed in, the profile
    streaming.rs         keeping Sunshine in step with the library
    sunshine/            its API, its list file, and what has to change
    queries/             every SQL statement
    pc/                  registry, folders and drives; made up in tests
    secrets.rs           Windows Credential Manager
    error.rs             one error type, serialized to the UI with a `kind`
```

**All filesystem and process work happens in Rust.** The frontend's entire
capability surface is the function list in `src/lib/api.ts`; there is no SQL,
no path handling and no shelling out in the frontend.

**Nothing is executed unless it is in the library and you launched it.**
`launch_game` takes a game id, not a path, resolves the program or link from the
database, and verifies it exists before starting it. Ids from launcher files are
checked before they become part of a link or a command line.

### Following a game (why playtime is right)

A game starts inside a Windows **Job Object**. Everything it launches joins the
same job, so "is it still running?" becomes "is the job empty?". That survives
launchers that exit and leave the real game behind.

A game that belongs to Steam, Epic or another launcher is started by it, outside
our job. For that case Galideck looks for programs running from the game's
folder. Until one appears it says "Starting in Steam…", and that wait is not
playtime.
The same check decides what **Force quit** closes, so it is deliberately strict.
A program only counts when it started after you pressed Play, runs from the
game's folder, and that folder belongs to one game. In shared places such as
Downloads, `C:\Windows` or `steamapps\common`, only the exact file you launched
counts.

Playtime is added up while the game is seen running. Waiting for a launcher to
hand over is not counted, and neither is time the PC spent asleep. Progress is
saved every 30 seconds, so a crash or power cut costs at most half a minute.

Quitting Galideck never closes your game. If you close the window mid-game, it
offers to keep counting in the background and close itself when you stop playing.

### Your account

An account is optional; the library never needs one. **Continue with Google**
opens the browser (OAuth with PKCE) and waits for it at a random address on
`localhost` that only exists during the sign-in. The server is a Supabase
project, and its own rules decide who may see or change what. The key in
`account/cloud.rs` is Supabase's publishable one: it is meant to be public.

Only the refresh token is saved, in Windows Credential Manager. It works once, so
every renewal saves the next one. The access token stays in memory, and neither is
ever sent to the window. Without the internet you stay signed in; if the server
ended the sign-in, Galideck forgets it and asks again.

Supabase accepts any `http://localhost` address because its **Site URL** is
`http://localhost:3000`. If that ever changes, add `http://localhost:*/*` to its
**Redirect URLs**, or signing in stops working.

### Sunshine

With a sign-in, Galideck uses Sunshine's own API on `https://localhost:47990`.
Sunshine makes its own certificate, so Galideck remembers the one it saw when
you signed in and never sends the password to anything that shows another.

Without one it edits `apps.json`. That file is in Program Files, so Galideck
starts a second copy of itself as administrator, which accepts only a list that
matches the checksum it was given, saves it, and closes. This happens only after
you pressed the button; in the background Galideck never causes a prompt.

Either way the list is backed up first. Entries Galideck makes carry a
`gamedeck-id`. Anything without one is left alone, and so is an entry you edited
afterwards. Sunshine is only ever restarted after you agree to it.

### Database migrations

`sqlx::migrate!` embeds `migrations/` into the binary and records applied
versions in `_sqlx_migrations`. Later stages add new numbered files; existing
files are never edited, so an app update can never silently alter a library
that has already been migrated.

---

## Decisions worth knowing about

**Schema.** Normalized, with one `play_sessions` row per launch — total playtime
is `SUM(duration_s)`, which keeps per-day and per-week statistics available
without a future migration.

Favourites are the tag `favorite`, and the few new choices since 0.1 are rows in
`settings`, so 0.2 needed no migration at all.

`primary_exe_id` on `games` is the single source of truth for which executable
launches. The approved sketch also had an `is_primary` flag on
`game_executables`; carrying both invites the two disagreeing, so only the
foreign key was kept.

**sqlx rather than `tauri-plugin-sql`.** The plugin exists to let the *frontend*
run SQL, which the engineering requirements rule out ("the frontend only talks
to it through typed Tauri commands"). It wraps sqlx, so this uses sqlx directly
and keeps every statement in `queries/`. The schema is identical either way,
and nothing in the delivery plan depends on which is used — say the word if you
would rather have the plugin registered as well.

**Dynamic SQL is impossible by construction.** sqlx 0.9 accepts only
`&'static str` as a query, so user input can reach a query through bind
parameters alone.

---

**EA's encrypted list is left alone.** The EA app keeps its library encrypted.
Galideck reads the plain file every EA game has in its own folder instead of
breaking that open.

Titles are set in [Archivo](https://github.com/Omnibus-Type/Archivo), under the
SIL Open Font License.

---

## Tests

```powershell
npm test                                   # search, sorting, formatting
cargo test --manifest-path src-tauri\Cargo.toml
```

`src-tauri/tests/launcher.rs` starts, follows and force-quits real processes. The
unit tests read launcher files as those launchers really write them, on a
made-up PC.

Every push runs them on Windows, next to the installer build. After that,
`tests/windows/try.mjs` installs the finished app on a clean machine with a few
invented games and a real Sunshine, updates it from 0.1.1, and uses it: finding
games, playing, force quit, signing in, and putting everything back. Its pictures
are attached to the run.
