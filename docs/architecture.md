# Architecture

{{project-name}} is a two-crate Rust workspace:

```text
crates/core (app_core, no GPUI)            crates/app (lib `app` + thin main)
  domain     Note / NoteId / NotesDocument   actions    global action registry
  edit       Edit + inverse edits            app        root view, window, glue
  fsio       atomic writes + faults          assets     theme.json, icon.svg
  paths      per-user data dir               env        APP_THEME / APP_DRY_RUN hooks
  notes      NotesStore (JSON + rollback)    error_page fallback view
                                             notes      NotesModel (selection + mutations)
                                             settings   persisted JSON, unknown keys kept
                                             theme      light/dark palettes, AA contrast
{% if preset != "minimal" %}
  single_instance Unix socket hand-off       palette    command palette over the registry
                                             keybindings shortcut overrides in prefs.json
                                             history    undo/redo stacks of core Edit inverses
                                             i18n       English / Simplified Chinese text
                                             about      About metadata + opt-in update checks
                                             deep_link  app:// URL parsing
                                             instance   single-instance glue + inbox
{% endif %}
```

## Layering

`app_core` contains everything that does not need a window. `app` depends on it
by the explicit lib name `app_core`; `core` never depends on `app` or GPUI
(ADR 0002). App modules do not import each other; `app.rs` composes them.

## Data flow (notes)

1. `AppView::new` loads `settings.json` (falling back to defaults on error) and
   opens `NotesModel` on `notes.json`.
2. `NotesModel` wraps `NotesStore`. Every mutation builds an
   `app_core::edit::Edit` (`Insert`, `Remove`, `Update`), persists the document
   through `NotesStore::apply`, and keeps the inverse edit. If the atomic save
   fails, the inverse is applied to roll the in-memory document back.
3. `NotesStore` serializes the versioned document (`{"version":1,"notes":[...]}`)
   and writes it with `fsio::write_atomic_with`: temporary sibling file,
   `sync_all`, rename, then a best-effort directory sync. Faults
   (`FullDisk`, `Io(kind)`, `Slow(duration)`) are injectable for tests.
4. If loading fails (bad JSON, unreadable file), the view switches to
   `ErrorPage`; Retry reloads and restores the workspace on success.

## UI

- **Theme**: `assets/theme.json` holds light and dark palettes; `theme::apply`
  switches gpui-kit's `ThemeMode` and replaces its semantic colors. Contrast
  pairs are tested at WCAG AA (4.5:1). The preference (`system` default,
  `light`, `dark`) cycles System → Light → Dark on toggle and persists to
  `settings.json`; `System` resolves the window's OS appearance at start-up
  and re-resolves it through `Context::observe_window_appearance` when the OS
  appearance changes at runtime. Fixed preferences ignore OS changes.
- **Actions**: `actions::ACTIONS` is the single source of truth (`id`, `label`,
  `sentence`, `keys`, `icon`). `bindings` turns `keys` into `KeyBinding`s with
  `secondary-` resolved per OS, `menus` builds the application menu, and
  buttons read their label and tooltip from the same entries. Handlers live in
  `app.rs` for the concrete action types in the `notes` namespace.
{% if preset != "minimal" %}
  Standard adds `OpenPalette` (`secondary-shift-p`), `ClosePalette`
  (`escape`), `OpenKeybindings` (`secondary-,`), `Undo` (`secondary-z`),
  `Redo` (`secondary-shift-z`), `ToggleLanguage`, `OpenAbout` and
  `CheckUpdates` to the same registry; they feed the Edit/View/Help menus, the
  palette, the settings page, header buttons and the keymap. Actions without a
  shortcut (menu/button-only entries) simply carry `keys: &[]`.
- **Palette**: `palette.rs` wraps gpui-kit's `Command` component. `app.rs`
  builds `PaletteEntry` values from `ACTIONS` and passes confirm/cancel
  callbacks that close the overlay and restore focus. `Command` filters by
  label and keywords, handles Up/Down/Enter/Escape, dispatches the row's
  action and shows its active keybinding hint (including user overrides).
