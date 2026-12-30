# Gives a clean Windows machine something for Galideck to find: invented games,
# laid out the way Steam, Epic and GOG really store theirs. The "games" only
# sleep. Meant for the throwaway machines of GitHub Actions, never for a real PC:
# it writes to the registry and to Program Files.
param([Parameter(Mandatory)] [string] $Icon)
$ErrorActionPreference = "Stop"
if (-not $env:GITHUB_ACTIONS) { throw "Only for GitHub Actions." }

$pictures = Join-Path $PSScriptRoot "pictures"
$csc = "$env:SystemRoot\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
$work = New-Item -ItemType Directory -Force "$env:RUNNER_TEMP\stand-ins"

function Build($name, $code) {
  Set-Content "$work\$name.cs" $code
  & $csc /nologo /target:winexe "/win32icon:$Icon" "/out:$work\$name.exe" "$work\$name.cs"
  if ($LASTEXITCODE) { throw "could not build $name" }
}

Build "game" 'static class Game { static void Main() { System.Threading.Thread.Sleep(600000); } }'

# A game with something to see and hear, for recording clips of.
Set-Content "$work\wheel.cs" @'
using System; using System.Drawing; using System.IO; using System.Media; using System.Windows.Forms;
class Wheel : Form {
  int turn;
  Wheel() {
    Text = "Colour Wheel"; ClientSize = new Size(1280, 720); DoubleBuffered = true;
    StartPosition = FormStartPosition.CenterScreen;
    var timer = new Timer { Interval = 16 };
    timer.Tick += delegate { turn += 3; Invalidate(); };
    timer.Start();
  }
  protected override void OnPaint(PaintEventArgs e) {
    var colours = new[] { Color.OrangeRed, Color.Gold, Color.LimeGreen, Color.DeepSkyBlue, Color.MediumOrchid, Color.White };
    e.Graphics.Clear(Color.Navy);
    for (int i = 0; i < 6; i++)
      using (var brush = new SolidBrush(colours[i]))
        e.Graphics.FillPie(brush, 340, 60, 600, 600, turn + i * 60, 60);
    using (var font = new Font("Segoe UI", 40)) e.Graphics.DrawString("frame " + turn / 3, font, Brushes.White, 20, 20);
  }
  static void Tone() {
    var data = new MemoryStream(); var w = new BinaryWriter(data);
    int samples = 48000;
    w.Write("RIFF".ToCharArray()); w.Write(36 + samples * 2); w.Write("WAVEfmt ".ToCharArray());
    w.Write(16); w.Write((short)1); w.Write((short)1); w.Write(48000); w.Write(96000); w.Write((short)2); w.Write((short)16);
    w.Write("data".ToCharArray()); w.Write(samples * 2);
    for (int i = 0; i < samples; i++) w.Write((short)(6000 * Math.Sin(i * 2 * Math.PI * 440 / 48000)));
    data.Position = 0;
    try { new SoundPlayer(data).PlayLooping(); } catch (Exception) { }
  }
  [STAThread] static void Main() { Tone(); Application.Run(new Wheel()); }
}
'@
New-Item -ItemType Directory -Force "C:\By Hand\Colour Wheel" | Out-Null
& $csc /nologo /target:winexe "/out:C:\By Hand\Colour Wheel\ColourWheel.exe" "$work\wheel.cs"
if ($LASTEXITCODE) { throw "could not build the colour wheel" }

