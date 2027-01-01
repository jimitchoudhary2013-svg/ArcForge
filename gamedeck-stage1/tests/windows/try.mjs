// Uses the installed app on a real Windows machine the way a person would, next
// to a real Sunshine, and takes a picture of every step. See make-games.ps1 for
// the games it finds. Only runs on GitHub Actions: it changes the machine.
//
//   node try.mjs <new installer> <folder for pictures> [older installer]
import { execFileSync, spawn } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import https from "node:https";
import { join } from "node:path";
import { Window, sleep, until } from "./devtools.mjs";

if (!process.env.GITHUB_ACTIONS) throw new Error("Only for GitHub Actions.");
const [installer, pictures, older] = process.argv.slice(2);
mkdirSync(pictures, { recursive: true });

const NEW = join(process.env.LOCALAPPDATA, "Radium", "Radium.exe");
/** What Radium was called until 0.6.1. */
const OLD = join(process.env.LOCALAPPDATA, "Galideck", "Galideck.exe");
let exe = NEW;
const DATA = join(process.env.APPDATA, "dev.gamedeck.app");
const PORT = 9333;
const SUNSHINE = "C:\\Program Files\\Sunshine";
// Made up here, for a Sunshine that is thrown away in a few minutes.
const LOGIN = { user: "tester", password: "only for this test 1$" };

let failures = 0;
const VERSION = JSON.parse(readFileSync("package.json", "utf8")).version.replace("+", ".");
function check(what, ok, seen) {
  console.log(`${ok ? "  ok  " : " FAIL "} ${what}${ok ? "" : `\n        saw: ${JSON.stringify(seen)}`}`);
  if (!ok) failures += 1;
}

async function step(name, work) {
  console.log(`\n${name}`);
  try {
    await work();
  } catch (err) {
    failures += 1;
    console.log(` FAIL  ${err.message}`);
    await app?.picture(join(pictures, `problem-${failures}.png`)).catch(() => {});
    console.log(`        on screen: ${JSON.stringify(await app?.text().catch(() => ""))}`);
    if (/sunshine/i.test(name)) {
      console.log(powershell(`"service: $((Get-Service SunshineService).Status), now $(Get-Date -Format HH:mm:ss)"
        Get-CimInstance Win32_Process -Filter "Name like 'sunshine%' or Name = 'WerFault.exe'" | ForEach-Object {
          "$($_.Name) $($_.ProcessId), started $($_.CreationDate.ToString('HH:mm:ss')): $($_.CommandLine)" }
        Get-Content '${SUNSHINE}\\config\\sunshine.log' -Tail 40 -ErrorAction SilentlyContinue`));
    }
  }
  // Even if the step worked out, the page should not have complained.
  if (app?.errors.length) check("the page has no errors", false, app.errors.splice(0));
}

/** What Windows starts at sign-in, for this user or for everyone. */
const startsAtSignIn = (name) =>
  powershell(`'HKCU:', 'HKLM:' | ForEach-Object {
    (Get-ItemProperty "$_\\Software\\Microsoft\\Windows\\CurrentVersion\\Run" -ErrorAction SilentlyContinue).${name} }`);

const powershell = (command) =>
  execFileSync("powershell", ["-NoProfile", "-Command", command], { encoding: "utf8" }).trim();

/** The whole screen, with whatever Windows itself put there. */
function desktop(name) {
  const file = join(process.cwd(), pictures, `${name}.png`);
  powershell(`Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    [System.Drawing.Graphics]::FromImage($image).CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $image.Save('${file}')`);
}
const running = (name) => powershell(`@(Get-Process ${name} -ErrorAction SilentlyContinue).Count`) !== "0";

function install(file) {
  execFileSync(file, ["/S"], { stdio: "inherit" });
}

let app;
async function open(...args) {
  spawn(exe, args, { detached: true, stdio: "ignore" }).unref();
  try {
    app = await Window.open(PORT);
  } catch (err) {
    desktop("not-opened");
    console.log(powershell("Get-CimInstance Win32_Process -Filter \"Name like '%webview2%' or Name = 'Galideck.exe' or Name = 'Radium.exe'\" | ForEach-Object { $_.CommandLine }"));
    console.log(` FAIL  ${err.message}`);
    process.exit(1);
  }
}

// Lets the test press buttons inside the window. As administrator, which is what
// these machines run everything as, WebView2 only takes this from here.
powershell(`New-Item -Force 'HKLM:\\Software\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments' | Out-Null
  'Galideck.exe', 'Radium.exe' | ForEach-Object {
    Set-ItemProperty 'HKLM:\\Software\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments' $_ '--remote-debugging-port=${PORT} --use-fake-device-for-media-stream --autoplay-policy=no-user-gesture-required' }`);

// Edge would show its own welcome instead of the page.
powershell(`if (!(Test-Path 'HKLM:\\Software\\Policies\\Microsoft\\Edge')) { New-Item 'HKLM:\\Software\\Policies\\Microsoft\\Edge' | Out-Null }
  Set-ItemProperty 'HKLM:\\Software\\Policies\\Microsoft\\Edge' HideFirstRunExperience 1 -Type DWord`);

// The stores are out of reach on purpose: what the app does without them is
// worth testing, and they are not there for a test to lean on.
const HOSTS = "C:\\Windows\\System32\\drivers\\etc\\hosts";
const reachable = readFileSync(HOSTS, "utf8");
appendFileSync(HOSTS, ["store.steampowered.com", "store-site-backend-static.ak.epicgames.com", "catalog.gog.com"].map((host) => `\r\n127.0.0.1 ${host}`).join("") + "\r\n");