- **Keybindings**: `keybindings.rs` stores overrides in `prefs.json` under
  `keybindings` (action id → key strokes) via `fsio`, preserving unknown
  top-level keys, unknown action ids and unexpected values. `app.rs` lists
  the registry rows, captures the next keystroke through an app-level
  `intercept_keystrokes` handler (so the captured key does not also trigger
  an action), and calls `actions::apply_overrides` to append the new binding
  and `Unbind` the stale keys. The prompt captures `secondary-` for the
  platform's secondary modifier so saved bindings stay portable.
- **Undo/redo**: `NotesModel` returns the inverse `app_core::edit::Edit` from
  every mutation (`create`, `update`, `delete`) and exposes `apply_edit` for
  replaying raw edits. `history::History` keeps undo/redo stacks of those
  inverses: undo applies the popped inverse through `apply_edit` and pushes
  the returned inverse onto the redo stack (redo does the reverse). Any new
  edit clears redo; a failed apply leaves the stacks untouched. The header
  Undo/Redo buttons, the Edit menu, the palette and the shortcuts all dispatch
  the same registry actions, and `app.rs` reloads the inputs from the model
  after each step so the UI matches the persisted core document.
- **i18n**: `i18n.rs` defines `Language` (`en` default, `zh`), static UI text
  keys and localized action labels/sentences. `app.rs` stores the choice under
  `language` in `settings.json`, feeds `actions::menus_with` (localized menu
  titles and item labels), the palette labels, keybindings page labels and the
  About page, and resets input placeholders on switch. Unknown or missing
  values fall back to English.
- **About and update checks**: `about.rs` bundles the app name (`APP_ID`),
  version, license and optional build commit (`BUILD_COMMIT` at compile time,
  `dev` otherwise; the full preset's `crates/app/build.rs` injects the commit
  SHA from CI or git). The version row renders `version (commit)`; update
  checks compare the bare version. Update checks are off by default: the
  `update_checks` key
  is absent until the user enables the toggle on the About page, and
  `UpdateState::check` never calls its `UpdateFetcher` while disabled. The
  bundled `NoNetworkFetcher` stays offline; `AppView::with_update_fetcher`
  injects a fake fetcher in tests. `update-status` reports available,
  up-to-date, failed or disabled states.
{% endif %}
- **Settings**: stored as a JSON object; this version reads and writes
  `theme` (`system` / `light` / `dark`){% if preset != "minimal" %},
  `language` (`en` / `zh`) and `update_checks` (boolean){% endif %}. Whole
  objects are read and written back, so unknown keys from newer versions
  survive a save.
- **Assets**: `AppAssets` implements `AssetSource`, serves `theme.json` and
  `icon.svg` from memory, and delegates all other paths to gpui-kit's bundled
  icons. It is registered once in `app::run` via `.with_assets(...)`.
- **Window**: one window, opened with `gpui_kit::open_window`. The root view
  holds a `FocusHandle` and registers `.on_action(...)` handlers on its root
  element so bindings work while fields are focused or the window is idle.

## Persistence and paths

`app_core::paths::AppPaths::resolve(APP_ID)` picks the data directory:
`~/Library/Application Support/<id>` on macOS, `$XDG_DATA_HOME/<id>` or
`~/.local/share/<id>` on Linux, `%APPDATA%\<id>` on Windows. `APP_DATA_DIR`
overrides it for tests and portable runs. `notes.json` and `settings.json`
live there{% if preset != "minimal" %}, along with `prefs.json` (keybinding
overrides){% endif %}. `settings.json` holds the theme preference, the
interface language and the update-check preference, and preserves any keys it
does not recognise.{% if preset != "minimal" %}

## Single instance and `app://` URLs

Standard/full runs as a single instance per user, keyed by the socket path from
`AppPaths::instance_socket(APP_ID)`: `APP_INSTANCE_SOCKET` when set, otherwise
`$XDG_RUNTIME_DIR/<id>.sock` when that directory exists, falling back to
`<data_dir>/instance.sock`. `app::run` asks `app_core::single_instance` at
start-up:

1. The first launch binds the Unix-domain socket and becomes the primary. It
   starts `InstanceServer::start` on a background thread; the thread polls the
   non-blocking listener and pushes each forwarded argument list into the
   `app::instance::Inbox`. Dropping the `ServerHandle` (held by the delivery
   task) stops the thread and removes the socket file.
