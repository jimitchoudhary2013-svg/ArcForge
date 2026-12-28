# GameDeck

A desktop game launcher for Windows 11: finds your installed games, shows them
as a browsable library, and launches them locally or over Moonlight.

Tauri 2 (Rust backend) + React + TypeScript + Tailwind, with a SQLite library
database.

---

## Stage 1 — what works now

- Library database with the full schema already in place (games, candidate
  executables, play sessions, tags, scan folders, remote hosts, Sunshine links,
  settings), created and migrated on first run.
- **Add game** by hand: pick an `.exe`, optionally set a title, launch
  arguments, working directory and "run as administrator".
- **Launch locally**: spawns the executable with its arguments and working
  directory, shows a live elapsed timer, and offers **Force quit**.
- **Playtime that is actually correct** — see *Process tracking* below.
- Per-game detail panel: edit title, arguments, working directory, tags,
  pre-launch and post-exit commands, hidden flag, and switch which executable
  is the launch target.
- Dark and light themes that follow the system setting, instant fuzzy search,
  sorting, and a missing-executable state when a game has been uninstalled.

Not yet (later stages): folder scanning, storefront manifest parsing, cover art,
Sunshine, Moonlight, gamepad navigation, tray.

---

## Installing it on Windows 11

You need three things once: the Microsoft C++ build tools, Rust, and Node.js.
After that, building GameDeck is two commands.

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

This writes `GameDeck_0.1.0_x64-setup.exe` to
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
  library.db        SQLite database (WAL mode)
  covers\           cover art (stage 3)
  heroes\           hero/banner art (stage 3)
```

Deleting `library.db` starts a fresh library; the games themselves are never
touched.

---

## How it is put together

```
src/                     React + TypeScript frontend
  lib/api.ts             the ONLY place that calls invoke()
  lib/types.ts           TypeScript mirrors of the Rust models
  hooks/useLibrary.ts    library state + backend event subscriptions
  components/            UI
src-tauri/
  migrations/            versioned SQL, embedded into the binary
  src/
    commands.rs          every callable entry point
    queries.rs           every SQL statement
    models.rs            row structs and DTOs
    db.rs                pool setup + migration runner
    launcher/
      mod.rs             spawn dispatch + the handoff decision (pure, tested)
      win.rs             Windows job objects, elevated launch
      scan.rs            install-folder process fallback
      other.rs           non-Windows build so the suite runs anywhere
    error.rs             one error type, serialized to the UI with a `kind`
```

**All filesystem and process work happens in Rust.** The frontend's entire
capability surface is the function list in `src/lib/api.ts`; there is no SQL,
no path handling and no shelling out in the frontend.

**Nothing is executed unless it is in the library and you launched it.**
`launch_game` takes a game id, not a path, resolves the executable from the
database, and verifies it exists before spawning.

### Process tracking (why playtime is right)

A game is launched into a Windows **Job Object**. Everything it starts inherits
the job, so "is it still running?" becomes "does the job still contain
processes?" — which survives the common case of a bootstrapper exiting and
handing off to the real game.

Two cases escape a job, and both are covered by a fallback that looks for live
processes under the game's install folder:

1. a storefront that was **already running** starts the game, so the process
   belongs to the storefront, not to us;
2. an **elevated** launch, which a non-elevated process cannot put in its job.

The decision itself (`launcher::decide`) is a pure function with unit tests,
including the specific case this exists to prevent: a launcher that exits after
four seconds must not record a four-second session. A short exit starts a grace
period during which a successor process is still looked for; a long session
that ends with an empty tree ends immediately.

The job is deliberately created *without* `KILL_ON_JOB_CLOSE`, so quitting
GameDeck never kills a game you are still playing. Sessions left open by a
crash are closed on the next start rather than inflating playtime forever.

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

`primary_exe_id` on `games` is the single source of truth for which executable
launches. The approved sketch also had an `is_primary` flag on
`game_executables`; carrying both invites the two disagreeing, so only the
foreign key was kept.

**sqlx rather than `tauri-plugin-sql`.** The plugin exists to let the *frontend*
run SQL, which the engineering requirements rule out ("the frontend only talks
to it through typed Tauri commands"). It wraps sqlx, so this uses sqlx directly
and keeps every statement in `queries.rs`. The schema is identical either way,
and nothing in the delivery plan depends on which is used — say the word if you
would rather have the plugin registered as well.

**Dynamic SQL is impossible by construction.** sqlx 0.9 accepts only
`&'static str` as a query, so user input can reach a query through bind
parameters alone.

---

## Tests

```powershell
cd src-tauri
cargo test
```

Covers the handoff decision table, Windows argument quoting, launch-argument
splitting, title inference from executable paths, and install-folder matching.