async function quit() {
  app.command("quit_now").catch(() => {});
  await until("the app to close", () => !running("Galideck") && !running("Radium"), 20);
  app.close();
  app = undefined;
}

const shows = async (wanted) => {
  const now = await titles();
  return wanted.every((title) => now.includes(title));
};
const titles = () => app.run(`[...document.querySelectorAll("[data-game-id] h3")].map((h) => h.innerText).sort()`);
const card = (title) =>
  app.run(`[...document.querySelectorAll("[data-game-id]")].find((c) => c.querySelector("h3").innerText === ${JSON.stringify(title)})?.innerText`);

function sunshine(path, options = {}) {
  return new Promise((ok, no) => {
    const request = https.request(
      `https://localhost:47990${path}`,
      // A connection that stays open would keep Sunshine from closing.
      { rejectUnauthorized: false, auth: `${LOGIN.user}:${LOGIN.password}`, agent: false, ...options },
      (response) => {
        let body = "";
        response.on("data", (part) => (body += part));
        response.on("end", () => ok({ status: response.statusCode, body }));
      },
    );
    request.on("error", no);
    request.end();
  });
}
const offered = async () => JSON.parse((await sunshine("/api/apps")).body).apps;

// ---------------------------------------------------------------- installing

if (older) {
  await step("Galideck, from before the new name, with a game in it", async () => {
    install(older);
    exe = OLD;
    await open();
    await app.command("add_game", {
      game: { exePath: "C:\\Loose Games\\Pocket Golf\\PocketGolf.exe", title: "My own title" },
    });
    await app.command("start_with_windows", { on: true });
    await quit();
    exe = NEW;
    check("the library was made", existsSync(join(DATA, "library.db")));
  });
}

await step("Installing", async () => {
  install(installer);
  check("the app is there", existsSync(NEW));
  if (older) {
    check("Galideck is gone", !existsSync(OLD));
    check("it is no longer in Windows' list of apps", powershell("(Test-Path 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Galideck')") === "False");
    const moved = startsAtSignIn("Radium");
    check("it still starts with Windows, under its new name", moved.includes("Radium.exe") && moved.includes("--hidden") && startsAtSignIn("Galideck") === "", [moved, startsAtSignIn("Galideck")]);
  }
  const listed = powershell(`(Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Radium').DisplayVersion`);
  check(`Windows lists it as ${VERSION}`, listed === VERSION, listed);
  const version = powershell(`(Get-Item '${NEW}').VersionInfo.ProductVersion`);
  console.log(`       version ${version}, ${Math.round(statSync(installer).size / 1e5) / 10} MB installer`);
  await open();
  await app.picture(join(pictures, "0-first.png"));
});

// ----------------------------------------------------------------- signing in

// Nobody signs in to Google here, so this goes as far as Google's own page. The
// rest is in src/account/tests.rs, which also runs on Windows, with the real
// Credential Manager.
await step("The sign-in screen, once, by itself", async () => {
  if (older) {
    // Galideck already offered it, and Radium remembers that.
    await sleep(4000);
    check("it doesn't ask again after the update", !(await app.text()).includes("Put your name on it"), await app.text());
    await app.press("Sign in to Radium");
  }
  await app.says("Put your name on it", 30);
  await sleep(1500);
  await app.picture(join(pictures, "0a-sign-in.png"));
  await app.press("Continue with Google");
  await app.says("Over to your browser", 15);
  const doors = () => powershell(`(Get-NetTCPConnection -State Listen -OwningProcess (Get-Process Radium).Id -ErrorAction SilentlyContinue).LocalAddress`).split(/\s+/).filter(Boolean);
  const listening = doors();
  check("only this PC can reach the way back", listening.length > 0 && listening.every((one) => ["127.0.0.1", "::1"].includes(one)), listening);
  await until("a browser", () => running("msedge") || running("chrome") || running("firefox"), 30);
  await sleep(9000);
  desktop("0b-browser");
  await app.press("Cancel");
  await app.says("Put your name on it", 10);
  await until("the way back to be closed", () => doors().length === 0, 10);
  const slid = await app.run(`[...document.querySelectorAll("main, main *")].filter((e) => e.scrollTop > 0).length`);
  check("the screen didn't slide", slid === 0, slid);
  check("nothing went wrong on screen", !/said no|didn't work|can't be reached/.test(await app.text()), await app.text());
  powershell("Get-Process msedge, chrome, firefox -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue; exit 0");
  await app.press("Not now");
  await quit();
  await open();
  await sleep(4000);
  const text = await app.text();
  check("it doesn't ask a second time", !text.includes("Put your name on it") && text.includes("Sign in"), text);
});

// ------------------------------------------------------------- finding games

