# PandaLauncher

An open-source Minecraft Java Edition launcher. It is written in Rust and uses
[Slint](https://slint.dev) for the user interface. No webview, no HTML, no CSS.

The look is a near-black, monochrome shell: a frameless window with a custom
title bar, an icon-only navigation rail, and soft ribbon art in the background.
Colours follow Material 3 roles generated from one seed; the only fixed accent
is a small green "online" dot.

## Current state

**Phase 3: the shell, real instances, and real game file downloads.**

What works today:

- A resizable 1100x700 frameless window (minimum 900x580) with a custom title
  bar: logo, name, version pill, account chip, and minimize / maximize / close.
  Drag the bar to move the window; a 6 px border resizes it.
- An icon-only left rail (Home, Instances, Downloads, Settings, Info) with an
  animated selection.
- A Home page with an avatar greeting, online state, date, a News Feed card and
  a "Jump Back In" column. The moon button switches light and dark.
- An Instances page with a header, an Instance button and wide art cards.
- An instance detail page: banner, loader and version chips, action icons,
  Mods / Resource Packs / Datapacks / Shaders tabs, and an empty mods state.
- An instance settings page: back, General / Installation / Java sub-nav,
  instance name, icon, banner, Duplicate and Delete.
- A Downloads page that shows whether the target version's metadata, client
  jar, libraries and assets are on disk, with one button that fetches what is
  missing and a progress bar with per-stage text.
- A Material 3 colour system: 31 roles for light and dark, generated from one
  seed colour in `launcher-core`, loaded into the Slint `Tokens` global.
- Real instances on disk: create with the Instance button, rename in the
  instance settings, duplicate, and delete to `.trash`.
- Home "Jump Back In" shows the three most recently updated instances.
- A settings file with a schema version, atomic writes and a corrupt-file
  backup.

What does **not** work yet, by design: there is no Java detection, no
Microsoft login and no game launch. Install still does nothing.
Card art and banners are gradient placeholders with a monogram; real Minecraft
art comes later.

## Data on disk

The game directory is:

- Linux: `~/.local/share/pandalauncher`
- Windows: `%APPDATA%\PandaLauncher`
- macOS: `~/Library/Application Support/PandaLauncher`

`PANDALAUNCHER_HOME` overrides it. Folders are created only when needed.

```
game/
  instances/<uuid>/
    instance.json
    minecraft/
    logs/
    mods/
  instances/.trash/<uuid>/     deleted instances, until purged
  settings.json
```

`instance.json` holds the id, name, Minecraft version, loader block, optional
game directory override, created/updated UTC timestamps, play time in seconds
and notes. Writes go through a temp file and a rename. A corrupt settings file
moves to `settings.json.bak` and the launcher starts from defaults.

The shared game data sits next to the instances:

```
versions/
  version_manifest_v2.json      cached Mojang version manifest
  version_manifest_v2.meta.json ETag and fetch time
  <id>/
    <id>.json                   copy of the version json
    <id>.jar                    client jar
    assets_index.json           copy of the asset index
    natives/                    unpacked native libraries
libraries/                      maven layout, shared by all versions
assets/
  indexes/<id>.json             asset index
  objects/<xx>/<hash>           asset objects
```

Phase 3 fetches the version metadata, the client jar, libraries and assets.
The manifest is cached for an hour and revalidated with its ETag, so a start
needs no network. Every file is checked against its size and sha1, existing
files that already match are skipped, and a wrong hash is an error, not a
retry loop. Four worker threads download at a time.

## Repository layout

```
Cargo.toml                     workspace
crates/launcher-core/          no UI deps: model, paths, stores, palette, tests
crates/pandalauncher/          the Slint app binary
crates/pandalauncher/ui/       Slint files: tokens, components, pages
.github/workflows/ci.yml       fmt, clippy, tests and build
```

The split is deliberate. Later phases put version manifests, file verification
and launch arguments in `launcher-core` with unit tests, and keep Slint as a
thin view on top.

## Build and run

You need Rust stable (the Slint 1.19 minimum is Rust 1.95). The repository pins
`stable` with `rust-toolchain.toml`, so `cargo` will fetch it for you.

```sh
cargo run -p pandalauncher
```

Release build:

```sh
cargo build --release -p pandalauncher
./target/release/pandalauncher
```

To see the empty state, point `PANDALAUNCHER_HOME` at a new folder.

### Linux

Slint's default backend on Linux is winit with the FemtoVG (OpenGL) renderer.
At build time you need the development headers, and at run time you need an X11
or Wayland session with working OpenGL drivers.

Ubuntu / Debian:

```sh
sudo apt-get update
sudo apt-get install -y \
  build-essential pkg-config \
  libxkbcommon-dev libxkbcommon-x11-dev \
  libfontconfig1-dev libgl1-mesa-dev \
  libx11-xcb-dev libxcb1-dev libxcb-shape0-dev libxcb-xfixes0-dev

cargo run -p pandalauncher
```

Fedora:

```sh
sudo dnf install gcc gcc-c++ pkg-config \
  libxkbcommon-devel libxkbcommon-x11-devel \
  fontconfig-devel mesa-libGL-devel \
  libX11-xcb libxcb-devel

cargo run -p pandalauncher
```

Arch Linux:

```sh
sudo pacman -S --needed base-devel pkgconf libxkbcommon \
  fontconfig mesa libx11 libxcb

cargo run -p pandalauncher
```

### Windows

1. Install the [Rust toolchain](https://rustup.rs) with the MSVC target. Accept
   the Visual Studio Build Tools prompt, or install "Desktop development with
   C++" from the Visual Studio Installer.
2. Run:

```powershell
cargo run -p pandalauncher
```

Windows needs no extra system packages. Slint uses winit and OpenGL
(`opengl32`), which ships with the operating system.

### Slint runtime notes

- The default features of `slint` are used: winit backend, FemtoVG renderer,
  accessibility and the standard widgets. No extra features are enabled.
- On Linux the window needs a display server. A headless CI runner can build
  the app but cannot open the window.
- If a machine has no usable OpenGL, try `SLINT_BACKEND=winit-software` to use
  the software renderer.
- The UI scale follows the desktop's scale factor. No custom DPI handling is
  added in phase 1.

## Window chrome

PandaLauncher uses a **frameless window** (`no-frame: true`) with a custom title
bar, so the shell matches the design:

- `WindowMoveArea` in the title bar lets the windowing system move the window
  on drag. A plain click still reaches the buttons.
- `resize-border-width: 6px` keeps edge resizing.
- Minimize, maximize and close call `Window::set_minimized`,
  `set_maximized`/`is_maximized` and `slint::quit_event_loop` from Rust.
- The platform draws no native shadow or rounded corners on a frameless
  window. That is a known trade for this look.
- WindowMoveArea needs winit or Qt support for window moves (Windows, macOS,
  X11, Wayland). On other platforms the bar does not move the window.

## Design tokens

All of the styling lives in two places:

- `crates/launcher-core/src/theme.rs` generates the M3 colour roles from the one
  seed colour (`SEED`, bamboo green). It works in OKLCH with CIE L* tones, and
  keeps chroma inside the sRGB gamut. The shell uses the neutral surface and
  outline roles, so the generated palette reads as near-black; the green seed
  only tints it slightly. `status-online` is a fixed token.
- `crates/pandalauncher/ui/tokens.slint` holds the `Tokens` global: 31 colour
  roles, the M3 type scale, the shape scale, spacing, motion durations and
  elevation steps.

`pandalauncher` copies the generated palette into `Tokens` at startup, and again
on every theme change. Every component reads `Tokens.*`; no widget hardcodes a
colour. Light and dark both come from the same seed.

Motion uses M3 durations (100-500 ms). The easing curves are the M3
`cubic-bezier(0.2, 0.0, 0.0, 1.0)` emphasized / standard curve; Slint has no
easing token type, so the curves are written at each animation site and listed
in `tokens.slint`.

## Tests and CI

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace
```

GitHub Actions runs those steps on `ubuntu-latest` and `windows-latest` for
every push to `main` and every pull request. The Linux job installs the Slint
system packages listed above with `apt-get`; the Windows job needs nothing
extra.

## Roadmap

1. **Phase 1 - shell (done).** Frameless window, custom title bar, icon rail,
   Home, Instances, instance detail and instance settings, theme tokens.
2. **Instance management (done).** Instances live in `instances/<uuid>`, with
   create, rename, duplicate, trash and purge.
3. **Version metadata and downloads (done).** Cached Mojang manifest, version
   json, rules, library and asset plans, and a checked, resumable downloader.
4. **Java runtime handling.** Detect installed runtimes, download a managed
   runtime, and pick one per instance.
5. **Microsoft login.** Device-code or web flow, token storage and refresh.
6. **Launching the game.** Build the command line, set memory and JVM
   arguments, start the process, and report the exit.
7. **Mod loaders.** Fabric, Quilt, Forge and NeoForge installation.
8. **Modpack import.** `.mrpack` files and CurseForge zips.
9. **Polish.** Installer, first-run flow, updates, accessibility pass.

## Licence

MIT. See [LICENSE](LICENSE).
