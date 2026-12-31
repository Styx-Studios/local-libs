# local-libs

The single source of the Local suite's **own** libraries (the craft standard). The apps do not depend on
this repository by path or git: each one keeps a **vendored copy** in `libs/craft-libs/crates/<crate>`,
and this repository is the **source of truth** that the sync script replicates and guards.

## How it works (copy script, the `local-ai` model)

- **Source:** `crates/<crate>` here.
- **Copies:** `libs/craft-libs/crates/<crate>` in each app.
- **Sync:** `powershell -File scripts/sync.ps1 -Mode verify` compares the source with the apps by directory
  hash; `-Mode push -Dirs <app worktree>[,...]` copies into those folders and compares (a crate new to an
  app: the push creates the copy). Without `-Dirs` a push refuses: the apps' main checkouts stay clean on
  `main`, and `-MainCheckouts` writes there anyway (the old default). The committed `HASHES.<crate>`
  declares the canonical state: a source that differs from its manifest fails the verify;
  `-Mode hashes` rewrites only the manifest (no app is touched).
- **Icons of the update dialog:** `crates/update/assets/icons/*.png` (128 px) mirror each app's
  `hicolor/128x128`. An app's icon changed → `powershell -File scripts/sync-icons.ps1 -Mode pull` (copies
  only the ones that differ; `-Mode check`, the default, only compares and exits 1 on a difference;
  `-AppsRoot` for the Arch) → `sync.ps1 -Mode push -Dirs <app worktrees>` to replicate the crate to the apps. The PNG → app →
  source table is at the top of the script.
- **MSI installer:** `python -I scripts/wix-check.py <app> <ref> <wxs> <package.ps1>` compiles the `.wxs`
  with fake binaries (seconds, no release build). Run it before merging any change to `packaging/windows`.
- **Build:** happens inside each app's `craft-libs` workspace (the crate inherits the workspace fields,
  lints and the app's path patches: the vendored egui/winit). This repository is **not a build
  workspace**. The crates' own tests run in the app template (`local-app-template`, `cargo xtask libs`).

## Why a copy script (decisions of 2026-11-13, plano-bibliotecas.md)

Rejected: **submodule** (one pointer per app per change, plus protocol), **crates.io** (suite-specific
crates, with the catalog and bundle ids, are not publishable as they are), **direct path dependency** (the
CI clones one repository per app). **Honest gain:** it removes drift; it does not remove replicating the
commit in each app, which no mechanism does.

## Crates

