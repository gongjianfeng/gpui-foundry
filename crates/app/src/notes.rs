//! Notes view model: the minimal notes-like business layer.
//!
//! [`NotesModel`] owns the in-memory document, the selected note and the
//! `app_core::NotesStore` behind it. Every mutation goes through a reversible
//! `app_core::edit::Edit` and is persisted atomically; if the save fails the
//! in-memory change is rolled back, so the model never diverges from disk.

use std::path::Path;

use app_core::{
    domain::{Note, NoteId, NotesDocument},
    edit::Edit,
    notes::{NotesStore, StoreError},
};

/// In-memory notes document plus selection, persisted on every change.
#[derive(Debug)]
pub struct NotesModel {
    store: NotesStore,
    document: NotesDocument,
    selected: Option<NoteId>,
}

impl NotesModel {
    /// Opens the notes file at `path`, creating an empty model when missing.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the file cannot be read or is not valid JSON.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        Self::open_with_store(NotesStore::new(path.as_ref()))
    }

    /// Opens a model backed by a caller-built store (used to inject faults).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the file cannot be read or is not valid JSON.
    pub fn open_with_store(store: NotesStore) -> Result<Self, StoreError> {
        let document = store.load()?;
        let selected = document.notes().first().map(|note| note.id);
        Ok(Self {
            store,
            document,
            selected,
        })
    }

    /// Returns the notes file path.
    #[must_use]
    pub fn store_path(&self) -> &Path {
        self.store.path()
    }

    /// Returns the notes in display order.
    #[must_use]
    pub fn notes(&self) -> &[Note] {
        self.document.notes()
    }

    /// Returns the selected note identifier, if any.
    #[must_use]
    pub fn selected(&self) -> Option<NoteId> {
        self.selected
    }

    /// Returns the selected note, if any.
    #[must_use]
    pub fn selected_note(&self) -> Option<&Note> {
        self.selected.and_then(|id| self.document.get(id))
    }

    /// Selects an existing note. Returns false when the id is unknown.
    pub fn select(&mut self, id: NoteId) -> bool {
        if self.document.get(id).is_some() {
            self.selected = Some(id);
            true
        } else {
            false
        }
    }

    /// Creates a note at the top of the list and selects it.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the new document cannot be saved; the
    /// document is left unchanged in that case.
    pub fn create(
        &mut self,
        title: impl Into<String>,
        body: impl Into<String>,
        now: i64,
    ) -> Result<Note, StoreError> {
        let note = Note::new(self.document.next_id(), title, body, now);
        let edit = Edit::Insert {
            index: 0,
            note: note.clone(),
        };
        self.store.apply(&mut self.document, &edit)?;
        self.selected = Some(note.id);
        Ok(note)
    }

    /// Updates a note's title and body.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the id is unknown or the save fails; a
    /// failed save restores the previous text.
    pub fn update(
        &mut self,
        id: NoteId,
        title: impl Into<String>,
        body: impl Into<String>,
        now: i64,
    ) -> Result<(), StoreError> {
        let edit = Edit::Update {
            id,
            title: title.into(),
            body: body.into(),
            updated_at: now,
        };
        self.store.apply(&mut self.document, &edit)?;
        Ok(())
    }

    /// Updates the selected note, returning false when no note is selected.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the save fails; the previous text is restored.
    pub fn update_selected(
        &mut self,
        title: impl Into<String>,
        body: impl Into<String>,
        now: i64,
    ) -> Result<bool, StoreError> {
        let Some(id) = self.selected else {
            return Ok(false);
        };
        self.update(id, title, body, now)?;
        Ok(true)
    }

    /// Deletes a note. Returns false when the id is unknown.
    ///
    /// If the deleted note was selected, the first remaining note becomes
    /// selected.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the save fails; the note is restored.
    pub fn delete(&mut self, id: NoteId) -> Result<bool, StoreError> {
        if self.document.get(id).is_none() {
            return Ok(false);
        }
        self.store.apply(&mut self.document, &Edit::Remove { id })?;
        if self.selected == Some(id) {
            self.selected = self.document.notes().first().map(|note| note.id);
        }
        Ok(true)
    }

    /// Deletes the selected note, returning false when none is selected.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the save fails; the note is restored.
    pub fn delete_selected(&mut self) -> Result<bool, StoreError> {
        match self.selected {
            Some(id) => self.delete(id),
            None => Ok(false),
        }
    }

    /// Reloads the document from disk, keeping the selection when it still exists.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError`] when the file cannot be read or is not valid JSON.
    pub fn reload(&mut self) -> Result<(), StoreError> {
        let document = self.store.load()?;
        self.selected = self
            .selected
            .filter(|id| document.get(*id).is_some())
            .or_else(|| document.notes().first().map(|note| note.id));
        self.document = document;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use app_core::{domain::NoteId, fsio::Faults};
    use crate::test_util::TempDir;

    #[test]
    fn create_edit_and_delete_persist_to_disk() {
        let dir = TempDir::new("model-lifecycle");
        let path = dir.path().join("notes.json");
        let mut model = NotesModel::open(&path).unwrap();
        assert_eq!(model.notes().len(), 0);
        assert!(model.selected().is_none());

        let first = model.create("First", "body one", 10).unwrap();
        assert_eq!(model.selected(), Some(first.id));
        let second = model.create("Second", "body two", 20).unwrap();
        assert_eq!(model.notes()[0].id, second.id);
        assert_eq!(model.notes().len(), 2);

        assert!(model.select(first.id));
        assert!(!model.select(NoteId::new(99)));
        assert_eq!(model.selected_note().unwrap().title, "First");

        model.update_selected("Edited", "body edited", 30).unwrap();
        assert_eq!(model.selected_note().unwrap().title, "Edited");

        assert!(model.delete_selected().unwrap());
        assert_eq!(model.notes().len(), 1);
        assert_eq!(model.selected(), Some(second.id));

        let reopened = NotesModel::open(&path).unwrap();
        assert_eq!(reopened.notes().len(), 1);
        assert_eq!(reopened.notes()[0].title, "Second");
        assert_eq!(reopened.notes()[0].body, "body two");
    }

    #[test]
    fn failed_save_rolls_the_model_back() {
        let dir = TempDir::new("model-rollback");
        let path = dir.path().join("notes.json");
        let mut model = NotesModel::open(&path).unwrap();
        model.create("Keep", "me", 1).unwrap();
        let before: Vec<_> = model.notes().to_vec();

        let mut failing = NotesModel::open_with_store(NotesStore::with_faults(
            &path,
            Faults::full_disk(),
        ))
        .unwrap();
        assert!(failing.create("Lost", "no space", 2).is_err());
        assert_eq!(failing.notes(), before.as_slice());
        assert!(failing.update(before[0].id, "Lost", "no space", 2).is_err());
        assert_eq!(failing.notes(), before.as_slice());
        assert!(failing.delete(before[0].id).is_err());
        assert_eq!(failing.notes(), before.as_slice());
        assert_eq!(NotesModel::open(&path).unwrap().notes(), before.as_slice());
    }

    #[test]
    fn reload_picks_up_external_changes_and_keeps_selection() {
        let dir = TempDir::new("model-reload");
        let path = dir.path().join("notes.json");
        let mut model = NotesModel::open(&path).unwrap();
        let note = model.create("One", "body", 1).unwrap();
        let store = NotesStore::new(&path);
        let mut document = store.load().unwrap();
        store
            .apply(
                &mut document,
                &Edit::Insert {
                    index: 0,
                    note: Note::new(NoteId::new(2), "Two", "external", 2),
                },
            )
            .unwrap();
        model.reload().unwrap();
        assert_eq!(model.notes().len(), 2);
        assert_eq!(model.selected(), Some(note.id));
    }
}
