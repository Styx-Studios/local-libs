# sync.ps1 - sincroniza uma crate do local-libs para os apps da suite.
# Uso:
#   powershell -File scripts/sync.ps1 -Mode verify                       # confere a fonte + os apps (nao altera nada)
#   powershell -File scripts/sync.ps1 -Crate x -Mode push -Dirs C:\Dev\worktree-claude\local-sheets-tema,...
#     # copies the source into the given app folders (worktrees) and checks; creates the copy if the app has no such crate yet
#   powershell -File scripts/sync.ps1 -Asset craft-fonts -Mode push -Dirs ...   # asset: assets/<Asset> -> <app>/assets/<Asset>
#   powershell -File scripts/sync.ps1 -Crate x -Mode push -MainCheckouts [-Apps a,b]
#     # the old default: writes into the main checkouts in C:\Dev\Styx-Studios (every one that has the crate)
# push with neither -Dirs nor -MainCheckouts refuses: the main checkouts stay clean on main.
#   powershell -File scripts/sync.ps1 -Crate x -Mode hashes   # only rewrites HASHES.<crate> from the source (no app;
#     # -Dirs, -Apps and -MainCheckouts refuse)
# HASHES.<crate>: one line per file, "path size SHA256", in ordinal order of the UTF-16 text (the same as
# LC_ALL=C sort for names inside the BMP). Both checkers (verify here, check-hashes.sh in the CI) compare the lines
# as a set, so the order never fails a check, and a manifest from either PowerShell (5.1 or 7) reads the same.
# push recusa quando este checkout esta atras do origin/main (da um git fetch); -Offline pula a conferencia.
# Requer: PowerShell 5.1+, git nos repos. Rodar na raiz do repo local-libs.
param(
  [ValidateSet('verify', 'push', 'hashes')] [string]$Mode = 'verify',
  # A crate da fonte (`crates/<Crate>`) e o manifesto (`HASHES.<Crate>`).
  [string]$Crate = 'update',
  # Um asset (`assets/<Asset>`, manifesto `HASHES.asset-<Asset>`) no lugar de uma crate; vai para
  # `<app>/assets/<Asset>`.
  [string]$Asset = '',
  # Default: todos os apps que tiverem libs/craft-libs/crates/<Crate>
  [string[]]$Apps = @(),
  # Pastas de app (caminho completo) no lugar de -Apps; para worktrees e crate nova.
  [string[]]$Dirs = @(),
  # push without -Dirs: write into the apps' main checkouts (without this switch, push refuses).
  [switch]$MainCheckouts,
  # push sem conferir a fonte contra o origin/main (sem rede).
  [switch]$Offline
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
# The name becomes a path (crates\<Crate>, HASHES.<Crate>, the apps' copy): a plain folder name of the source only.
foreach ($n in @(@('-Crate', $Crate, 'crates'), @('-Asset', $Asset, 'assets'))) {
  if ($n[0] -eq '-Asset' -and -not $Asset) { continue }
  if ($n[0] -eq '-Crate' -and $Asset) { continue }
  if ($n[1] -cnotmatch '^[a-z0-9][a-z0-9-]*$' -or -not (Test-Path -PathType Container (Join-Path $root "$($n[2])\$($n[1])"))) {
    throw "$($n[0]) '$($n[1])': not a folder of $($n[2])\ (a name like ai-ui). Nothing was written."
  }
}
if ($Mode -eq 'hashes' -and ($Dirs.Count -gt 0 -or $Apps.Count -gt 0 -or $MainCheckouts)) {
  throw '-Mode hashes rewrites only the manifest of the source: -Dirs, -Apps and -MainCheckouts do not go with it. Nothing was written.'
}
if ($Asset) {
  $src = Join-Path $root "assets\$Asset"
  $appRel = "assets\$Asset"
  $manifestName = "HASHES.asset-$Asset"
  $Crate = "asset $Asset"
} else {
  $src = Join-Path $root "crates\$Crate"
  $appRel = "libs\craft-libs\crates\$Crate"
  $manifestName = "HASHES.$Crate"
}
$appsRoot = 'C:\Dev\Styx-Studios'   # no Arch: ~/Dev/dev-arch/Styx-Studios

if (-not (Test-Path $src)) { throw "fonte ausente: $src" }
# push de uma fonte atras do origin/main levaria codigo velho aos apps (PC que nao deu pull).
. (Join-Path $PSScriptRoot 'source-current.ps1')
$Dirs = @(Split-List $Dirs)
foreach ($d in $Dirs) {
  if (-not (Test-Path -PathType Container $d)) { throw "-Dirs: $d is not a folder. Nothing was copied." }
}
if ($Mode -eq 'push') {
  Assert-ExplicitTargets $Dirs -MainCheckouts:$MainCheckouts -Script 'sync.ps1'
  Assert-SourceCurrent $root -Offline:$Offline
}

# `powershell -File` entrega "a,b" como um texto so: separa aqui.
$Apps = @($Apps | ForEach-Object { $_ -split ',' } | Where-Object { $_ })
if ($Dirs.Count -gt 0) {
  $Apps = $Dirs
} elseif ($Apps.Count -eq 0) {
  $Apps = Get-ChildItem $appsRoot -Directory |
    Where-Object { Test-Path (Join-Path $_.FullName $appRel) } |
    ForEach-Object { $_.Name }
}

function Get-DirHash([string]$dir) {
  # Ordinal sort of the lines (byte order, as LC_ALL=C sort): Sort-Object follows the culture, and PowerShell 5.1
  # and 7 order the same files differently.
  [string[]]$lines = @(foreach ($f in (Get-ChildItem $dir -Recurse -File)) {
    $rel = $f.FullName.Substring($dir.Length + 1).Replace('\', '/')
    $h = (Get-FileHash $f.FullName -Algorithm SHA256).Hash
    "$rel $($f.Length) $h"
  })
  [Array]::Sort($lines, [System.StringComparer]::Ordinal)
  ($lines -join "`n")
}
function Test-SameLines([string]$a, [string]$b) {
  # The same set of lines, whatever the order (a manifest written by an older sync.ps1 is in culture order).
  $x = @($a -split "`r?`n" | Where-Object { $_ }); $y = @($b -split "`r?`n" | Where-Object { $_ })
  [Array]::Sort($x, [System.StringComparer]::Ordinal); [Array]::Sort($y, [System.StringComparer]::Ordinal)
  ($x -join "`n") -ceq ($y -join "`n")
}

$srcHash = Get-DirHash $src
$srcCount = (Get-ChildItem $src -Recurse -File).Count
if ($srcCount -eq 0) { throw "$src has no file: nothing to mirror (wrong -Crate/-Asset?). Nothing was written." }
Write-Host "fonte ($Crate): $srcCount arquivos"

# 1. manifest no repo (fonte de verdade declarada)
$manifestPath = Join-Path $root $manifestName
if ($Mode -in 'push', 'hashes') {
  [System.IO.File]::WriteAllText($manifestPath, $srcHash, (New-Object System.Text.UTF8Encoding($false)))
  if ($Mode -eq 'hashes') { Write-Host "$manifestName rewritten from the source; no app touched."; exit 0 }
} elseif (Test-Path $manifestPath) {
  if (-not (Test-SameLines $srcHash ([System.IO.File]::ReadAllText($manifestPath)))) {
    throw "DRIFT: $Crate diverge do $manifestName commitado - rode -Mode hashes (so o manifesto) ou -Mode push -Dirs <worktrees> para regenerar (e explique no commit por que a fonte mudou)."
  }
}

# 2. apps
$fail = 0
foreach ($app in $Apps) {
  $appDir = if ($Dirs.Count -gt 0) { $app } else { Join-Path $appsRoot $app }
  $dst = Join-Path $appDir $appRel
  if ($Mode -eq 'push' -and $Dirs.Count -gt 0 -and -not (Test-Path $dst)) {
    New-Item -ItemType Directory -Force $dst | Out-Null
  }
  if (-not (Test-Path $dst)) { Write-Warning "$app : destino ausente ($dst)"; $fail++; continue }
  if ($Mode -eq 'push' -and (Get-DirHash $dst) -ne $srcHash) {
    robocopy $src $dst /MIR /NFL /NDL /NJH /NJS /NP | Out-Null
    # robocopy: 0-7 = sucesso (com ou sem copia), 8+ = falha.
    if ($LASTEXITCODE -ge 8) { throw "$app : robocopy falhou (codigo $LASTEXITCODE)" }
    # O robocopy preserva a data da fonte. Se ela for mais velha que o ultimo build do app, o cargo
    # acha a crate "fresh" e roda o codigo antigo. Data de agora em tudo que foi espelhado.
    $now = Get-Date
    Get-ChildItem $dst -Recurse -File | ForEach-Object { $_.LastWriteTime = $now }
  }
  $ok = (Get-DirHash $dst) -eq $srcHash
  Write-Host ("{0} : {1}" -f $app, $(if ($ok) { 'OK' } else { 'DIVERGE' }))
  if (-not $ok) { $fail++ }
}
if ($fail -gt 0) { throw "$fail app(s) divergente(s) da fonte." }
Write-Host "Todos os apps conferem com a fonte ($Crate)."
