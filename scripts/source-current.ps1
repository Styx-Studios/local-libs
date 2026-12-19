# source-current.ps1 - dot-sourced by sync.ps1 and vendor.ps1.
# Assert-ExplicitTargets: a push writes only into the app folders given with -Dirs (worktrees). The main
# checkouts of the apps stay clean on main (release.sh and sync-home.sh move them); writing there takes an
# explicit -MainCheckouts.
# Split-List: `powershell -File` hands "a,b" over as one string, and an empty variable leaves "" or ",":
# split on commas and drop the blanks BEFORE deciding anything (-Dirs "," is no folder at all).
function Split-List([string[]]$List) {
  @($List | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
}

function Assert-ExplicitTargets([string[]]$Dirs, [switch]$MainCheckouts, [string]$Script) {
  if ((Split-List $Dirs).Count -gt 0 -or $MainCheckouts) { return }
  throw ("push without -Dirs would write into the main checkouts of the apps, which stay clean on main. " +
    "Pass the app worktrees: $Script -Mode push -Dirs C:\Dev\worktree-claude\<app>-<topic>[,...] " +
    "(a new app folder gets the copy). To write into the main checkouts anyway (the old default), add -MainCheckouts. Nothing was copied.")
}

# Assert-SourceCurrent: refuses to copy from (or into) a checkout that does not contain its origin/main. On a machine that
# has not pulled, a push would roll the apps back to old code, and vendor.ps1's pull would write a pilot
# app's fork over a stale vendor/. A checkout ahead of origin/main (the branch carrying the change that
# is being rolled out) is fine.
function Assert-SourceCurrent([string]$repo, [switch]$Offline) {
  if ($Offline) { Write-Warning 'source not checked against origin/main (-Offline)'; return }
  & git -C $repo fetch -q origin
  if ($LASTEXITCODE -ne 0) {
    throw 'git fetch failed: the source cannot be checked against origin/main. Fix the network, or pass -Offline to copy anyway.'
  }
  & git -C $repo rev-parse -q --verify origin/main | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "$repo has no origin/main to check against. Nothing was copied." }
  & git -C $repo merge-base --is-ancestor origin/main HEAD
  if ($LASTEXITCODE -ne 0) {
    $behind = & git -C $repo rev-list --count HEAD..origin/main
    throw "the checkout $repo is $behind commit(s) behind origin/main: pull (or rebase the branch) first. Nothing was copied."
  }
}