/** What make-games.ps1 put there, and whose it is. */
const SOURCES = {
  "Cinder Valley": "steam", "Lantern Bay": "steam", "Moss and Iron": "steam",
  "Night Tram": "steam", "Star Courier": "steam", Switchback: "steam",
  Fathom: "epic", "Hollow Orchard": "gog", "Ember Pass": "ubisoft",
  "Glass Meridian": "ea", Kitefall: "xbox", "Paper Fleet": "battlenet",
  "Marble Kingdom": "riot", "Copper Crown": "rockstar", "Signal Ridge": "amazon",
  "Little Lighthouse": "itch",
};
const FOUND = Object.keys(SOURCES);
const library = () => app.command("list_games", { includeHidden: true });
const find = async (title) => (await library()).find((game) => game.title === title);
// Written by Valve's own tool, if it could be downloaded.
const VALVE = "Steamworks SDK Redist";
const hasValve = existsSync("C:\\steamcmd\\steamapps\\appmanifest_1007.acf");

await step("Games appear by themselves", async () => {
  await until("a game", async () => (await library()).length > (older ? 1 : 0), 60);
  await app.press("Library");
  await until("all games", () => shows(FOUND), 60);
  if (older) check("the game from the older version is still there", (await titles()).includes("My own title"), await titles());
  await until("the covers", () =>
    app.run(`(() => {
      const covers = [...document.querySelectorAll("[data-game-id] img")];
      return covers.length >= 8 && covers.every((i) => i.complete && i.naturalWidth > 0);
    })()`),
  );
  for (const [title, source] of Object.entries(SOURCES)) {
    const game = await find(title);
    check(`${source}: ${title}`, game?.source === source && game.ready, game);
  }
  if (hasValve) {
    // It is no game, so it should be recognised and left out.
    check("Valve's own tool is not taken for a game", !(await find(VALVE)), await find(VALVE));
  } else console.log("       Valve's tool was not available, so its file was not tried");
  await app.picture(join(pictures, "1-library.png"));
});

await step("A folder of other games", async () => {
  await app.command("add_scan_folder", { path: "C:\\Loose Games" });
  await app.press("Find games");
  await until("Brick Alley", () => shows(["Brick Alley"]), 60);
  const all = await titles();
  check("uninstallers and redistributables are left out", !all.some((t) => /unins|redist/i.test(t)), all);
  check("no game is there twice", all.length === new Set(all).size && all.length === FOUND.length + (older ? 2 : 1), all);
});

// ------------------------------------------------------------------- playing

await step("Starting a game through Steam", async () => {
  await app.press("Play Star Courier");
  await app.says("Starting in Steam…", 10);
  await app.picture(join(pictures, "2-starting.png"));
  await app.says("Playing for", 40);
  check("the game is running", running("StarCourier"));
  await sleep(4000);
  await app.picture(join(pictures, "3-playing.png"));
  await app.press("Force quit Star Courier");
  await app.says("The game closes immediately");
  await app.press("Force quit");
  await until("the game to be gone", () => !running("StarCourier"), 15);
  await until("the time to be saved", async () => /Under a minute, today/.test(await card("Star Courier")), 15);
});

await step("Starting a game directly, and closing it yourself", async () => {
  await app.press("Play Brick Alley");
  await until("the clock", async () => /Playing for/.test(await card("Brick Alley")), 20);
  check("it is running", running("brick"));
  await sleep(6000);
  powershell("Stop-Process -Name brick");
  await until("the time to be saved", async () => /Under a minute, today/.test(await card("Brick Alley")), 60);
});

await step("Adding a game by hand", async () => {
  await app.press("Add a game");
  await app.type("Game file", "C:\\By Hand\\Nothing\\there.exe");
  await app.press("Add to library");
  await until("a refusal", async () => /There is no file at/.test(await app.text()), 10);
  await app.type("Game file", "C:\\By Hand\\Tiny Trains\\TinyTrains.exe");
  await app.press("Add to library");
  await until("Tiny Trains", () => shows(["Tiny Trains"]), 10);
  check("it can be started", (await find("Tiny Trains"))?.ready === true);
});

await step("Starting games through every other launcher", async () => {
  // The launchers here are stand-ins: this proves what they are asked, not what
  // the real ones answer.
  const asked = () => (existsSync("C:\\Stand-in\\asked.txt") ? readFileSync("C:\\Stand-in\\asked.txt", "utf8") : "");
  const all = [
    ["Fathom", "Fathom", "com.epicgames.launcher://apps/ns%3Aitem%3AFathom?action=launch&silent=true"],
    ["Ember Pass", "EmberPass", "uplay://launch/4242/0"],
    ["Marble Kingdom", "MarbleKingdom", "--launch-product=marblekingdom --launch-patchline=live"],
    ["Copper Crown", "CopperCrown", "-launchTitleInFolder C:\\Rockstar Library\\Copper Crown"],
    ["Signal Ridge", "SignalRidge", "amazon-games://play/amzn1.sample.1"],
    ["Hollow Orchard", "HollowOrchard"], ["Glass Meridian", "GlassMeridian"],
    ["Paper Fleet", "PaperFleet"], ["Little Lighthouse", "LittleLighthouse"],
    ["Tiny Trains", "TinyTrains"],
  ];
  for (const [title, program, request] of all) {
    try {
      await app.press(`Play ${title}`);
      await until("the clock", async () => /Playing for/.test(await card(title)), 30);
      check(`${title} (${request ? "through its launcher" : "its own file"})`, running(program) && (!request || asked().includes(request)), asked());
      powershell(`Stop-Process -Name ${program}`);
    } catch (err) {
      check(title, false, `${err.message}; asked so far: ${asked()}`);
    }
  }
});

await step("Opening a launcher itself", async () => {
  await app.press("Steam");
  await app.press("Open Steam");
  await until("Steam to be open", () => running("steam"), 15);
  powershell("Stop-Process -Name steam");
  await app.press("All games");
});

