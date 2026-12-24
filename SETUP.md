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
    libssl-dev libzstd-dev libasound2-dev libwebkit2gtk-4.1-dev \
    mesa-vulkan-drivers fonts-dejavu-core fonts-noto-cjk
  ```

  A display server is only needed to open the real window. `mise run check`
  and the GPUI `TestPlatform` tests run without one. `mesa-vulkan-drivers`
  (lavapipe) and the fonts are what the offscreen `screens` target uses when
  `CI` is set; Xvfb is not needed.
- **Windows**: experimental; not covered by CI.

## 3. Install tools and run the app

```sh
mise install      # rust 1.100.1, cargo-nextest, typos, taplo
{% if preset != "minimal" %}
mise install      # also installs cargo-deny, cargo-machete, gitleaks, lefthook and sccache
mise exec -- lefthook install   # optional: pre-commit / commit-msg / pre-push hooks
{% endif %}
mise trust        # once, if mise asks you to trust this project config
mise run app      # build and open the window
```

The first build compiles gpui-kit and its dependencies and takes a few
minutes; later builds are incremental.

## 4. Run the gates

```sh
mise run quick    # fmt --check, clippy -D warnings, nextest
mise run check    # quick + taplo fmt --check, typos, cargo build --locked{% if preset != "minimal" %},
                  # plus cargo machete, cargo deny check, gitleaks and lefthook validate{% endif %}
```

CI runs the same commands through `jdx/mise-action`; passing `mise run check`
locally is the same gate as a pull request.
{% if preset != "minimal" %}
The standard toolchain adds `deny.toml` (cargo-deny: permissive licenses,
yanked crates and non-crates.io sources denied), `.gitleaks.toml` (default
secret rules, skipping `target/` and `.git/`), `lefthook.yml` and
`.cargo/config.toml` (local `sccache`; `mise install` provides the binary).
The commit-msg hook runs `tools/check-commit-msg.sh`, which accepts
Conventional Commits subjects such as `feat(palette): add command palette`.
{% endif %}

## 5. Screenshots

```sh
mise run screens            # render in the Linux container (needs Docker)
mise run screens -- update  # approve changed baselines (standard/full)
```

`mise run screens` builds `tools/screens/Dockerfile` (Ubuntu 24.04 + Mesa
lavapipe + pinned fonts, no Xvfb), mounts the project into a **native
architecture** container (never `--platform` emulation), sets `CI=1`, and runs
the `screens` test target with nextest. The test renders the notes window in
light and dark after 8 settle frames and writes `target/screens/notes.png` and
`target/screens/notes-dark.png`. `minimal` only smoke-renders (non-blank
assertion); standard/full compare against approved baselines and `-- update`
rewrites them for hand review before you commit.

- **macOS**: `cargo nextest run --workspace` includes the `screens` target,
  which prints a skip reason and passes (GPUI's Mac platform can only be created
  on the main thread). Use `mise run screens` for real renders; it needs Docker
  (OrbStack or Docker Desktop).
- **Linux**: without the `CI` environment variable a missing renderer prints a
  skip reason; with `CI` set it fails loudly instead of skipping. Install
  `mesa-vulkan-drivers` or use the container.
- **Failure artifacts**: CI's `screens-linux` job runs `./tools/screens.sh` and
  uploads `target/screens/` when it fails. Locally, look in `target/screens/`;
  outputs are owned by your user again after the container exits.
- `target/screens/` is generated output and is not committed. Approved
  baselines (standard/full) live under `crates/app/tests/screens/linux/` and are
  reviewed one by one before committing. Local `mise run screens` without
  `CI=1` never rewrites them.

## 6. Where your data lives

- macOS: `~/Library/Application Support/{{project-name}}/`
- Linux: `$XDG_DATA_HOME/{{project-name}}/` or
  `~/.local/share/{{project-name}}/`
- Windows: `%APPDATA%\{{project-name}}\`

Files: `notes.json` (the notes document) and `settings.json` (theme
preference, the interface language and update-check preference, plus any
unknown keys, preserved on save){% if preset != "minimal" %} and `prefs.json`
(keybinding overrides under `keybindings`, also preserving unknown
keys){% endif %}. Override the directory with `APP_DATA_DIR`:

```sh
APP_DATA_DIR=/tmp/notes-demo mise run app
```
{% if preset != "minimal" %}
Standard/full also keep a single-instance Unix socket at
`$XDG_RUNTIME_DIR/{{project-name}}.sock` when `XDG_RUNTIME_DIR` is set, or at
`<data_dir>/instance.sock` otherwise; `APP_INSTANCE_SOCKET` overrides the full
path. The socket is Unix-only (Windows is experimental and does not implement
hand-off). See [README.md](README.md) for the `app://` URL routes.
{% endif %}

## 7. Generating a project (if you are not already in one)

```sh
cargo install cargo-generate --locked        # >= 0.23.14
cargo generate --git <template-repo-url> -n my-app -d preset=minimal
```

`preset` accepts `minimal` (default), `standard` and `full`. Preset-specific
files that are not shipped are pruned at generation time. After generating,
you can rename the project at any time with `./tools/rename.sh <new-name>`.
`standard`/`full` add the command palette, the keybindings settings page,
undo/redo, i18n (English / Simplified Chinese), the About page with opt-in
update checks (off by default){% if preset != "minimal" %}, single-instance
hand-off and the `app://` URL scheme (`app://note/<id>`,
`app://new?title=..&body=..`){% endif %}, plus the standard toolchain
described above; `minimal` omits those files, tools and tasks.

## Troubleshooting

- **`mise` refuses to run the config**: run `mise trust` in the project root.
- **Linux build fails finding system libraries**: install the apt packages
  above; gpui-kit links against fontconfig, xkbcommon, X11/xcb and Wayland.
- **`notes.json` is corrupted**: the app shows an error page with a Retry
  button; fix or delete the file, then click Retry.
- **`screens` skipped with "no headless GPU renderer"**: the `CI` variable is
  unset and Mesa lavapipe is missing. Install `mesa-vulkan-drivers` or run
  `mise run screens`, which uses its own container.
- **`CI` is set but no headless GPU renderer**: the test refuses to skip
  silently. Install `mesa-vulkan-drivers` (and the fonts) on the runner, or run
  the container script. To reproduce this guard on any machine:
  `CI=1 SCREENS_SIMULATE_NO_RENDERER=1 cargo nextest run -p <app> --test screens`.
- **`mise run screens` says Docker is required**: install OrbStack or Docker
  Desktop. The script runs a native-architecture container and never uses
  `--platform` emulation.
- **Slow first build**: dependencies are built without debug info and `png` /
  `fdeflate` at `opt-level = 3` (see root `Cargo.toml` profiles).
