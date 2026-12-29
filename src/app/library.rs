//! Library persistence and downloaded books.

use super::{App, hash};
use crate::books;
use anyhow::Result;
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
    sync::Arc,
};

pub(super) fn save_json(dir: &Path, name: &str, value: &impl serde::Serialize) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    let mut writer = BufWriter::new(file.as_file_mut());
    serde_json::to_writer_pretty(&mut writer, value)?;
    writer.flush()?;
    drop(writer);
    file.persist(dir.join(name))?;
    Ok(())
}

impl App {
    pub(super) fn save(&self) -> Result<()> {
        save_json(&self.dir, "library.json", &self.books)
    }

    pub(super) fn reindex(&mut self) {
        self.book_ids = Arc::new(
            self.books
                .iter()
                .enumerate()
                .filter(|(_, b)| {
                    self.settings.contains(&b.path) && books::supported(&books::ext(&b.path))
                })
                .map(|(i, b)| (b.path.clone(), i))
                .collect(),
        );
    }

    pub(super) fn open_download(
        &mut self,
        path: &Path,
        title: String,
        read: bool,
        new_file: bool,
    ) -> Result<()> {
        let path = path.canonicalize()?;
        if !self.settings.contains(&path) {
            if read {
                return self.read_temporary(&path, title);
            }
            self.message = format!("Saved outside Library · {}", path.display());
            return Ok(());
        }
        if let Some(&i) = self.book_ids.get(&path) {
            self.selected = i;
        } else {
            let cover = self.dir.join(format!("{}.png", hash(&path)));
            let mut book = match books::import(path.clone(), &cover) {
                Ok(book) => book,
                Err(e) => {
                    if new_file {
                        let _ = fs::remove_file(path);
                    }
                    return Err(e);
                }
            };
            book.title = title;
            self.selected = self.books.len();
            Arc::make_mut(&mut self.book_ids).insert(path, self.selected);
            self.books.push(book);
            self.rebuild_browser();
            self.save()?;
        }
        if read {
            return self.read_selected();
        }
        self.message = format!("Saved to Library · {}", self.books[self.selected].title);
        Ok(())
    }
}
