# {{project-name}}

A small desktop notes app built with [gpui-kit](https://gpui-kit.com) 1.1.0 and
stable Rust 1.100.1. It is generated from the gpui-foundry template
(`cargo generate --git <template-repo> -n my-app -d preset=minimal`).

Minimal is a runnable skeleton, not a demo gallery: one window, light/dark
theme, a global action registry, persisted settings, an error page, and a
notes-like business layer (local JSON list with create/edit/delete) built on
the headless `core` crate's reversible edits and atomic file I/O.

> **Windows is experimental.** gpui-kit builds on Windows, but this template's
> Windows path is not covered by CI yet. macOS 15+ (Xcode CLT) and Linux are
> the supported platforms.

## Quick start

```sh
mise install        # installs rust 1.100.1, cargo-nextest, typos and taplo
mise run app        # builds and opens the window
```

On Linux, install the build dependencies first (Ubuntu 24.04):

```sh
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  build-essential cmake pkg-config clang \
  libfontconfig-dev libxkbcommon-x11-dev libxcb1-dev libx11-xcb-dev \
  libwayland-dev libvulkan-dev libvulkan1 vulkan-validationlayers \
  libssl-dev libzstd-dev libasound2-dev libwebkit2gtk-4.1-dev \
  mesa-vulkan-drivers fonts-dejavu-core fonts-noto-cjk
```

`mesa-vulkan-drivers` provides the lavapipe software renderer and the fonts
keep offscreen screenshots stable; no display server or Xvfb is needed.

See [SETUP.md](SETUP.md) for details, and [CONTRIBUTING.md](CONTRIBUTING.md)
before sending changes.

## Commands

| Command | What it does |
| --- | --- |
| `mise run app` | Run the desktop application. |
| `mise run quick` | Fast gate: `cargo fmt --check`, clippy `-D warnings`, nextest. |
| `mise run check` | Full gate, identical to CI: fmt, taplo, typos, clippy, nextest, build. |
| `mise run screens` | Render notes light/dark PNG files offscreen in a Linux container (needs Docker, native arch). |
| `APP_DATA_DIR=/tmp/notes mise run app` | Run against a disposable data directory. |

Notes and settings live in the per-user data directory
(`~/Library/Application Support/{{project-name}}` on macOS,
`$XDG_DATA_HOME/{{project-name}}` on Linux). Set `APP_DATA_DIR` to override it.

## Project layout

```text
crates/
  core/   # no GPUI: domain model, reversible Edit, atomic fsio, paths, notes JSON store
  app/    # gpui-kit window: lib + thin main; actions, app, theme, settings, notes, error_page, assets
docs/     # ADRs, architecture, GPUI lessons, upgrade guide
tools/    # rename.sh; screens.sh + screens/Dockerfile (Linux screenshot container)
```

Every crate has one integration test binary (`tests/it.rs`, `autotests = false`);
the app adds a second binary, `tests/screens.rs`, for offscreen screenshots. The
app's `it` tests run on GPUI's `TestPlatform` (no display server or GPU) and
cover window interactions, persistence and the error page.

The `screens` target renders the notes window in light and dark through
`HeadlessAppContext` + `current_headless_renderer()` (Mesa lavapipe in the
container), asserts the image is not blank, and writes `target/screens/notes.png`
and `target/screens/notes-dark.png`. On macOS it prints a skip reason and
passes; `mise run screens` runs it in the Linux container, the same script and
image as CI's `screens-linux` job. `minimal` is a smoke check; standard/full
add approved-baseline comparison, approved by hand with
`mise run screens -- update`.

## Rename

`cargo generate` already renders the project name. To rename the generated
project later:

```sh
./tools/rename.sh my-new-name
```

## Agent support

This project ships [AGENTS.md](AGENTS.md) with house rules, commands and
architecture notes; [CLAUDE.md](CLAUDE.md) simply points to it. Install the
official gpui-kit agent skill for up-to-date GPUI/gpui-kit guidance instead of
copying docs by hand:

```sh
npx skills add longbridge/gpui-kit
```

## Optional CLI

`crates/cli` is intentionally not generated in any preset. If you later want a
CLI that shares `core`, run `cargo new crates/cli`, depend on
`{{project-name}}-core`, and add it to the workspace members. See
[AGENTS.md](AGENTS.md).

## License

MIT OR Apache-2.0.