// ------------------------------------------------------------------ installing

await step("Installing through Steam", async () => {
  const ID = "4100000100";
  const file = `C:\\Steam\\steamapps\\appmanifest_${ID}.acf`;
  const steamWrites = (flags, done) =>
    writeFileSync(file, `"AppState" { "appid" "${ID}" "name" "Neon Drift" "StateFlags" "${flags}" "installdir" "Neon Drift" "SizeOnDisk" "4294967296" "UpdateResult" "0" "BytesToDownload" "4294967296" "BytesDownloaded" "${done}" }`);
  await app.command("install_from_steam", { appId: ID, title: "Neon Drift" });
  const asked = () => (existsSync("C:\\Steam\\stand-in\\asked.txt") ? readFileSync("C:\\Steam\\stand-in\\asked.txt", "utf8") : "");
  await until("Steam to be asked", () => asked().includes(`steam://install/${ID}`), 15);
  await app.press("Downloads");
  await app.says("Steam is asking where to install it", 10);
  // Steam's window was closed: nothing may move here either.
  await sleep(4000);
  check("no progress is made up", !/\d+%/.test(await app.text()), await app.text());
  // The way Steam says it on Windows: a number in the registry.
  powershell(`New-Item -Force 'HKCU:\\Software\\Valve\\Steam\\Apps\\${ID}' | Out-Null
    Set-ItemProperty 'HKCU:\\Software\\Valve\\Steam\\Apps\\${ID}' Updating 1 -Type DWord`);
  steamWrites(1026, 1073741824);
  await app.says("Downloading, 1.0 GB of 4.0 GB", 10);
  await app.says("25%", 5);
  await app.picture(join(pictures, "3b-downloading.png"));
  powershell(`Set-ItemProperty 'HKCU:\\Software\\Valve\\Steam\\Apps\\${ID}' Updating 0 -Type DWord`);
  steamWrites(1026 | 512, 1073741824);
  await app.says("Paused in Steam", 10);
  powershell(`New-Item -ItemType Directory -Force 'C:\\Steam\\steamapps\\common\\Neon Drift' | Out-Null
    Copy-Item 'C:\\By Hand\\Tiny Trains\\TinyTrains.exe' 'C:\\Steam\\steamapps\\common\\Neon Drift\\NeonDrift.exe'`);
  steamWrites(4, 4294967296);
  await app.says("Installed and ready.", 15);
  await until("it to be in the library", () => find("Neon Drift"), 30);
  await app.press("Go play it");
  await app.says("Check its files in Steam", 10);
  await app.press("Check its files in Steam");
  await until("Steam to be asked", () => asked().includes(`steam://validate/${ID}`), 15);
  await app.picture(join(pictures, "3c-game-page.png"));
});

await step("Discover without the stores", async () => {
  await app.press("Discover");
  await app.says("can't be reached", 60);
  const tiles = await app.run(`document.querySelectorAll('[aria-label^="Look at"]').length`);
  check("nothing is made up", tiles === 0, tiles);
  await app.picture(join(pictures, "3d-discover-offline.png"));
  await app.press("Library");
});

// ------------------------------------------------------------------ settings

await step("Starting with Windows", async () => {
  await app.press("Settings");
  // For everyone when the app runs as administrator, as it does here.
  const entry = () => startsAtSignIn("Radium");
  // Still on from the older version, which is worth seeing too.
  if (entry() === "") await app.press("Start with Windows");
  await until("the entry", () => entry().includes("--hidden"), 10);
  console.log(`       ${entry()}`);
  await app.picture(join(pictures, "4-settings.png"));
  await app.press("Start with Windows");
  await until("the entry to be gone", () => entry() === "", 10);
});

// ------------------------------------------------------------------ Sunshine

