# Architecture

{{project-name}} is a two-crate Rust workspace:

```text
crates/core (app_core, no GPUI)            crates/app (lib `app` + thin main)
  domain     Note / NoteId / NotesDocument   actions    global action registry
  edit       Edit + inverse edits            app        root view, window, glue
  fsio       atomic writes + faults          assets     theme.json, icon.svg
  paths      per-user data dir               error_page fallback view
  notes      NotesStore (JSON + rollback)    notes      NotesModel (selection + mutations)
                                             settings   persisted JSON, unknown keys kept
                                             theme      light/dark palettes, AA contrast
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
  pairs are tested at WCAG AA (4.5:1).
- **Actions**: `actions::ACTIONS` is the single source of truth (`id`, `label`,
  `sentence`, `keys`, `icon`). `bindings` turns `keys` into `KeyBinding`s with
  `secondary-` resolved per OS, `menus` builds the application menu, and
  buttons read their label and tooltip from the same entries. Handlers live in
  `app.rs` for the concrete action types in the `notes` namespace.
- **Settings**: stored as a JSON object; this version reads `theme`
  (`system` / `light` / `dark`) and writes only that key, so unknown keys from
  newer versions survive a save.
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
live there.

## Testing layout

- `crates/core/tests/it.rs`: lifecycle, undo/redo with inverse edits, `fsio`
  fault injection (`FullDisk`, `Io` on sync, `Slow`), path resolution.
- `crates/app/tests/it.rs`: GPUI `TestPlatform` tests — registry labels,
  create/edit/delete with persistence, reload, corrupt-file error page and
  retry, theme toggle + settings, action dispatch, bindings, and a
  `VisualTestContext` flow.
- `crates/app/tests/screens.rs`: a separate test binary for offscreen
  screenshots. It opens the real notes window via `gpui_kit::open_window` with
  `app::window_options()` (focus/show off) in `HeadlessAppContext` +
  `current_headless_renderer()` (Mesa lavapipe inside `tools/screens/`),
  settles 8 frames, captures light and dark, asserts more than two distinct
  colors, and writes `target/screens/<screen>.png` / `<screen>-dark.png`.
  Seeded `notes.json` and `settings.json` drive the content and theme; assets
  come from `AppAssets`. On macOS it prints a skip reason and passes; with `CI`
  set and no renderer it fails instead of skipping.
- Unit tests in each module cover its pure pieces (contrast, hex parsing,
  settings key preservation, registry uniqueness, asset lookup, model
  rollback).

## Screenshots

`mise run screens` runs `tools/screens.sh`: it builds
`tools/screens/Dockerfile` (Ubuntu 24.04, GPUI build deps, `mesa-vulkan-drivers`,
`fonts-dejavu-core`, `fonts-noto-cjk`; no Xvfb), mounts the project into a
native-architecture container, sets `CI=1`, runs the `screens` target with
nextest, and chowns `target/screens/` and the build cache back before exiting.
CI's `screens-linux` job calls the same script. `minimal` only smoke-renders;
standard/full compare against approved baselines under
`crates/app/tests/screens/linux/`, approved by hand after
`mise run screens -- update`. The test deliberately ignores
`CARGO_TARGET_DIR` for its output: the container points that at
`target/linux-<arch>` for build artifacts, while screenshots always go to
`<repo>/target/screens/`.

## Optional CLI

`crates/cli` is not generated. If you add one, depend on
`{{project-name}}-core` so it shares the domain model and `fsio` with the app.