2. A later launch fails to bind, connects to the primary, sends one
   newline-terminated JSON request (`{"args":[...]}`), waits for the
   `{"ok":true}` acknowledgement and exits with code 0 before opening a window.
   A stale socket left by a crashed primary (refused connect) is removed and
   the bind is retried; concurrent launches elect exactly one primary and
   forward the rest.
3. The primary parses `app://` URLs in its own arguments and in forwarded
   argument lists with `app::deep_link`. `app::app::spawn_link_delivery` runs a
   foreground task that awaits the inbox and applies links to the open window,
   activating it and redrawing. Supported routes are `app://note/<id>` (select
   the note; a missing id shows a status message) and
   `app://new?title=<text>&body=<text>` (create and select a note, recorded in
   the undo history; `+` and `%XX` are decoded, missing values default empty).
   Other `app://` URLs show an "Unsupported link" status message; arguments
   that are not `app://` URLs are ignored.

The socket and URL handling are Unix-only. Windows is experimental and does not
implement hand-off: `SingleInstance::acquire` reports
`InstanceError::UnsupportedPlatform`, and the app starts normally as a primary
without a listener (start-up `app://` arguments are still applied). Registering
`app://` with the operating system is out of scope; the app only reads its
command line.
{% endif %}

## Agent hooks, previews and perf

`app::env::Hooks` reads two environment variables once at start-up and keeps
them independent of the other app modules (ADR 0003):

- `APP_THEME` (`light`, `dark`, `system`) overrides the theme preference used
  for the first frame; `settings.json` is not rewritten. Unknown values fall
  back to the stored preference.
- `APP_DRY_RUN` (`1`, `true`, `yes`, `on`) runs without writing files. The view
  is built with `NotesStore::with_dry_run`, `Settings::with_dry_run` and
  (standard/full) `Keybindings::with_dry_run`; mutating actions still update the
  window in memory and log `[dry-run] <Action>` to stderr. Stdout stays reserved
  for `gpui_kit::driver` replies.

`APP_DATA_DIR` (core `paths`) and `APP_INSTANCE_SOCKET` (standard/full)
override the data directory and single-instance socket.

The app crate has an opt-in `driver` cargo feature
(`driver = ["gpui-kit/driver"]`), off by default and only started in debug
builds when `GPUI_KIT_DRIVER` is set. `tools/shot.sh` (`mise run shot`) builds
with that feature, launches the real app with a seeded temporary data directory
and a fixed window size, feeds `windows`, `frame 8`, `screenshot` and `quit`
over stdin, and writes `target/shots/<name>.png` (`main`; standard/full also
`palette` and `settings`). `tools/perf.sh` (`mise run perf`) reuses the same
harness to write median/min/max for `startup_ms`, `key_ms`, `click_ms` and
`screenshot_ms` to `target/perf/baseline.txt`. Both scripts share
`tools/driver-common.sh`, print a skip reason and exit 0 when `CI` is set or no
desktop session is available, and never run in CI. Previews use the host
renderer and are not baselines; `mise run screens` remains the approval path.

## Testing layout

- `crates/core/tests/it.rs`: lifecycle, undo/redo with inverse edits, `fsio`
  fault injection (`FullDisk`, `Io` on sync, `Slow`), path resolution.{% if preset != "minimal" %}
  `tests/single_instance.rs` covers the socket protocol: second-launch
  forwarding and acknowledgement, stale-socket reclamation, concurrent
  launches, malformed requests and bind errors (each test uses a short
  `/tmp` path so it fits `SUN_LEN`).{% endif %}
- `crates/app/tests/it.rs`: GPUI `TestPlatform` tests — registry labels,
  create/edit/delete with persistence, reload, corrupt-file error page and
  retry (including the dry-run retry path), theme preference cycle and runtime
  system-appearance following, action dispatch, bindings, and a
  `VisualTestContext` flow.{% if preset == "full" %} A `full` module in the
  same file checks the injected `BUILD_COMMIT`, the `version (commit)` display
  and that the release configuration files exist.{% endif %}