if (existsSync(`${SUNSHINE}\\sunshine.exe`)) {
  let before;
  /** Flips "Show in Moonlight" in a game's details. */
  const leaveOut = async (title) => {
    await app.press("Library");
    await app.press(`Details for ${title}`);
    await app.press("Edit");
    await app.press("Show in Moonlight");
    await sleep(1500);
    await app.picture(join(pictures, "8-details.png"));
    await app.press("Cancel");
  };

  await step("Sunshine is found", async () => {
    execFileSync(`${SUNSHINE}\\sunshine.exe`, ["--creds", LOGIN.user, LOGIN.password], { stdio: "ignore", timeout: 60000 });
    powershell("Restart-Service SunshineService");
    await until("Sunshine to answer", async () => (await sunshine("/api/apps")).status === 200, 90);
    await sleep(15000); // It answers before it has finished starting.
    before = await offered();
    console.log(`       it starts with: ${before.map((a) => a.name).join(", ")}`);
    console.log(powershell(`icacls '${SUNSHINE}\\config'`).replace(/^/gm, "       "));
    await app.press("Library");
    await app.press("Play on your TV");
    await app.says("Add my games to Moonlight automatically", 20);
    await app.picture(join(pictures, "5-sunshine.png"));
  });

  const everyGame = [...FOUND, "Brick Alley"];
  const names = async () => (await offered()).map((entry) => entry.name);

  await step("Without signing in, through its file", async () => {
    await app.press("Add my games to Moonlight automatically");
    await until("all games", async () => {
      const now = await names();
      return everyGame.every((title) => now.includes(title));
    }, 60);
    await until("an answer", async () => /ready in Moonlight|after a restart/.test(await app.text()), 20);
    if (await app.has("Restart Sunshine")) {
      await app.picture(join(pictures, "6-restart-needed.png"));
      await app.press("Restart Sunshine");
      await app.says("It takes a few seconds.");
      await app.press("Restart Sunshine");
      await app.says("ready in Moonlight", 120);
    }
    const now = await names();
    check("Sunshine is back with all of them", everyGame.every((t) => now.includes(t)), now);
    await leaveOut("Fathom");
    await until("Fathom to be gone", async () => !(await names()).includes("Fathom"), 30);
    await app.press("Play on your TV");
  });

  await step("Signing in to Sunshine", async () => {
    await app.press("Sign in to Sunshine, so Windows doesn't have to ask every time");
    await app.type("User name", LOGIN.user);
    await app.type("Password", "wrong");
    await app.press("Sign in", "button");
    await app.says("didn't accept that user name and password", 30);
    await app.type("Password", LOGIN.password);
    await app.press("Sign in", "button");
    await app.says(`Signed in to Sunshine as ${LOGIN.user}.`, 30);
    // What was changed in the file is taken up without another restart.
    await app.says("ready in Moonlight", 10);
    const files = readdirSync(DATA, { recursive: true, withFileTypes: true }).filter((f) => f.isFile());
    const leaks = files.filter((f) => readFileSync(join(f.parentPath, f.name)).includes(LOGIN.password));
    check("the password is in none of the app's files", leaks.length === 0, leaks.map((f) => f.name));
  });

  await step("Signed in, through its own page's way", async () => {
    await leaveOut("Fathom"); // The same switch brings it back.
    await until("Fathom to be back", async () => (await names()).includes("Fathom"), 30);
    const now = await offered();
    check("all of them are there", everyGame.every((t) => now.some((a) => a.name === t)), await names());
    check("nothing else was touched", before.every((a) => now.some((b) => b.name === a.name)), await names());
    const steam = now.find((a) => a.name === "Lantern Bay");
    check("a Steam game starts through Steam", steam?.detached?.[0] === "steam://rungameid/1000110", steam);
    const covers = now.filter((a) => a["gamedeck-id"]).map((a) => a["image-path"]);
    check("every one has a picture", covers.every((p) => p && existsSync(p)), covers);
    check("the old list was backed up", readdirSync(join(DATA, "sunshine-backups")).length > 0);
    await app.press("Play on your TV");
    await app.picture(join(pictures, "7-sunshine-ready.png"));
  });

  await step("Sunshine keeps them after a restart", async () => {
    await app.command("restart_sunshine");
    const now = await names();
    check("all of them are still there", everyGame.every((t) => now.includes(t)), now);
  });

  await step("Taking all of them out again", async () => {
    await app.press("Add my games to Moonlight automatically");
    await until("only the old list", async () => (await offered()).length === before.length, 60);
    const plain = (apps) => JSON.stringify(apps.sort((a, b) => a.name.localeCompare(b.name)));
    const now = await offered();
    check("Sunshine's list is as it was", plain(now) === plain(before), now);
    await app.press("Sign out");
    await app.says("Sign in to Sunshine, so Windows doesn't have to ask every time", 20);
  });
} else {
  console.log("\nSunshine could not be installed here, so it was not tried.");
}

// ------------------------------------------------- artwork, and losing Steam

// Epic's list is needed here, for the address of a picture.
writeFileSync(HOSTS, reachable);
const manifest = (id) => `C:\\Steam\\steamapps\\appmanifest_${id}.acf`;

await step("Artwork from the real picture servers", async () => {
  // Real ids, so that Steam's server has something to answer. Nothing is installed.
  const real = { 620: "Portal 2", 1145360: "Hades", 1030300: "Hollow Knight: Silksong" };
  for (const [id, name] of Object.entries(real)) {
    mkdirSync(`C:\\Steam\\steamapps\\common\\app${id}`, { recursive: true });
    writeFileSync(manifest(id), `"AppState" { "appid" "${id}" "name" "${name}" "StateFlags" "4" "installdir" "app${id}" "SizeOnDisk" "1" }`);
  }
  // Epic publishes the store entries of its free games in the same form as the
  // launcher's own catalogue.
  const free = await fetch("https://store-site-backend-static.ak.epicgames.com/freeGamesPromotions").then((r) => r.json()).catch(() => null);
  const entry = free?.data?.Catalog?.searchStore?.elements?.find((e) => e.keyImages?.some((i) => i.type === "OfferImageTall"));
  if (entry) {
    const folder = join(process.env.ProgramData, "Epic\\EpicGamesLauncher\\Data\\Catalog");
    mkdirSync(folder, { recursive: true });
    writeFileSync(join(folder, "catcache.bin"), Buffer.from(JSON.stringify([{ ...entry, id: "item" }])).toString("base64"));
    console.log(`       Epic picture: ${entry.keyImages.find((i) => i.type === "OfferImageTall").url}`);
  } else console.log("       Epic's list of free games was not available");
  await app.press("Library");
  await app.command("find_games");
  for (const name of Object.values(real)) {
    const game = await find(name);
    check(`Steam cover for ${name}`, Boolean(game?.coverPath), game?.coverPath);
    check(`Steam banner for ${name}`, Boolean(game?.heroPath), game?.heroPath);
  }
  if (entry) check("Epic cover", Boolean((await find("Fathom"))?.coverPath), await find("Fathom"));
});

