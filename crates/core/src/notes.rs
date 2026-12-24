//! Notes persistence: a JSON document stored through [`fsio`].
//!
//! [`NotesStore`] loads `notes.json`, saves it atomically, and applies
//! [`Edit`] operations with rollback: if the disk write fails, the in-memory
//! document is restored with the edit's inverse so memory and disk never drift.

use std::{error::Error, fmt, path::{Path, PathBuf}};

use crate::{
    domain::NotesDocument,
    edit::{Edit, EditError},
    fsio::{self, Faults, FsioError},
};

/// Error from loading, saving or editing the notes document.
#[derive(Debug)]
pub enum StoreError {
    /// The underlying file operation failed.
    Io(FsioError),
    /// The file did not contain a valid notes document.
    Json(serde_json::Error),
    /// The edit could not be applied to the document.
    Edit(EditError),
}

impl fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "file error: {error}"),
            Self::Json(error) => write!(formatter, "invalid notes JSON: {error}"),
            Self::Edit(error) => write!(formatter, "edit error: {error}"),
        }
    }
}

impl Error for StoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::Edit(error) => Some(error),
        }
    }
}

impl From<FsioError> for StoreError {
    fn from(error: FsioError) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<EditError> for StoreError {
    fn from(error: EditError) -> Self {
        Self::Edit(error)
    }
}

/// Persists a [`NotesDocument`] as JSON at a fixed path.
#[derive(Debug, Clone)]
pub struct NotesStore {
    path: PathBuf,
    faults: Faults,
}

impl NotesStore {
    /// Creates a store for `path` with no injected faults.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self::with_faults(path, Faults::none())
    }

    /// Creates a store for `path` that injects `faults` on every save.
    #[must_use]
    pub fn with_faults(path: impl Into<PathBuf>, faults: Faults) -> Self {
        Self {
            path: path.into(),
            faults,
        }
    }

    /// Returns the notes file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Loads the document. A missing or empty file yields an empty document.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Io`] on read failures and [`StoreError::Json`]
    /// when the file does not contain a valid notes document.
    pub fn load(&self) -> Result<NotesDocument, StoreError> {
        match fsio::read_to_string(&self.path)? {
            None => Ok(NotesDocument::new()),
            Some(text) if text.trim().is_empty() => Ok(NotesDocument::new()),
            Some(text) => Ok(serde_json::from_str(&text)?),
        }
    }

    /// Saves the document atomically, with a trailing newline.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Json`] when serialization fails and
    /// [`StoreError::Io`] when the atomic write fails.
    pub fn save(&self, document: &NotesDocument) -> Result<(), StoreError> {
        let mut bytes = serde_json::to_vec_pretty(document)?;
        bytes.push(b'\n');
        fsio::write_atomic_with(&self.path, &bytes, &self.faults)?;
        Ok(())
    }

    /// Applies `edit` to `document` and saves the result.
    ///
    /// Returns the inverse edit. If saving fails, the edit is rolled back with
    /// its inverse so `document` still matches the file on disk.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Edit`] when the edit cannot be applied and
    /// [`StoreError::Io`] or [`StoreError::Json`] when persistence fails.
    pub fn apply(&self, document: &mut NotesDocument, edit: &Edit) -> Result<Edit, StoreError> {
        let inverse = edit.apply(document)?;
        if let Err(error) = self.save(document) {
            let _ = inverse.apply(document);
            return Err(error);
        }
        Ok(inverse)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{
        domain::{Note, NoteId},
        edit::Edit,
        fsio::FsioError,
        test_util::TempDir,
    };

    #[test]
    fn missing_or_empty_files_load_as_empty_documents() {
        let dir = TempDir::new("notes-empty");
        let store = NotesStore::new(dir.path().join("notes.json"));
        assert!(store.load().unwrap().is_empty());

        std::fs::write(store.path(), "  \n").unwrap();
        assert!(store.load().unwrap().is_empty());
    }

    #[test]
    fn save_then_load_round_trips_and_writes_pretty_json() {
        let dir = TempDir::new("notes-roundtrip");
        let store = NotesStore::new(dir.path().join("notes.json"));
        let document = NotesDocument::with_notes(vec![
            Note::new(NoteId::new(1), "First", "one", 10),
            Note::new(NoteId::new(2), "Second", "two", 20),
        ]);
        store.save(&document).unwrap();
        assert_eq!(store.load().unwrap(), document);
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert!(text.ends_with('\n'));
        assert!(text.contains("\"title\": \"First\""));
    }

    #[test]
    fn corrupt_json_is_reported_as_a_json_error() {
        let dir = TempDir::new("notes-corrupt");
        let store = NotesStore::new(dir.path().join("notes.json"));
        std::fs::write(store.path(), "{ not json").unwrap();
        assert!(matches!(store.load(), Err(StoreError::Json(_))));
    }

    #[test]
    fn apply_persists_the_change_and_returns_the_inverse() {
        let dir = TempDir::new("notes-apply");
        let store = NotesStore::new(dir.path().join("notes.json"));
        let mut document = NotesDocument::new();
        let edit = Edit::Insert {
            index: 0,
            note: Note::new(NoteId::new(1), "Hello", "world", 5),
        };
        let inverse = store.apply(&mut document, &edit).unwrap();
        assert_eq!(inverse, Edit::Remove { id: NoteId::new(1) });
        assert_eq!(store.load().unwrap(), document);
    }

    #[test]
    fn failed_save_rolls_the_edit_back() {
        let dir = TempDir::new("notes-rollback");
        let path = dir.path().join("notes.json");
        let mut document = NotesDocument::with_notes(vec![Note::new(
            NoteId::new(1),
            "Keep",
            "me",
            1,
        )]);
        NotesStore::new(&path).save(&document).unwrap();
        let before = document.clone();

        let store = NotesStore::with_faults(&path, Faults::full_disk());
        let edit = Edit::Update {
            id: NoteId::new(1),
            title: "Lost".into(),
            body: "update".into(),
            updated_at: 2,
        };
        let error = store.apply(&mut document, &edit).unwrap_err();
        assert!(matches!(
            error,
            StoreError::Io(FsioError::FullDisk { .. })
        ));
        assert_eq!(document, before);
        assert_eq!(NotesStore::new(&path).load().unwrap(), before);
    }
}
