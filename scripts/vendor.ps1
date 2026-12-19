# vendor.ps1 - keeps the code of the vendored forks (libs/egui, libs/winit, libs/rustls-rustcrypto) equal
# in every app.
# The canonical code lives in vendor/<Lib> here: everything the build reads (*.rs, *.wgsl, *.glsl, *.ttf,
# every Cargo.toml, PATCHES.md, eframe's data/icon.png, the *.js/*.dat winit includes from src/), text
# with LF, binaries as they are. Media, snapshots and the rest of each app's libs/<Lib> are the app's own
# and are not touched, except the few documents listed in $docFiles for a lib (rustls-rustcrypto's
# README and licenses): push and pull copy them too, but nothing compares them.
# The apps' scripts/check-mirror.sh compares the same files (CRLF read as LF) and fails on drift.
# Usage (at the root of the local-libs):
#   powershell -File scripts/vendor.ps1 -Lib egui -Mode verify               # source x apps, changes nothing
#   powershell -File scripts/vendor.ps1 -Lib egui -Mode push -Dirs C:\Dev\worktree-claude\local-x-tema,...
#     # source -> the given app (and template) folders: their worktrees
#   powershell -File scripts/vendor.ps1 -Lib egui -Mode push -MainCheckouts [-Apps a,b]
#     # the old default: source -> the main checkouts of every app and the template
# push with neither -Dirs nor -MainCheckouts refuses: the main checkouts stay clean on main.
#   powershell -File scripts/vendor.ps1 -Lib egui -Mode pull -From C:\Dev\worktree-claude\local-x-tema
#     # app -> source: after changing the fork in a pilot app (a new patch, a rebase on the upstream)
# push and pull refuse to run when this checkout is behind origin/main (they `git fetch` first);
# -Offline skips that check.
# local-ai is not here: its source is the Styx-Studios/local-ai repository.
param(
  [Parameter(Mandatory = $true)] [ValidateSet('egui', 'winit', 'rustls-rustcrypto')] [string]$Lib,
  [ValidateSet('verify', 'push', 'pull')] [string]$Mode = 'verify',
  # Default: every app that has libs/<Lib>
  [string[]]$Apps = @(),
  # App folders (full path) instead of -Apps; for worktrees.
  [string[]]$Dirs = @(),
  # pull: the app folder whose code becomes the source.
  [string]$From = '',
  # push without -Dirs: write into the main checkouts of the apps and the template (without this switch, push refuses).
  [switch]$MainCheckouts,
  # push/pull without checking this checkout against origin/main (no network).
  [switch]$Offline
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$src = Join-Path $root "vendor\$Lib"
$appRel = "libs\$Lib"
$appsRoot = 'C:\Dev\Styx-Studios'   # on the Arch: ~/Dev/dev-arch/Styx-Studios
# The template is pushed with the apps: an app born from it must already carry the suite's fork.
$template = 'C:\Dev\Styx-Studios-Crates\local-app-template'   # on the Arch: ~/Dev/dev-arch/Styx-Studios-Crates/local-app-template
$utf8 = New-Object System.Text.UTF8Encoding($false)
# Documents a push or pull carries along with the code (relative to libs/<Lib>, as LF). The guard does not
# read them: they are not built, so a drift in them is not an error, but a push keeps them current.
$docFiles = @{
  'rustls-rustcrypto' = @('README.md', 'UPSTREAM-README.md', 'LICENSE-MIT', 'LICENSE-APACHE')
}

# A folder as an absolute path without a trailing separator: the relative keys below are cut from it, so
# a relative or slash-ended path would give wrong keys (and Copy-Code would delete what it just copied).
function Get-FullDir([string]$dir) {
  (Resolve-Path -LiteralPath $dir).ProviderPath.TrimEnd([char]92, [char]47)
}

# The files that are compared: relative path (with /) -> full path.
function Get-CodeFiles([string]$dir) {
  $map = @{}
  if (-not (Test-Path -LiteralPath $dir)) { return $map }
  $dir = Get-FullDir $dir
  foreach ($f in Get-ChildItem $dir -Recurse -File) {
    $rel = $f.FullName.Substring($dir.Length + 1).Replace('\', '/')
    if ($rel -match '(\.rs|\.wgsl|\.glsl|\.ttf|(^|/)Cargo\.toml)$' -or $rel -match '^(PATCHES\.md|crates/eframe/data/icon\.png)$' -or $rel -match '^src/.*\.(js|dat)$') {
      $map[$rel] = $f.FullName
    }
  }
  $map
}

# The bytes with CRLF read as LF (binaries as they are).
function Get-Lf([string]$path) {
  if ($path -match '\.(ttf|png)$') { return , [System.IO.File]::ReadAllBytes($path) }
  # Latin-1 maps every byte to one char and back, so this is a byte-level replace.
  $latin1 = [System.Text.Encoding]::GetEncoding(28591)
  $text = $latin1.GetString([System.IO.File]::ReadAllBytes($path))
  , $latin1.GetBytes($text.Replace("`r`n", "`n"))
}

function Get-LfHash([string]$path) {
  $sha = [System.Security.Cryptography.SHA256]::Create()
  [System.BitConverter]::ToString($sha.ComputeHash((Get-Lf $path)))
}

# Makes $dst's code equal to $srcDir's: copies what differs (as LF), deletes code files $srcDir does
# not have, and copies the lib's documents ($docFiles) that differ. Returns how many files changed.
function Copy-Code([string]$srcDir, [string]$dstDir) {
  $from = Get-CodeFiles $srcDir
  $to = Get-CodeFiles $dstDir
  $changed = 0
  foreach ($doc in @($docFiles[$Lib])) {
    if (-not $doc) { continue }
    $a = Join-Path $srcDir $doc
    if (-not (Test-Path -LiteralPath $a)) { continue }
    $b = Join-Path $dstDir $doc
    if ((Test-Path -LiteralPath $b) -and (Get-LfHash $a) -eq (Get-LfHash $b)) { continue }
    New-Item -ItemType Directory -Force $dstDir | Out-Null
    [System.IO.File]::WriteAllBytes($b, (Get-Lf $a))
    $changed++
  }
  foreach ($rel in $from.Keys) {
    $target = Join-Path $dstDir $rel.Replace('/', '\')
    if ($to.ContainsKey($rel) -and (Get-LfHash $to[$rel]) -eq (Get-LfHash $from[$rel])) { continue }
    New-Item -ItemType Directory -Force (Split-Path -Parent $target) | Out-Null
    [System.IO.File]::WriteAllBytes($target, (Get-Lf $from[$rel]))
    $changed++
  }
  foreach ($rel in $to.Keys) {
    if (-not $from.ContainsKey($rel)) { Remove-Item $to[$rel]; $changed++ }
  }
  $changed
}

# Lists what differs between the code of two folders (empty = equal).
function Compare-Code([string]$a, [string]$b) {
  $x = Get-CodeFiles $a
  $y = Get-CodeFiles $b
  foreach ($rel in ($x.Keys | Sort-Object)) {
    if (-not $y.ContainsKey($rel)) { "only in the source: $rel" }
    elseif ((Get-LfHash $x[$rel]) -ne (Get-LfHash $y[$rel])) { "differs: $rel" }
  }
  foreach ($rel in ($y.Keys | Sort-Object)) { if (-not $x.ContainsKey($rel)) { "only in the app: $rel" } }
}

# push from, or pull into, a checkout behind origin/main would spread or overwrite with old code.
. (Join-Path $PSScriptRoot 'source-current.ps1')
if ($Mode -eq 'push') { Assert-ExplicitTargets $Dirs -MainCheckouts:$MainCheckouts -Script 'vendor.ps1' }
if ($Mode -ne 'verify') { Assert-SourceCurrent $root -Offline:$Offline }

if ($Mode -eq 'pull') {
  if (-not $From) { throw 'pull needs -From <app folder>' }
  if (-not (Test-Path -LiteralPath $From)) { throw "pull: -From $From does not exist" }
  $From = Get-FullDir $From
  # A wrong -From would empty vendor/<Lib>: the app folder must hold the fork.
  $fromLib = Join-Path $From $appRel
  if (-not (Test-Path (Join-Path $fromLib 'Cargo.toml'))) { throw "pull: $fromLib is not a vendored $Lib (no Cargo.toml)" }
  if ((Get-CodeFiles $fromLib).Count -lt 10) { throw "pull: $fromLib has almost no code; refusing to empty vendor/$Lib" }
  # A pilot branch cut before the app's main received a newer fork would write that older code back here.
  Assert-SourceCurrent $From -Offline:$Offline
  $n = Copy-Code $fromLib $src
  Write-Host "vendor/$Lib <- $From : $n file(s) changed. Commit vendor/$Lib, then push to the other apps."
  exit 0
}

if (-not (Test-Path $src)) { throw "source missing: $src" }
$Apps = @($Apps | ForEach-Object { $_ -split ',' } | Where-Object { $_ })
$Dirs = @($Dirs | ForEach-Object { $_ -split ',' } | Where-Object { $_ } | ForEach-Object {
  if (-not (Test-Path -LiteralPath $_)) { throw "-Dirs: $_ does not exist" }
  Get-FullDir $_
})
if ($Dirs.Count -gt 0) {
  $Apps = $Dirs
} elseif ($Apps.Count -eq 0) {
  $Apps = @(Get-ChildItem $appsRoot -Directory |
    Where-Object { Test-Path (Join-Path $_.FullName $appRel) } |
    ForEach-Object { $_.FullName })
  if (Test-Path (Join-Path $template $appRel)) { $Apps += $template }
  $Dirs = $Apps
}

$fail = 0
foreach ($app in $Apps) {
  $appDir = if ($Dirs.Count -gt 0) { $app } else { Join-Path $appsRoot $app }
  $dst = Join-Path $appDir $appRel
  if (-not (Test-Path $dst)) { Write-Warning "$app : no $appRel"; $fail++; continue }
  if ($Mode -eq 'push') {
    $n = Copy-Code $src $dst
    if ($n -gt 0) { Write-Host "$app : $n file(s) copied or removed" }
  }
  $diff = @(Compare-Code $src $dst)
  if ($diff.Count -eq 0) {
    Write-Host "$app : OK"
  } else {
    Write-Host "$app : DIFFERS"
    $diff | Select-Object -First 20 | ForEach-Object { Write-Host "  $_" }
    $fail++
  }
}
if ($fail -gt 0) { throw "$fail app(s) differ from vendor/$Lib." }
Write-Host "Every app matches vendor/$Lib."