await step("Steam is uninstalled", async () => {
  powershell(`Stop-Process -Name steam -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force C:\\Steam, HKCU:\\Software\\Valve\\Steam, HKCU:\\Software\\Classes\\steam`);
  const before = await library();
  await app.press("Find games");
  await until("Lantern Bay to go", async () => !(await shows(["Lantern Bay"])), 60);
  const now = await library();
  const deleted = now.filter((g) => g.source === "steam" && g.installPath === null).map((g) => g.title);
  check("games deleted with Steam are listed as not installed", ["Lantern Bay", "Night Tram", "Moss and Iron"].every((t) => deleted.includes(t)), deleted);
  check("nothing was lost from the library", now.length === before.length, [before.length, now.length]);
  check("the other launchers' games are all still there", await shows(FOUND.filter((t) => SOURCES[t] !== "steam")), await titles());
  check("Steam is no longer shown as installed", (await app.command("list_launchers")).find((l) => l.id === "steam").installed === false);
  // Its second library is still on the disk.
  await app.press("Play Star Courier");
  await app.says("Star Courier starts through Steam, which isn't installed any more", 15);
  await app.picture(join(pictures, "9-steam-gone.png"));
});

// -------------------------------------------------------------------- closing

// ---------------------------------------------------------------------- clips

const CLIPS = join(process.env.USERPROFILE, "Videos", "Radium");
const clipFiles = () => (existsSync(CLIPS) ? readdirSync(CLIPS).filter((f) => f.endsWith(".mp4")) : []);
/** Alt+C, pressed the way a keyboard does it, to whatever window is in front. */
const saveKey = () =>
  powershell(`Add-Type -Namespace Test -Name Keys -MemberDefinition '[DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, System.UIntPtr extra);'
    [Test.Keys]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero); [Test.Keys]::keybd_event(0x43, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [Test.Keys]::keybd_event(0x43, 0, 2, [UIntPtr]::Zero); [Test.Keys]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)`);
const ffmpeg = (program, ...args) => execFileSync(program, args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], maxBuffer: 1 << 26 });

await step("Recording a clip of a game", async () => {
  await app.press("Library");
  await app.press("Add a game");
  await app.type("Game file", "C:\\By Hand\\Colour Wheel\\ColourWheel.exe");
  await app.press("Add to library");
  const { title } = await until("the game in the library", async () => (await library()).find((g) => /colour ?wheel/i.test(g.title)), 10);
  await app.press("Clips");
  await app.says("Turn on Clips", 15);
  await app.picture(join(pictures, "10-clips-off.png"));
  const off = await app.command("clips_overview");
  check("nothing is recorded until it is turned on", off.settings.on === false && off.status.state === "off", off.status);
  await app.press("Turn on Clips");
  await app.says("Play any game from your library", 10);
  // Short and small, because this machine has no graphics card.
  await app.command("clips_change_settings", { settings: { ...off.settings, on: true, seconds: 15, height: 720, fps: 30 } });
  await app.press("Library");
  await app.press(`Play ${title}`);
  await until("the game", () => running("ColourWheel"), 20);
  await app.press("Clips");
  await app.says("Ready: press Alt+C", 40);
  const status = (await app.command("clips_overview")).status;
  console.log(`       ${JSON.stringify(status)}`);
  await sleep(22000);
  await app.picture(join(pictures, "11-clips-recording.png"));
  desktop("11b-game");
  saveKey();
  await until("the clip", () => clipFiles().length === 1, 20);
  await app.says("Clip saved", 10);
  const [name] = clipFiles();
  const file = join(CLIPS, name);
  console.log(`       ${name}, ${Math.round(statSync(file).size / 1e5) / 10} MB`);
  const probe = JSON.parse(ffmpeg("ffprobe", "-v", "error", "-show_streams", "-show_format", "-of", "json", file));
  const video = probe.streams.find((s) => s.codec_name === "h264");
  const length = Number(probe.format.duration);
  check("it is H.264 at 720p or the window's own size", video && video.height <= 720 && video.width <= 1280, probe.streams);
  check("it holds about the last 15 seconds", length >= 13 && length <= 17, length);
  const audio = probe.streams.some((s) => s.codec_name === "aac");
  if (status.sound) check("it has the game's sound", audio, probe.streams);
  else console.log(`       this machine has no speakers, so sound was not tried: ${status.soundProblem}`);
  ffmpeg("ffmpeg", "-v", "error", "-i", file, "-f", "null", "-");
  const frames = ffmpeg("ffmpeg", "-v", "error", "-i", file, "-an", "-f", "framemd5", "-")
    .split("\n").filter((line) => line && !line.startsWith("#")).map((line) => line.split(",").pop().trim());
  console.log(`       ${frames.length} frames, ${new Set(frames).size} different`);
  check("the picture moves", new Set(frames).size > length * 8, new Set(frames).size);
  ffmpeg("ffmpeg", "-v", "error", "-y", "-ss", "5", "-i", file, "-frames:v", "1", join(pictures, "12-from-the-clip.png"));
});