# Steam starts a game when Windows hands it a steam:// link.
Build "steam" @'
using System.Diagnostics; using System.IO; using System.Threading;
static class Steam {
  static void Main(string[] args) {
    const string start = "steam://rungameid/";
    if (args.Length == 0) { Thread.Sleep(600000); return; }
    // Anything else it is asked, such as installing, is only noted down.
    if (!args[0].StartsWith(start)) { File.AppendAllText(@"C:\Steam\stand-in\asked.txt", args[0] + "\n"); return; }
    Thread.Sleep(3000);
    Process.Start(File.ReadAllText(@"C:\Steam\stand-in\" + args[0].Substring(start.Length).Trim('/') + ".txt"));
  }
}
'@

# The other launchers. It notes what it was asked for, and starts the game whose
# id is in the request.
Build "store" @'
using System; using System.Diagnostics; using System.IO; using System.Threading;
static class Store {
  static void Main(string[] args) {
    if (args.Length == 0) { Thread.Sleep(600000); return; }
    var asked = String.Join(" ", args);
    File.AppendAllText(@"C:\Stand-in\asked.txt", asked + "\n");
    foreach (var game in Directory.GetFiles(@"C:\Stand-in", "*.game"))
      if (asked.Contains(Path.GetFileNameWithoutExtension(game))) {
        Thread.Sleep(2000);
        Process.Start(File.ReadAllText(game));
      }
  }
}
'@

function Copy-Program($name, $to) {
  New-Item -ItemType Directory -Force (Split-Path $to) | Out-Null
  Copy-Item "$work\$name.exe" $to
}

function Write-Text($path, $text) {
  New-Item -ItemType Directory -Force (Split-Path $path) | Out-Null
  Set-Content -NoNewline -Path $path -Value $text
}

# --- Steam, with a second library

$steam = "C:\Steam"
$library = "C:\More Games\SteamLibrary"
Copy-Program "steam" "$steam\steam.exe"
New-Item -Force "HKCU:\Software\Valve\Steam" | Out-Null
Set-ItemProperty "HKCU:\Software\Valve\Steam" SteamPath "c:/steam"
New-Item -Force "HKCU:\Software\Classes\steam\shell\open\command" -Value "`"$steam\steam.exe`" `"%1`"" | Out-Null
Set-Item "HKCU:\Software\Classes\steam" "URL:steam protocol"
Set-ItemProperty "HKCU:\Software\Classes\steam" "URL Protocol" ""

$paths = @($steam, $library) | ForEach-Object { $_.Replace("\", "\\") }
Write-Text "$steam\steamapps\libraryfolders.vdf" @"
"libraryfolders"
{
	"0" { "path" "$($paths[0])" }
	"1" { "path" "$($paths[1])" }
}
"@

$now = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
$played = ""
$id = 1000100
foreach ($title in "Lantern Bay", "Star Courier", "Night Tram", "Switchback", "Moss and Iron", "Cinder Valley") {
  $id += 10
  $home_ = if ($id % 20) { $steam } else { $library }
  $exe = "$home_\steamapps\common\$title\$($title.Replace(' ', '')).exe"
  Copy-Program "game" $exe
  Write-Text "$steam\stand-in\$id.txt" $exe
  Write-Text "$home_\steamapps\appmanifest_$id.acf" @"
"AppState"
{
	"appid"		"$id"
	"name"		"$title"
	"StateFlags"		"4"
	"installdir"		"$title"
	"SizeOnDisk"		"$(($id - 1000000) * 50000000)"
}
"@
  $picture = $title.ToLower().Replace(" ", "-")
  $cache = New-Item -ItemType Directory -Force "$steam\appcache\librarycache\$id"
  Copy-Item "$pictures\$picture.jpg" "$cache\library_600x900.jpg"
  if (Test-Path "$pictures\$picture-hero.jpg") { Copy-Item "$pictures\$picture-hero.jpg" "$cache\library_hero.jpg" }
  if ($title -eq "Lantern Bay") { $played += "`"$id`" { `"LastPlayed`" `"$($now - 86400)`" }" }
}
Write-Text "$steam\userdata\7\config\localconfig.vdf" "`"UserLocalConfigStore`" { `"Software`" { `"Valve`" { `"Steam`" { `"apps`" { $played } } } } }"

function Register-Link($scheme, $exe) {
  New-Item -Force "HKCU:\Software\Classes\$scheme\shell\open\command" -Value "`"$exe`" `"%1`"" | Out-Null
  Set-Item "HKCU:\Software\Classes\$scheme" "URL:$scheme protocol"
  Set-ItemProperty "HKCU:\Software\Classes\$scheme" "URL Protocol" ""
}

function Set-Values($key, $values) {
  New-Item -Force $key | Out-Null
  $values.GetEnumerator() | ForEach-Object { Set-ItemProperty $key $_.Key $_.Value }
}

$uninstall = "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"

# Valve's own tool leaves a library like Steam's behind, written by Valve.
if (Test-Path "C:\steamcmd\steamapps\appmanifest_*.acf") {
  $list = "$steam\steamapps\libraryfolders.vdf"
  Write-Text $list ((Get-Content $list -Raw).TrimEnd().TrimEnd("}") + "`t`"2`" { `"path`" `"C:\\steamcmd`" }`n}")
  Write-Host "Written by Valve:"; Get-Content "C:\steamcmd\steamapps\appmanifest_*.acf" | Write-Host
}

# --- Epic Games

$epic = "${env:ProgramFiles(x86)}\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"
Copy-Program "store" $epic
Register-Link "com.epicgames.launcher" $epic
Copy-Program "game" "C:\Program Files\Epic Games\Fathom\Fathom.exe"
Write-Text "C:\Stand-in\Fathom.game" "C:\Program Files\Epic Games\Fathom\Fathom.exe"
Write-Text "$env:ProgramData\Epic\EpicGamesLauncher\Data\Manifests\0123.item" (ConvertTo-Json @{
  AppName = "Fathom"; DisplayName = "Fathom"; InstallLocation = "C:\Program Files\Epic Games\Fathom"
  LaunchExecutable = "Fathom.exe"; CatalogNamespace = "ns"; CatalogItemId = "item"
  AppCategories = @("public", "games", "applications"); InstallSize = 9000000000
})

# --- Ubisoft Connect

$ubisoft = "${env:ProgramFiles(x86)}\Ubisoft\Ubisoft Game Launcher\UbisoftConnect.exe"
Copy-Program "store" $ubisoft
Register-Link "uplay" $ubisoft
Copy-Program "game" "C:\Ubisoft Games\Ember Pass\EmberPass.exe"
Write-Text "C:\Stand-in\4242.game" "C:\Ubisoft Games\Ember Pass\EmberPass.exe"
Set-Values "HKLM:\SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs\4242" @{ InstallDir = "C:/Ubisoft Games/Ember Pass/" }

# --- EA: only the file every EA game has next to it, no EA app

$ea = "$env:ProgramFiles\EA Games\Glass Meridian"
Copy-Program "game" "$ea\GlassMeridian.exe"
Write-Text "$ea\__Installer\installerdata.xml" @"
<?xml version="1.0" encoding="utf-8"?>
<DiPManifest version="4.0">
  <contentIDs><contentID>900100</contentID></contentIDs>
  <gameTitles><gameTitle locale="en_US">Glass Meridian</gameTitle></gameTitles>
  <runtime><launcher uid="1"><trial>0</trial>
    <filePath>[HKEY_LOCAL_MACHINE\SOFTWARE\EA Games\Glass Meridian\Install Dir]GlassMeridian.exe</filePath>
  </launcher></runtime>
</DiPManifest>
"@

# --- Xbox. Listing only: Windows starts these itself, and only real ones.

$xbox = "C:\Xbox Library\Kitefall\Content"
Copy-Program "game" "$xbox\Kitefall.exe"
$marker = [Text.Encoding]::ASCII.GetBytes("RGBX") + [BitConverter]::GetBytes([uint32]1) + [Text.Encoding]::Unicode.GetBytes("Xbox Library`0")
[IO.File]::WriteAllBytes("C:\.GamingRoot", $marker)
Write-Text "$xbox\appxmanifest.xml" '<?xml version="1.0" encoding="utf-8"?><Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"><Identity Name="Sample.Kitefall" Publisher="CN=Sample" Version="1.0.0.0"/><Properties><DisplayName>ms-resource:Title</DisplayName></Properties><Applications><Application Id="Game" Executable="GameLaunchHelper.exe"/></Applications></Package>'
Write-Text "$xbox\MicrosoftGame.config" '<?xml version="1.0" encoding="utf-8"?><Game configVersion="1"><ExecutableList><Executable Name="Kitefall.exe" Id="Game"/></ExecutableList><ShellVisuals DefaultDisplayName="Kitefall"/></Game>'

# --- Battle.net

Copy-Program "store" "${env:ProgramFiles(x86)}\Battle.net\Battle.net.exe"
Copy-Program "game" "C:\Blizzard Games\Paper Fleet\PaperFleet.exe"
Set-Values "$uninstall\Paper Fleet" @{
  DisplayName = "Paper Fleet"; Publisher = "Sample"; InstallLocation = "C:\Blizzard Games\Paper Fleet"
  UninstallString = '"C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --lang=enUS --uid=paperfleet --displayname="Paper Fleet"'
}

# --- Riot

$riot = "C:\Riot Games\Riot Client\RiotClientServices.exe"
Copy-Program "store" $riot
Copy-Program "game" "C:\Riot Games\Marble Kingdom\MarbleKingdom.exe"
Write-Text "C:\Stand-in\marblekingdom.game" "C:\Riot Games\Marble Kingdom\MarbleKingdom.exe"
Write-Text "$env:ProgramData\Riot Games\RiotClientInstalls.json" (ConvertTo-Json @{ rc_live = $riot.Replace("\", "/") })
Write-Text "$env:ProgramData\Riot Games\Metadata\marblekingdom.live\marblekingdom.live.product_settings.yaml" "product_install_full_path: `"C:/Riot Games/Marble Kingdom`"`nshortcut_name: `"Marble Kingdom.lnk`"`n"

# --- Rockstar

$rockstar = "$env:ProgramFiles\Rockstar Games\Launcher\Launcher.exe"
Copy-Program "store" $rockstar
Copy-Program "game" "C:\Rockstar Library\Copper Crown\CopperCrown.exe"
Write-Text "C:\Stand-in\Copper Crown.game" "C:\Rockstar Library\Copper Crown\CopperCrown.exe"
Set-Values "$uninstall\Copper Crown" @{
  DisplayName = "Copper Crown"; Publisher = "Rockstar Games"; InstallLocation = "C:\Rockstar Library\Copper Crown"
  UninstallString = "`"$rockstar`" -enableFullMode -uninstall=coppercrown"
}

# --- Amazon Games and itch, whose lists make-databases.mjs writes

$amazon = "$env:LOCALAPPDATA\Amazon Games\App\Amazon Games.exe"
Copy-Program "store" $amazon
Register-Link "amazon-games" $amazon
Copy-Program "game" "C:\Amazon Games\Library\Signal Ridge\SignalRidge.exe"
Write-Text "C:\Stand-in\amzn1.sample.1.game" "C:\Amazon Games\Library\Signal Ridge\SignalRidge.exe"
Copy-Program "game" "C:\itch\little-lighthouse\LittleLighthouse.exe"
node "$PSScriptRoot\make-databases.mjs"
if ($LASTEXITCODE) { throw "could not make the databases" }

# --- GOG

Copy-Program "game" "C:\GOG Games\Hollow Orchard\HollowOrchard.exe"
New-Item -Force "HKLM:\SOFTWARE\WOW6432Node\GOG.com\Games\1415" | Out-Null
$gog = @{ gameName = "Hollow Orchard"; path = "C:\GOG Games\Hollow Orchard"; exe = "C:\GOG Games\Hollow Orchard\HollowOrchard.exe" }
$gog.GetEnumerator() | ForEach-Object { Set-ItemProperty "HKLM:\SOFTWARE\WOW6432Node\GOG.com\Games\1415" $_.Key $_.Value }

# --- a folder of games without a launcher

Copy-Program "game" "C:\Loose Games\Pocket Golf\PocketGolf.exe"
Copy-Program "game" "C:\Loose Games\Pocket Golf\unins000.exe"
Copy-Program "game" "C:\Loose Games\Brick Alley\bin\x64\brick.exe"
Copy-Program "game" "C:\Loose Games\_CommonRedist\vcredist_x64.exe"
Copy-Program "game" "C:\By Hand\Tiny Trains\TinyTrains.exe"
Write-Host "The invented games are ready."
