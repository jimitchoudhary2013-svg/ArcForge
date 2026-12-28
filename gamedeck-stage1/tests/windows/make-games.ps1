# Gives a clean Windows machine something for GameDeck to find: invented games,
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

# Steam starts a game when Windows hands it a steam:// link.
Build "steam" @'
using System.Diagnostics; using System.IO; using System.Threading;
static class Steam {
  static void Main(string[] args) {
    const string start = "steam://rungameid/";
    if (args.Length == 0 || !args[0].StartsWith(start)) { Thread.Sleep(600000); return; }
    Thread.Sleep(3000);
    Process.Start(File.ReadAllText(@"C:\Steam\stand-in\" + args[0].Substring(start.Length).Trim('/') + ".txt"));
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

# --- Epic Games

Copy-Program "steam" "${env:ProgramFiles(x86)}\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"
Copy-Program "game" "C:\Program Files\Epic Games\Fathom\Fathom.exe"
Write-Text "$env:ProgramData\Epic\EpicGamesLauncher\Data\Manifests\0123.item" (ConvertTo-Json @{
  AppName = "Fathom"; DisplayName = "Fathom"; InstallLocation = "C:\Program Files\Epic Games\Fathom"
  LaunchExecutable = "Fathom.exe"; CatalogNamespace = "ns"; CatalogItemId = "item"
  AppCategories = @("public", "games", "applications"); InstallSize = 9000000000
})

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
Write-Host "9 invented games are ready."
