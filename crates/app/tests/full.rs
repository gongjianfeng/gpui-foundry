//! Full-preset checks: build commit injection and release configuration.
//!
//! `build.rs` injects `BUILD_COMMIT` at compile time (explicit override, CI
//! SHA, local git SHA or `dev`); the About page renders `<version> (<commit>)`.
//! Set `EXPECT_BUILD_COMMIT` when building to assert an exact value, for
//! example:
//!
//! ```sh
//! GITHUB_SHA=abc1234 EXPECT_BUILD_COMMIT=abc1234 cargo nextest run --workspace
//! ```

#![allow(clippy::unwrap_used)]

use std::path::Path;

use app::about::AboutInfo;

#[test]
fn version_display_includes_the_injected_build_commit() {
    let info = AboutInfo::bundled();
    assert_eq!(info.commit, env!("BUILD_COMMIT"));
    assert!(
        info.commit == "dev" || info.commit.len() == 7,
        "expected a short 7-character SHA or `dev`, got {:?}",
        info.commit
    );
    assert_eq!(
        info.version_with_commit(),
        format!("{} ({})", info.version, info.commit)
    );
    if let Ok(expected) = std::env::var("EXPECT_BUILD_COMMIT") {
        assert_eq!(info.commit, expected);
    }
}

#[test]
fn release_configuration_files_are_generated() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    for path in [
        "dist-workspace.toml",
        "release-please-config.json",
        ".release-please-manifest.json",
        ".github/workflows/release.yml",
        ".github/workflows/release-please.yml",
        ".github/workflows/macos-app.yml",
        "tools/bundle/macos-release.sh",
        "version.txt",
    ] {
        assert!(root.join(path).is_file(), "missing {path}");
    }
}
