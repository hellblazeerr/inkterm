//! Local imports, library persistence and filtering.

use super::{App, hash};
use crate::books::{self, ext};
use anyhow::Result;
use std::{
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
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

    pub(super) fn add(&mut self, path: &Path, title: Option<String>) -> Result<()> {
        let path = path.canonicalize()?;
        if let Some(&i) = self.book_ids.get(&path) {
            self.selected = i;
            return Ok(());
        }
        let cover = self.dir.join(format!("{}.png", hash(&path)));
        let mut book = books::import(path, &cover)?;
        if let Some(title) = title {
            book.title = title
        }
        self.selected = self.books.len();
        self.book_ids.insert(book.path.clone(), self.selected);
        self.books.push(book);
        Ok(())
    }

    pub(super) fn import(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> Result<()> {
        let initial = self.books.len();
        let result = paths.into_iter().try_for_each(|p| self.import_path(&p));
        self.rebuild_browser();
        if self.books.len() != initial {
            self.save()?;
        }
        result
    }

    fn import_path(&mut self, path: &Path) -> Result<()> {
        if path.is_dir() {
            self.watch(path)?;
            let mut failed = 0;
            for entry in fs::read_dir(path)? {
                let p = entry?.path();
                if p.is_file() && books::supported(&ext(&p)) && self.add(&p, None).is_err() {
                    failed += 1;
                }
            }
            if failed > 0 {
                self.message = format!("Skipped {failed} unreadable files");
            }
            Ok(())
        } else {
            self.add(path, None)
        }
    }
}
