//! Per-user application data paths.
//!
//! The data directory follows platform conventions: Application Support on
//! macOS, `XDG_DATA_HOME` on Linux, and Roaming `AppData` on Windows. Tests
//! and portable runs can override it with the `APP_DATA_DIR` environment
//! variable.

use std::{env, ffi::OsString, path::{Path, PathBuf}};

/// Resolved locations for the application's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    data_dir: PathBuf,
}

impl AppPaths {
    /// Builds paths rooted at an explicit data directory.
    #[must_use]
    pub fn from_root(root: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: root.into(),
        }
    }

    /// Resolves the default data directory for `app_id`, honouring
    /// `APP_DATA_DIR` from the process environment.
    #[must_use]
    pub fn resolve(app_id: &str) -> Self {
        Self::resolve_with(app_id, |key| env::var_os(key))
    }

    /// Resolves the default data directory using a caller-supplied environment
    /// lookup, which keeps tests independent of process globals.
    #[must_use]
    pub fn resolve_with(
        app_id: &str,
        lookup: impl Fn(&str) -> Option<OsString>,
    ) -> Self {
        if let Some(override_dir) = lookup("APP_DATA_DIR").filter(|value| !value.is_empty()) {
            return Self::from_root(PathBuf::from(override_dir));
        }
        Self::from_root(default_data_dir(app_id, &lookup))
    }

    /// Returns the resolved data directory.
    #[must_use]
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Returns the path of the notes JSON file.
    #[must_use]
    pub fn notes_file(&self) -> PathBuf {
        self.data_dir.join("notes.json")
    }

    /// Returns the path of the settings JSON file.
    #[must_use]
    pub fn settings_file(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

{% if preset != "minimal" %}
    /// Returns the path of the user preferences file (`prefs.json`), which
    /// holds keyboard shortcut overrides in the standard/full presets.
    #[must_use]
    pub fn prefs_file(&self) -> PathBuf {
        self.data_dir.join("prefs.json")
    }
{% endif %}
}

fn default_data_dir(app_id: &str, lookup: &impl Fn(&str) -> Option<OsString>) -> PathBuf {
    let home = || lookup("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        home().map_or_else(
            || PathBuf::from(".local/share").join(app_id),
            |home| home.join("Library/Application Support").join(app_id),
        )
    } else if cfg!(target_os = "windows") {
        lookup("APPDATA")
            .map(PathBuf::from)
            .or_else(|| home().map(|home| home.join("AppData/Roaming")))
            .map_or_else(
                || PathBuf::from(app_id),
                |base| base.join(app_id),
            )
    } else {
        lookup("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| home().map(|home| home.join(".local/share")))
            .map_or_else(
                || PathBuf::from(".local/share").join(app_id),
                |base| base.join(app_id),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let owned: Vec<(String, OsString)> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), OsString::from(value)))
            .collect();
        move |key| {
            owned
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
        }
    }

    #[test]
    fn from_root_derives_file_names() {
        let paths = AppPaths::from_root("/data/demo");
        assert_eq!(paths.data_dir(), Path::new("/data/demo"));
        assert_eq!(paths.notes_file(), PathBuf::from("/data/demo/notes.json"));
        assert_eq!(
            paths.settings_file(),
            PathBuf::from("/data/demo/settings.json")
        );
    }

{% if preset != "minimal" %}
    #[test]
    fn prefs_file_lives_next_to_settings() {
        let paths = AppPaths::from_root("/data/demo");
        assert_eq!(paths.prefs_file(), PathBuf::from("/data/demo/prefs.json"));
    }
{% endif %}

    #[test]
    fn app_data_dir_override_wins() {
        let paths = AppPaths::resolve_with("demo", env(&[("APP_DATA_DIR", "/custom/dir"), ("HOME", "/home/me")]));
        assert_eq!(paths.data_dir(), Path::new("/custom/dir"));
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn macos_uses_application_support() {
        let paths = AppPaths::resolve_with("demo", env(&[("HOME", "/Users/me")]));
        assert_eq!(
            paths.data_dir(),
            Path::new("/Users/me/Library/Application Support/demo")
        );
    }

    #[test]
    #[cfg(all(unix, not(target_os = "macos")))]
    fn linux_prefers_xdg_data_home_then_home() {
        let xdg = AppPaths::resolve_with("demo", env(&[("XDG_DATA_HOME", "/xdg")]));
        assert_eq!(xdg.data_dir(), Path::new("/xdg/demo"));
        let home = AppPaths::resolve_with("demo", env(&[("HOME", "/home/me")]));
        assert_eq!(home.data_dir(), Path::new("/home/me/.local/share/demo"));
    }
}