- `crates/app/tests/screens.rs`: a separate test binary for offscreen
  screenshots. It opens the real window via `gpui_kit::open_window` with
  `app::window_options()` (focus/show off) in `HeadlessAppContext` +
  `current_headless_renderer()` (Mesa lavapipe inside `tools/screens/`),
  settles 8 frames, captures light and dark, asserts the expected size and more
  than two distinct colors, and writes `target/screens/<screen>.png` /
  `<screen>-dark.png`. Seeded `notes.json` and `settings.json` drive the
  content and theme; assets come from `AppAssets`. On macOS it prints a skip
  reason and passes; with `CI` set and no renderer it fails instead of
  skipping. `minimal` captures the notes window only as a smoke check;
  standard/full also open the palette (`AppView::open_palette`) and the
  keybindings settings page (`AppView::open_keybindings`).
- Unit tests in each module cover its pure pieces (contrast, hex parsing,
  settings key preservation and generic `set`, registry uniqueness, asset
  lookup, model inverses and rollback{% if preset != "minimal" %},
  keybinding override persistence, captured-keystroke mapping, history stacks,
  i18n completeness and update-check state{% endif %}).
{% if preset != "minimal" %}
- `crates/app/tests/screens/approved.rs` compares each standard/full capture
  with its approved PNG when `CI` is set: `PIXEL_TOLERANCE = 24`,
  `CHANGED_SHARE = 0.002` (failure and red `<name>.diff.png`),
  `UPDATE_SHARE = 0.0003` (`GPUI_STACK_SHOTS=update` rewrites the baseline
  above it), missing or resized baselines failing in check mode. Without `CI`
  it is a no-op (renders are saved only). Its unit tests cover the pure
  thresholds, diff image and file outcomes on any OS.
- `crates/app/tests/standard.rs` (included from `tests/it.rs`) covers the
  palette (shortcut open, registry rows and key hints, filtering, Enter and
  click execution, close action and Escape), the keybindings page (rebind,
  capture cancel, reset, unknown-key preservation, runtime shortcut
  replacement, persisted override after a fresh app context, palette hint
  update), undo/redo (shortcut, buttons and action dispatch restore the exact
  core `Edit` document states for update/create/delete and clear redo on new
  edits), language switching (default English, localized notes/kb/palette/About
  UI, persisted across restart, unknown keys kept), the About page and update
  checks (metadata, default off where the fetcher is never called, opt-in
  persistence with an injected fake fetcher), `app://` link handling (select,
  create, missing note and unknown-route status, ignored non-URL args),
  start-up and forwarded links reaching a running window through the socket,
  the inbox wake-up, `claim` primary/forward/degraded paths and the WCAG AA
  contrast ratios of both palettes.
- Module unit tests cover `history` (undo/redo round trips, redo clearing,
  failed applies), `i18n` (language parsing, every key and action translated in
  both languages, template substitution), `about` (default-off state,
  disabled checks never fetch, available/current/failed results, version
  comparison and crate metadata), `deep_link` (routes, percent-decoding,
  unknown URLs) and `instance` (inbox ordering across senders).
- Standard/full gates: `mise run check` adds `cargo machete`,
  `cargo deny check` (`deny.toml`), `gitleaks dir` (`.gitleaks.toml`) and
  `lefthook validate`; `mise.toml`'s `[env]` sets `RUSTC_WRAPPER = "sccache"`
  for `mise run` / `mise exec` (local and CI) while the release workflow,
  which does not run through mise, builds without the wrapper. `lefthook.yml`
  wires pre-commit (fmt + gitleaks), commit-msg (`tools/check-commit-msg.sh`)
  and pre-push (`cargo nextest run --profile prepush`, whose `default-filter`
  skips the `screens` binary). CI's lint job runs the same standard gates.
{% endif %}
- Environment hooks and upgrades: `crates/app/tests/it.rs` covers `APP_THEME`
  (start-up theme override without rewriting `settings.json`) and `APP_DRY_RUN`
  (in-memory mutations, files left byte-identical, `[dry-run]` action log);
  `tests/standard.rs` covers dry-run for language, update-check and keybinding
  actions. Unit tests in `env`, `settings`, `keybindings` and core `notes`
  cover resolution and write skipping. A test parses `.github/renovate.json`
  and asserts the weekly gpui-kit schedule, exact-pin strategy, release-notes
  template and checklist.

## Screenshots

