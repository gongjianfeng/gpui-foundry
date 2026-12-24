# Setup

This guide gets a generated project running locally. The template pins every
tool through [mise](https://mise.jdx.dev); you do not need a separate rustup
setup.

## 1. Install mise

```sh
curl https://mise.run | sh
# make sure ~/.local/bin is on PATH, then:
mise --version
```

## 2. Platform prerequisites

- **macOS 15+**: Xcode Command Line Tools (`xcode-select --install`).
- **Linux (Ubuntu 24.04)**:

  ```sh
  sudo apt-get update
  sudo apt-get install -y --no-install-recommends \
    build-essential cmake pkg-config clang \
    libfontconfig-dev libxkbcommon-x11-dev libxcb1-dev libx11-xcb-dev \
    libwayland-dev libvulkan-dev libvulkan1 vulkan-validationlayers \
    libssl-dev libzstd-dev libasound2-dev libwebkit2gtk-4.1-dev
  ```

  A display server is only needed to open the real window. `mise run check`
  and the GPUI `TestPlatform` tests run without one.
- **Windows**: experimental; not covered by CI.

## 3. Install tools and run the app

```sh
mise install      # rust 1.100.1, cargo-nextest, typos, taplo
mise trust        # once, if mise asks you to trust this project config
mise run app      # build and open the window
```

The first build compiles gpui-kit and its dependencies and takes a few
minutes; later builds are incremental.

## 4. Run the gates

```sh
mise run quick    # fmt --check, clippy -D warnings, nextest
mise run check    # quick + taplo fmt --check, typos, cargo build --locked
```

CI runs the same commands through `jdx/mise-action`; passing `mise run check`
locally is the same gate as a pull request.

## 5. Where your data lives

- macOS: `~/Library/Application Support/{{project-name}}/`
- Linux: `$XDG_DATA_HOME/{{project-name}}/` or
  `~/.local/share/{{project-name}}/`
- Windows: `%APPDATA%\{{project-name}}\`

Files: `notes.json` (the notes document) and `settings.json` (theme
preference plus any unknown keys, preserved on save). Override the directory
with `APP_DATA_DIR`:

```sh
APP_DATA_DIR=/tmp/notes-demo mise run app
```

## 6. Generating a project (if you are not already in one)

```sh
cargo install cargo-generate --locked        # >= 0.23.14
cargo generate --git <template-repo-url> -n my-app -d preset=minimal
```

`preset` accepts `minimal` (default), `standard` and `full`. Preset-specific
files that are not shipped are pruned at generation time. After generating,
you can rename the project at any time with `./tools/rename.sh <new-name>`.

## Troubleshooting

- **`mise` refuses to run the config**: run `mise trust` in the project root.
- **Linux build fails finding system libraries**: install the apt packages
  above; gpui-kit links against fontconfig, xkbcommon, X11/xcb and Wayland.
- **`notes.json` is corrupted**: the app shows an error page with a Retry
  button; fix or delete the file, then click Retry.
- **Slow first build**: dependencies are built without debug info and `png` /
  `fdeflate` at `opt-level = 3` (see root `Cargo.toml` profiles).
