// Uses the installed app on a real Windows machine the way a person would, next
// to a real Sunshine, and takes a picture of every step. See make-games.ps1 for
// the games it finds. Only runs on GitHub Actions: it changes the machine.
//
//   node try.mjs <new installer> <folder for pictures> [older installer]
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync } from "node:fs";
import https from "node:https";
import { join } from "node:path";
import { Window, sleep, until } from "./devtools.mjs";

if (!process.env.GITHUB_ACTIONS) throw new Error("Only for GitHub Actions.");
const [installer, pictures, older] = process.argv.slice(2);
mkdirSync(pictures, { recursive: true });

const EXE = join(process.env.LOCALAPPDATA, "GameDeck", "gamedeck.exe");
const DATA = join(process.env.APPDATA, "dev.gamedeck.app");
const PORT = 9333;
const SUNSHINE = "C:\\Program Files\\Sunshine";
// Made up here, for a Sunshine that is thrown away in a few minutes.
const LOGIN = { user: "tester", password: "only for this test 1$" };

let failures = 0;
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
  spawn(EXE, args, { detached: true, stdio: "ignore" }).unref();
  try {
    app = await Window.open(PORT);
  } catch (err) {
    desktop("not-opened");
    console.log(powershell("Get-CimInstance Win32_Process -Filter \"Name like '%webview2%' or Name = 'gamedeck.exe'\" | ForEach-Object { $_.CommandLine }"));
    console.log(` FAIL  ${err.message}`);
    process.exit(1);
  }
}

// Lets the test press buttons inside the window. As administrator, which is what
// these machines run everything as, WebView2 only takes this from here.
powershell(`New-Item -Force 'HKLM:\\Software\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments' | Out-Null
  Set-ItemProperty 'HKLM:\\Software\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments' gamedeck.exe '--remote-debugging-port=${PORT}'`);

async function quit() {
  app.command("quit_now").catch(() => {});
  await until("GameDeck to close", () => !running("gamedeck"), 20);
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
  await step("An older version with a game in it", async () => {
    install(older);
    await open();
    await app.command("add_game", {
      game: { exePath: "C:\\Loose Games\\Pocket Golf\\PocketGolf.exe", title: "My own title" },
    });
    await quit();
    check("the library was made", existsSync(join(DATA, "library.db")));
  });
}

await step("Installing", async () => {
  install(installer);
  check("the app is there", existsSync(EXE));
  const version = powershell(`(Get-Item '${EXE}').VersionInfo.ProductVersion`);
  console.log(`       version ${version}, ${Math.round(statSync(installer).size / 1e5) / 10} MB installer`);
  await open();
});

// ------------------------------------------------------------- finding games

const FOUND = [
  "Cinder Valley", "Fathom", "Hollow Orchard", "Lantern Bay", "Moss and Iron",
  "Night Tram", "Star Courier", "Switchback",
];

await step("Games appear by themselves", async () => {
  await until("all games", () => shows(FOUND), 60);
  if (older) check("the game from the older version is still there", (await titles()).includes("My own title"), await titles());
  await until("the covers", () =>
    app.run(`(() => {
      const covers = [...document.querySelectorAll("[data-game-id] img")];
      return covers.length >= 8 && covers.every((i) => i.complete && i.naturalWidth > 0);
    })()`),
  );
  const sources = Object.fromEntries((await app.command("list_games", { includeHidden: true })).map((g) => [g.title, g.source]));
  check("Steam, Epic and GOG are told apart",
    sources["Lantern Bay"] === "steam" && sources.Fathom === "epic" && sources["Hollow Orchard"] === "gog", sources);
  await app.picture(join(pictures, "1-library.png"));
});

await step("A folder of other games", async () => {
  await app.command("add_scan_folder", { path: "C:\\Loose Games" });
  await app.press("Find games");
  await until("Brick Alley", () => shows(["Brick Alley"]), 60);
  const all = await titles();
  check("uninstallers and redistributables are left out", !all.some((t) => /unins|redist/i.test(t)), all);
  check("no game is there twice", all.length === new Set(all).size && all.length === FOUND.length + 2, all);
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

await step("Opening a launcher itself", async () => {
  await app.press("Steam");
  await app.press("Open Steam");
  await until("Steam to be open", () => running("steam"), 15);
  powershell("Stop-Process -Name steam");
  await app.press("Library");
});

// ------------------------------------------------------------------ settings

await step("Starting with Windows", async () => {
  await app.press("Settings");
  // For everyone when GameDeck runs as administrator, as it does here.
  const entry = () =>
    powershell(`'HKCU:', 'HKLM:' | ForEach-Object {
      (Get-ItemProperty "$_\\Software\\Microsoft\\Windows\\CurrentVersion\\Run" -ErrorAction SilentlyContinue).GameDeck }`);
  await app.press("Start with Windows");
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
    check("the password is in none of GameDeck's files", leaks.length === 0, leaks.map((f) => f.name));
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

// -------------------------------------------------------------------- closing

await step("Starting hidden, the way Windows does it", async () => {
  await quit();
  await open("--hidden");
  await sleep(3000);
  const isVisible = () =>
    powershell(`Add-Type -Namespace Test -Name User -MemberDefinition '
      [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string kind, string title);
      [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);'
      [Test.User]::IsWindowVisible([Test.User]::FindWindow([NullString]::Value, "GameDeck"))`) === "True";
  check("no window is open", !isVisible());
  // A second start only brings the first one to the front.
  spawn(EXE, [], { detached: true, stdio: "ignore" }).unref();
  await until("the window", isVisible, 15);
  check("there is still one GameDeck", powershell("@(Get-Process gamedeck).Count") === "1");
  check("the library is unchanged", (await until("the games", titles)).length >= FOUND.length);
});

console.log(failures ? `\n${failures} problem(s).` : "\nEverything worked.");
process.exit(failures ? 1 : 0);