`mise run screens` runs `tools/screens.sh`: it builds
`tools/screens/Dockerfile` (Ubuntu 24.04, GPUI build deps, `mesa-vulkan-drivers`,
`fonts-dejavu-core`, `fonts-noto-cjk`; no Xvfb), mounts the project into a
native-architecture container, sets `CI=1`, runs the `screens` target with
nextest, and chowns `target/screens/` and the build cache back before exiting.
CI's `screens-linux` job calls the same script. `minimal` only smoke-renders.
standard/full render `notes`, `palette` and `settings` (light and dark) and,
only when `CI` is set, compare against the approved PNGs under
`crates/app/tests/screens/linux/` (committed as plain files, no Git LFS).
Changed pixels above `CHANGED_SHARE` fail and write
`target/screens/<name>.diff.png`; `mise run screens -- update` rewrites
changed baselines above `UPDATE_SHARE` and keeps the diff for review. Every
changed PNG is reviewed by hand before committing. Developers without Docker
run the manual `.github/workflows/screens-update.yml` workflow, download the
`approved-screens` artifact and copy it over the baseline directory. Without
`CI`, a run never compares or rewrites baselines. Because a plain Linux runner
is not the renderer that approved the baselines, the generated `test-linux`
job and the template self-check exclude the `screens` binary
(`-E 'not binary(screens)'`); the screens-linux job and `mise run screens`
compare on the container image. The test deliberately ignores
`CARGO_TARGET_DIR` for its output: the container points that at
`target/linux-<arch>` for build artifacts, while screenshots always go to
`<repo>/target/screens/`.

{% if preset == "full" %}
## Release pipeline

- **Build commit**: `crates/app/build.rs` resolves `BUILD_COMMIT` in order:
  `BUILD_COMMIT`, `GITHUB_SHA`, SHA-like `GITHUB_REF`, `git rev-parse
  --short=7 HEAD` (only when the project root is the git checkout), then
  `dev`. Full SHAs are shortened to seven characters. It emits
  `cargo:rerun-if-env-changed` for the three variables and
  `cargo:rerun-if-changed` for the git `HEAD`/`packed-refs` when present, and
  never fails on a source tree without `.git`.
- **release-please**: `release-please-config.json` uses the `simple` strategy
  (the workspace version lives in `[workspace.package]`) with `extra-files`
  TOML updates for `Cargo.toml` and the two workspace entries in `Cargo.lock`,
  plus `version.txt` and `CHANGELOG.md`. It creates a draft release + tag
  (`draft`, `force-tag-creation`, tag `vX.Y.Z`) and
  `.github/workflows/release-please.yml` dispatches `release.yml` and
  `macos-app.yml` with `gh workflow run`, because `GITHUB_TOKEN`-created
  tags/releases do not trigger other workflows (`workflow_dispatch` is
  exempt).
- **cargo-dist**: `dist-workspace.toml` targets `x86_64-unknown-linux-gnu`
  and `aarch64-unknown-linux-gnu` (native `ubuntu-24.04`/`ubuntu-24.04-arm`
  runners with apt build deps), with `cargo-auditable`, `cargo-cyclonedx`,
  `github-attestations`, `checksum = "sha256"`, `dispatch-releases = true`,
  `create-release = false` (uploads into the release-please draft and
  undrafts it) and `pr-run-mode = "skip"` (no `pull_request` trigger: releases
  come from release-please or `workflow_dispatch`). Actions are pinned through
  `github-action-commits`. `rust-toolchain-version` mirrors `mise.toml`'s
  `rust` pin because the release workflow builds with rustup, not mise;
  templates-check asserts the two stay equal. `.github/workflows/release.yml`
  is generated by `dist generate` and checked by `mise run check`
  (`dist generate --check`). Windows is not a target.
- **macOS `.app`**: `.github/workflows/macos-app.yml` runs on `macos-15`,
  builds the release binary and calls `tools/bundle/macos-release.sh`, which
  writes `<binary>.app` (`Info.plist` with the version from `--version` or
  `[workspace.package]`, the binary under `Contents/MacOS`, `APP_ID` as bundle
  id) and zips it with a `.sha256`. It is a separate workflow because
  cargo-dist cannot package macOS `.app` bundles; it attests the zip and
  uploads it to the same release.
- The `full` module in `crates/app/tests/it.rs` checks the injected
  `BUILD_COMMIT`, the `version (commit)` display, and that the release
  configuration files exist.
{% endif %}

## Optional CLI

`crates/cli` is not generated. If you add one, depend on
`{{project-name}}-core` so it shares the domain model and `fsio` with the app.