await step("Watching, renaming and deleting it", async () => {
  await until("the video to load", () => app.run(`[...document.querySelectorAll("main video")].some((v) => v.videoWidth > 0)`), 20);
  await app.picture(join(pictures, "13-clips-list.png"));
  const [clip] = (await app.command("clips_overview")).clips;
  await app.press(`Play ${clip.name}`);
  await until("it to play", () => app.run(`document.querySelector('[role="dialog"] video')?.currentTime > 0.5`), 20);
  await app.picture(join(pictures, "14-clip-playing.png"));
  await app.press("Rename");
  await app.type("Name of the clip", "First clip");
  await app.press("Save name");
  await until("the new name", () => clipFiles().includes("First clip.mp4"), 10);
  await app.press("Delete");
  await app.says("Move this clip to the Recycle Bin?");
  await app.press("Delete");
  await until("the file to go", () => clipFiles().length === 0, 10);
  check("it is off the list", (await app.command("clips_overview")).clips.length === 0);
  powershell("Stop-Process -Name ColourWheel");
  // Not only the window: Radium has to have seen that the game is over.
  await app.says("Clips are on. Play any game from your library", 60);
  saveKey();
  await sleep(3000);
  check("the key does nothing without a game", clipFiles().length === 0, clipFiles());
  const now = (await app.command("clips_overview")).settings;
  await app.command("clips_change_settings", { settings: { ...now, on: false } });
});

await step("A game started somewhere else, with the key taken by another program", async () => {
  const now = (await app.command("clips_overview")).settings;
  await app.command("clips_change_settings", { settings: { ...now, on: true } });
  // What NVIDIA's recorder does to Alt+F10.
  const rival = spawn("powershell", ["-NoProfile", "-Command", `Add-Type -Namespace Test -Name Taker -MemberDefinition '[DllImport("user32.dll")] public static extern bool RegisterHotKey(System.IntPtr window, int id, uint modifiers, uint key);'
    "taken: $([Test.Taker]::RegisterHotKey([IntPtr]::Zero, 7, 1, 0x43))"; Start-Sleep 180`]);
  let said = "";
  rival.stdout.on("data", (part) => (said += part));
  await until("the other program to take the key", () => said.includes("taken: True"), 40);
  powershell(`Start-Process 'C:\\By Hand\\Colour Wheel\\ColourWheel.exe'`);
  await until("the game", () => running("ColourWheel"), 20);
  const bringForward = () => powershell(`Add-Type -Namespace Test -Name Front -MemberDefinition '
      [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
      [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, System.UIntPtr extra);'
    $game = Get-Process ColourWheel
    [Test.Front]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero); [Test.Front]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
    [Test.Front]::SetForegroundWindow($game.MainWindowHandle)`);
  await sleep(2000);
  console.log(`       brought to the front: ${bringForward()}`);
  await app.press("Clips");
  await app.says("Ready: press Alt+C", 40);
  await app.says("Another program uses Alt+C too", 10);
  await sleep(6000);
  saveKey();
  await until("the clip", () => clipFiles().length === 1, 20);
  check("one press makes one clip", clipFiles().length === 1, clipFiles());
  await sleep(1500);
  await app.press("Save a clip now");
  await until("the clip from the button", () => clipFiles().length === 2, 20);
  await app.picture(join(pictures, "14b-started-elsewhere.png"));
  await app.press("Show the report");
  await until("the report", () => app.run(`document.querySelector('[role="dialog"] textarea')?.value.includes("Encoders:")`), 15);
  const report = await app.command("clips_report");
  console.log(report.split("\n").map((line) => `       | ${line}`).join("\n"));
  check("the report says what happened", /key pressed/.test(report) && /button pressed/.test(report) && /recording \d+x\d+/.test(report) && report.includes(`Radium ${VERSION}`), report);
  await app.picture(join(pictures, "14c-report.png"));
  await app.press("Close");
  powershell("Stop-Process -Name ColourWheel");
  rival.kill();
  for (const clip of (await app.command("clips_overview")).clips) await app.command("clip_delete", { id: clip.id });
  await app.command("clips_change_settings", { settings: { ...now, on: false } });
});

await step("Removing a folder and everything it added", async () => {
  powershell(`foreach ($name in 'Alpha Tool', 'Beta Tool', 'Gamma Tool') {
    New-Item -ItemType Directory -Force "C:\\Many Programs\\$name" | Out-Null
    Copy-Item 'C:\\By Hand\\Colour Wheel\\ColourWheel.exe' "C:\\Many Programs\\$name\\$name.exe" }`);
  const added = ["Alpha Tool", "Beta Tool", "Gamma Tool"];
  await app.press("Library");
  const before = await titles();
  await app.command("add_scan_folder", { path: "C:\\Many Programs" });
  await app.press("Find games");
  await until("the three programs", () => shows(added), 60);
  await app.press("Settings");
  await app.press("Stop looking in C:\\Many Programs");
  await app.says("Remove all 3 games", 10);
  await app.picture(join(pictures, "15-remove-folder.png"));
  await app.press("Remove all 3 games");
  await app.press("Library");
  await until("them to go", async () => !(await titles()).some((t) => added.includes(t)), 20);
  check("every other game stayed", JSON.stringify(await titles()) === JSON.stringify(before), await titles());
  check("the files are still on the disk", powershell(`Test-Path 'C:\\Many Programs\\Alpha Tool\\Alpha Tool.exe'`) === "True");
});