| crate | origin | notes |
|---|---|---|
| `craft-update` | a conscious permanent fork of the storytold upstream | out of the scope of the upstream sync. The update check reads github.com's `releases/latest` redirect and the release's `SHA256SUMS.txt` (no REST API, so no hourly limit); every release must publish `SHA256SUMS.txt`. An app can choose the arguments it is started again with, and `CRAFT_UPDATE_TEST_DIR` turns the updater off for a window test, release builds included (both in the crate's README). On Linux a system package is installed through `pkexec /bin/sh -c <script>`, which copies the package where only root can write and checks its SHA-256 before the installer reads it: a conscious choice, and the reason the polkit prompt names `/bin/sh` rather than `apt-get`, `dnf` or `pacman`. |
| `craft-ai-ui` | extracted from Local Obsidian | the suite's AI surface: `ConnectionsPanel`, `StatusStrip`, `ChatPanel`, `WindowPolicy` (`ContextSource`/`LastN`/a budget with the priority current turn > last N > document). egui only, no network: the app starts its own stream and feeds the panel; prompts, context and apply stay in the app. The roll draws the assistant's Markdown (its own small parser: headings, emphasis, code, lists, quotes; tables as monospace text; read once per line of the roll, the streaming answer only when it grows; bold in the app's `bold` or `semibold` family when the theme registers one; `last_answer` stays the Markdown as written). Visual QA: `--features snapshot` with `CRAFT_AI_UI_SNAPSHOT_DIR` renders the panel to PNGs. A failed request reads as a sentence (`Problem`: a refused key, a model not found, a limit, a provider down, the network) with the status and the provider's message cut short, the whole text under Details with keys taken out; a missing connection (`finish_unconfigured`, or an error equal to `not_configured`) and a refused key offer the connections form. `set_note(text, NoteTone)` puts the app's own line under the last turn, never sent to the model nor in `last_answer`. A question that got no words (a failure or a stop before any, or an answer the app only acted on) is followed in the next request by a stand-in turn (`SILENT_TURN`, or the app's own words through `set_silent_turn`), so the roles alternate as chat templates require, and the roll keeps no such turn; a retry replaces what a failed stream left with the answer that comes, two answers in a row go as one turn, and the window never opens on an answer whose question was cut out; `last_answer` is the answer to the last question or nothing, never an older one. Quiet and warning text (the note, the chip, the failure's provider line, the strip, the form's captions) is measured against the fill it is painted on and moved toward the palette's strong text until it reaches 4.5:1 (`contrast`). The newer words are `ChatTexts` (English by default; `show_with` takes the app's). First consumer: Local Obsidian. |
| `craft-desktop-theme` | replaces the own readers of Sheets, Office, PDF, Paint and Photo | makes `ctx.system_theme()` answer on Linux, where winit reports no theme: an egui plugin copies into the `RawInput` the answer of the XDG portal (the observer of the vendored `craft-platform`, feature `appearance`, which follows the change signal). Use: `craft_desktop_theme::follow(&cc.egui_ctx)` once in the binary, never in a test. Windows/macOS: installs nothing. |
| `craft-icons` | shell standardisation (SVGs from the Local Vector and Local PDF catalogs) | one Lucide icon (ISC) per concept the suite shares (theme, settings, language, help, update, AI, file, edit, status), through the `Icon` enum and the `ALL` table in the shape of craft-ui's `SvgIconSet`. No dependencies. An icon of an app-specific tool stays in the app's catalog. |
| `craft-palette` | shell standardisation (model: Local Mind) | the suite's command palette: a search box over the commands the app lists (id, name, group, shortcut, enabled), filtered by word start ignoring case, accents and punctuation (with punctuation in the query, the names that have the text as typed come first: "+0.5" before "-0.5"; punctuation alone finds only those), ↑/↓/Enter/Esc. Ctrl+K only where the app does not use it (`Palette::shortcut_pressed`); the toolbar magnifier always opens it. Text, arrows and Enter that arrive in one frame count in the order they were pressed. A held Ctrl+K or Enter counts once; the repeats of an Enter still down after the palette closed are the app's, which must not let them confirm what the command opened. egui only. |
| `craft-platform` | inherited from storytold/craft-libs (base `1e6f1278`); ours since 2026-12-04 (P12 of the general review) | small platform services: the desktop theme through the XDG portal (`appearance`), dialogs, an egui bridge, and the window's graphics (`eframe`: `graphics::Launch::new(name).run(options, creator)` in the place of `eframe::run_native`; recipe in the crate's README). A Vulkan or OpenGL driver that faults while loading takes the process down before the window appears, so on Windows the wgpu instance never has Vulkan, and has OpenGL only where DirectX 12 has no usable GPU: a short-lived DirectX 12-only probe decides, DirectX 12 alone with a hardware adapter that meets eframe's limits, `DX12 | GL` when WARP is there and no such GPU, `GL` with no adapter or only GPUs short of the limits, and on 32-bit builds. With both, the crate orders the adapters: DirectX 12 GPU, OpenGL GPU, WARP. So a GPU without a DirectX 12 driver draws through OpenGL rather than on the CPU; the risk that stays is a machine with no DirectX 12 GPU (a Radeon older than GCN, a hypervisor's display adapter) whose OpenGL driver faults while loading: it falls before the window, and `WGPU_BACKEND=dx12` brings WARP back. DirectX 12 shaders compile with FXC. `WGPU_BACKEND` and `WGPU_DX12_COMPILER` still choose; `WGPU_BACKEND` skips the probe, the order and the second start, and counts as unset when it names no backend. `Launch` starts once more when graphics fail before the app is created, on what is left (after DirectX 12 on a GPU, another GPU of DirectX 12, OpenGL's or else WARP; after OpenGL, DirectX 12; after both, WARP), tells the person when nothing opens (on stderr when it leads anywhere, under automation and off Windows; in a message box otherwise), and keeps a small record of each start in the file the app names. `configure`, `fallback_backends` and `set_backends` stay for an app that calls eframe itself. Other platforms keep eframe's default). An app that mirrors the new version commits its `Cargo.lock` with it: the lock lists the optional `eframe`, `log`, `rfd` and `winapi-util` dependencies even with the feature off (the last two are Windows only here, for the message box and for whether stderr leads anywhere, and are the ones the apps already have). It was identical in every app (only the line endings varied). Out of the upstream sync. `browser.rs` and the `tests/browser_*` tests are leftovers of the web version: they can go in a separate step. |
| `craft-i18n` | inherited from storytold/craft-libs (base `1e6f1278`); ours since 2026-12-04 (P12) | TSV catalogs, plurals and collation through ICU (data in `data/*.postcard`). It was identical in every app that uses it (only the line endings varied). Out of the upstream sync. |
| `craft-window` | inherited from storytold/craft-libs (base `1e6f1278`); ours since 2026-12-04 (P12) | who draws the window frame (the desktop or the app), the app's strip as the title bar and, with `egui`, the window list, the cascade and the Window menu for apps with one window per document. There were two generations (the small one was the big one minus additions); the source is the big one. Out of the upstream sync. |
| `craft-tray` | extracted from Local Keys, Local Utils and Local Agenda, which each carried a copy | the tray icon and the start-with-the-system switch, one API. `spawn(Spec { id, tooltip, art, click, menu }, sender)` sends the app's own commands and returns a `Tray` whose drop removes the icon. Windows: `tray-icon` on its own thread, the glyph following the taskbar's theme and scale, the menu on the right click only. Linux: a StatusNotifierItem through `ksni` over `zbus`, pure Rust (no GTK, glib or libappindicator at build or at run time); KDE shows it natively, GNOME needs the AppIndicator extension, and with no tray host the item just never shows. `autostart::Entry`: the `HKCU\…\Run` value on Windows, `~/.config/autostart/*.desktop` on Linux; it needs no tray backend, so an app that only starts with the system on a platform turns the default `tray` feature off there (no `tray-icon`, `ksni` or `zbus` behind it). The glyphs come from the app (`art!("../icons/tray")`, the eight PNGs of the studio's `tray-icons`). The only crate here with `unsafe` (the Win32 message loop, in `src/win32.rs`), so it does not inherit the workspace lints. On Wayland a window cannot be hidden and shown again: close-to-tray stays Windows-only until an app is designed for it. |
| `craft-a11y` | new, for the suite's accessibility standard | a test helper (dev-dependency, next to the app's `egui_kittest`): `assert_tab_reaches_all(&mut harness, "screen")` presses Tab until focus is back on the first stop and fails with one line per control that never had focus. Expected to take focus: every input role (`egui::accessibility::is_input`) but `Splitter`, enabled, not read-only and, with a modal open, inside it. A control that keeps Tab for itself (`TextEdit::lock_focus`) is one finding, a trap, not one per control after it. `not_reached_by_tab` returns the findings; `Options::without(&[Role])` and `without_composite_items()` take roles out for a documented exception (items reached with the arrow keys, as in `craft-palette`). Focus that vanishes mid-walk (a control rebuilt under another id) is one finding too, at the last stop before it. Input widgets with no accessible name are findings as well: kittest has that check (`Harness::check_accessibility`), but it only runs when the ui settles (`Harness::run`), so a test that steps frame by frame was never checked. |
| `craft-mcp` | extracted from Local Vector; adapted from `storytold/vectorcraft` + `storytold/wordcraft` (MIT OR Apache-2.0, credit in the crate's README) | the suite's MCP plumbing: stdio server `Server<Handler>` (JSON-RPC 2.0, MCP revisions, batch, panic→error), `script` (`run --script job.json`: an array or JSON Lines + `"$N"` references), `automation` (the `--automation-read-root`/`--automation-write-root` flags + containment), `control_auth` (the token every control-channel connection sends first: server handshake with its own pool for unauthenticated connections, per-port token file under the listener's real port, client lookup that sends the token to one loopback address per connection, a host name only to IPv4, the strict `--control-token` flag; the wire format of Local Sheets and Local Slides) and `remote` (`mcp --connect PORT`, loopback only, with or without the token). Dependencies: `serde_json` and `getrandom` (the generated token). |

**Entry rule:** a new crate only comes here when (a) it already lives, identical, in 2+ apps, or (b) the
template of a new app requires it (F10). A kit or capability (editor-kit, media-kit, vault-kit) is only
born from a finished real app.

**Manifest of a new crate:** always `publish = false`. A `path` dependency without a version (another
vendored crate, e.g. `craft-platform`) in a publishable crate fails `cargo-deny` (`wildcards`) in the apps
whose `deny.toml` does not exempt the crate; the local `cargo check`, clippy and tests do not catch it: run
`cargo deny check bans` in an app before pushing.

## Assets

| Asset | Origin | What it is |
|---|---|---|
| `assets/craft-fonts` | the single source of the suite's fonts (before, spread in versions across the apps) | the suite's vendored fonts (CJK, Arabic, Hebrew, Devanagari, extra Latin): the build input `CRAFT_FONTS_DIR`, which each app points at `assets/craft-fonts` in `.cargo/config.toml`. Mirrored in `<app>/assets/craft-fonts` **only in the apps that embed those scripts** (keys, image, utils and player do not carry them): `sync.ps1 -Asset craft-fonts`. |

## Vendored forks (`vendor/`)

Every app carries its own copy of the forked `egui`, `winit` and `rustls-rustcrypto` (`libs/egui`,
`libs/winit`, `libs/rustls-rustcrypto`, the pure-Rust TLS provider of `craft-update` and `local-ai`;
patches listed in their `PATCHES.md`). `vendor/<lib>` here is the **canonical code** of those forks:
everything the build reads (`*.rs`, `*.wgsl`, `*.glsl`, `*.ttf`, every `Cargo.toml`, the `PATCHES.md`,
eframe's `data/icon.png`, the `*.js`/`*.dat` winit includes from `src/`), text with LF and binaries as they
are. Other media, test snapshots and the rest of the tree stay in the apps, except `rustls-rustcrypto`'s
README and licenses, which a push carries along (the guard does not compare them).

- **Guard:** each app's `scripts/check-mirror.sh` compares the code of `libs/egui`, `libs/winit` and
  `libs/rustls-rustcrypto` with `vendor/` (CRLF read as LF), and the code of `libs/local-ai` with the
  [`Styx-Studios/local-ai`](https://github.com/Styx-Studios/local-ai) repository, its single source.
  Equal to the current source: ok; equal to an older one: warning; anything else: error, with the files.
  An app that has one of those `libs/<lib>` and a source without `vendor/<lib>` is an error too.
- **Which source the guard reads:** on the app's `main`, this repository's `main`. On any other branch,
  this repository's branch **of the same name** when it exists, else `main`.
- **Push to the apps:** `powershell -ExecutionPolicy Bypass -File scripts/vendor.ps1 -Lib egui -Mode push -Dirs <app and template worktrees>`
  (without `-Dirs` it refuses; `-MainCheckouts` pushes to the main checkout of every app and of the
  template, the old default). `-Mode verify` only compares.
- **Changing the fork** (new patch, rebase on the upstream): give the change one branch name, say
  `claude/egui-next`, here and in the pilot app. Do it in the pilot app, then
  `vendor.ps1 -Lib egui -Mode pull -From <pilot app folder>` and commit `vendor/egui` on that branch here:
  the pilot's guard reads it from the branch of the same name, so both are green before either is merged.
  Merge this repository first, then push to the other apps.
- Never reformat a vendored tree (`cargo fmt --all` does): the guard reads that as drift.

## Change flow

1. Edit **here**, run `bash scripts/check-format.sh` (every `.rs` of `crates/` against this `rustfmt.toml`; the CI fails on it) and
   `sync.ps1 -Mode push -Dirs <app worktrees>`. Push modes of `sync.ps1` and `vendor.ps1` (and the pull of
   `vendor.ps1`) refuse a checkout that is behind `origin/main`, so a machine that has not pulled cannot
   spread old code; `-Offline` skips the check.
2. Commit this repository (`crates/` + `HASHES.<crate>` together) and push.
3. Commit each changed app (the message points at the source commit) and push: each app's CI checks the
   build.
4. A line in `local-deps` when the change alters dependencies.

Commits in Portuguese, without Co-Authored-By. Never edit an app's copy directly: the verify reports the
drift and the next push overwrites it.
