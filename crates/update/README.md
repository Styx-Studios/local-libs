# craft-update

The in-app updater of the Local apps: the update check (github.com's `releases/latest` redirect and
the release's `SHA256SUMS.txt`), the startup prompt, the download checked against its SHA-256, and
the restart helper that installs once the app has closed. Source of truth: this folder in
`local-libs`; the apps carry mirrored copies (see the repository's README).

## For an app's tests

- An `Updater` built in a test must get its own folders: `Updater::new(..).with_paths(Paths::under(tempdir))`.
  Without them it uses the app's real folders: it takes the window lock (`<cache>/window.lock`)
  and reads and clears the error the last real update left.
- A test that only needs the prompt can also stand in for the network with `with_source(..)`; with a
  source and no paths, the updater touches no folders at all.

## The window lock

Every window of an app holds a shared lock on `<cache>/window.lock` while it lives (taken by its
`Updater` on the first frame). The restart helper tests it with an exclusive lock: while any window
holds it, nothing is installed under it and no second copy is started. A background agent or an MCP
server of the same program has no `Updater`, so it never counts.