// Nobody can sign in here, so there is no friend to call. What has to be true of
// this PC and this window for a call is, and tests/two-people.py does the rest.
await step("What a call needs", async () => {
  await app.press("Friends");
  await app.says("Sign in to add friends", 10);
  await app.picture(join(pictures, "17-friends-signed-out.png"));
  const may = await app.run(`navigator.permissions.query({ name: "microphone" }).then((p) => p.state)`);
  check("the window may ask for the microphone", (await app.run("isSecureContext")) && may !== "denied", may);
  app.run(`void navigator.mediaDevices.getUserMedia({ audio: true }).then(() => (window.asked = "yes"), (e) => (window.asked = e.name))`).catch(() => {});
  await sleep(4000);
  desktop("18-microphone-question");
  check("it waits for an answer first", (await app.run("String(window.asked)")) === "undefined");
  // Presses Allow with the mouse: the question always sits in the same corner,
  // and can't be reached any other way.
  powershell(`Add-Type -Namespace Test -Name Mouse -MemberDefinition '
      [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
      [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string kind, string title);
      [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, int[] place);
      [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
      [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, uint data, UIntPtr extra);'
    [Test.Mouse]::SetProcessDPIAware() | Out-Null
    $place = New-Object int[] 4
    [Test.Mouse]::GetWindowRect([Test.Mouse]::FindWindow([NullString]::Value, 'Radium'), $place) | Out-Null
    [Test.Mouse]::SetCursorPos($place[0] + 276, $place[1] + 180) | Out-Null
    Start-Sleep -Milliseconds 400
    [Test.Mouse]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [Test.Mouse]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)`);
  await sleep(1500);
  desktop("19-microphone-answered");
  await until("the microphone", async () => (await app.run("String(window.asked)")) !== "undefined", 15);
  check("pressing Allow lets it in", (await app.run("window.asked")) === "yes", await app.run("window.asked"));
  const heard = await app.run(`(async () => {
    const mic = await navigator.mediaDevices.getUserMedia({ audio: true });
    const [a, b] = [new RTCPeerConnection(), new RTCPeerConnection()];
    a.onicecandidate = (e) => e.candidate && b.addIceCandidate(e.candidate);
    b.onicecandidate = (e) => e.candidate && a.addIceCandidate(e.candidate);
    // Sound that nobody plays is not decoded.
    const speaker = new Audio();
    b.ontrack = (e) => { speaker.srcObject = e.streams[0]; void speaker.play(); };
    mic.getTracks().forEach((t) => a.addTrack(t, mic));
    await a.setLocalDescription(await a.createOffer());
    await b.setRemoteDescription(a.localDescription);
    await b.setLocalDescription(await b.createAnswer());
    await a.setRemoteDescription(b.localDescription);
    await new Promise((r) => setTimeout(r, 5000));
    let [energy, packets, spoken] = [0, 0, 0];
    (await b.getStats()).forEach((s) => { if (s.type === "inbound-rtp") [energy, packets] = [s.totalAudioEnergy, s.packetsReceived]; });
    (await a.getStats()).forEach((s) => { if (s.type === "media-source") spoken = s.totalAudioEnergy; });
    mic.getTracks().forEach((t) => t.stop());
    const state = b.connectionState;
    a.close(); b.close();
    return { state, energy, packets, spoken };
  })()`);
  check("sound gets from one end of a call to the other", heard.state === "connected" && heard.spoken > 0.001 && heard.packets > 50, heard);
  console.log(`       ${JSON.stringify(heard)} (no speakers here, so it may not count as heard)`);
});

await step("Starting hidden, the way Windows does it", async () => {
  await quit();
  await open("--hidden");
  await sleep(3000);
  const isVisible = () =>
    powershell(`Add-Type -Namespace Test -Name User -MemberDefinition '
      [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string kind, string title);
      [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);'
      [Test.User]::IsWindowVisible([Test.User]::FindWindow([NullString]::Value, "Radium"))`) === "True";
  check("no window is open", !isVisible());
  // A second start only brings the first one to the front.
  spawn(exe, [], { detached: true, stdio: "ignore" }).unref();
  await until("the window", isVisible, 15);
  check("there is still one of it", powershell("@(Get-Process Radium).Count") === "1");
  check("the library is unchanged", Boolean(await until("the games", () => find("Fathom"))));
});

await step("Removing every game found in folders", async () => {
  // It started hidden, so the window is a new one.
  await app.command("add_scan_folder", { path: "C:\\Many Programs" });
  await app.press("Library");
  await app.press("Find games");
  await until("the three programs", () => shows(["Alpha Tool", "Beta Tool", "Gamma Tool"]), 60);
  const all = (await titles()).length;
  const found = await app.command("games_in_all_folders");
  // The folder is gone from the list first, the way it can happen.
  await app.command("remove_scan_folder", {
    folderId: (await app.command("list_scan_folders")).find((f) => f.path === "C:\\Many Programs").id,
    removeGames: false,
  });
  await app.press("Settings");
  await app.press(`Remove all ${found} games found in folders`);
  await app.picture(join(pictures, "16-remove-all.png"));
  await app.press(`Yes, remove all ${found}`);
  await app.press("Library");
  await until("them to go", async () => (await titles()).length === all - found, 20);
  check("none came from a folder", (await app.command("games_in_all_folders")) === 0);
  check("no folder is searched any more", (await app.command("list_scan_folders")).length === 0);
});

console.log(failures ? `\n${failures} problem(s).` : "\nEverything worked.");
process.exit(failures ? 1 : 0);
