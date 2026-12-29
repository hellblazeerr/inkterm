//! Watched directory scans and persistent settings.

use super::{App, hash, theme::Theme};
use crate::books::{self, Book, ext};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, Instant, SystemTime},
};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    #[serde(alias = "folders", deserialize_with = "read_folder")]
    pub folder: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download_dir: Option<PathBuf>,
}

fn read_folder<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<PathBuf>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Folder {
        Single(PathBuf),
        Legacy(Vec<PathBuf>),
    }
    Ok(
        Option::<Folder>::deserialize(d)?.and_then(|value| match value {
            Folder::Single(path) => Some(path),
            Folder::Legacy(paths) => paths.into_iter().next(),
        }),
    )
}

impl Settings {
    pub fn contains(&self, path: &Path) -> bool {
        self.folder
            .as_ref()
            .is_some_and(|root| path.starts_with(root) && path != root)
    }

    pub fn downloads(&self, data: &Path) -> Result<PathBuf> {
        if let Some(path) = &self.download_dir {
            if let Ok(rest) = path.strip_prefix("~") {
                return Ok(dirs::home_dir()
                    .ok_or_else(|| anyhow::anyhow!("No home directory"))?
                    .join(rest));
            }
            anyhow::ensure!(
                path.is_absolute(),
                "download_dir must be absolute or start with ~/"
            );
            return Ok(path.clone());
        }
        Ok(self.folder.clone().unwrap_or_else(|| data.to_owned()))
    }

    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("settings.json");
        if path.exists() {
            Ok(serde_json::from_slice(&fs::read(path)?)?)
        } else {
            Ok(Self::default())
        }
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)?;
        super::library::save_json(dir, "settings.json", self)
    }
}

const INTERVAL: Duration = Duration::from_secs(2);
#[derive(Default)]
pub struct Monitor {
    pub indexed: BTreeSet<PathBuf>,
    rescan: bool,
    checked_covers: bool,
    stamps: HashMap<PathBuf, Option<SystemTime>>,
    next: Option<Instant>,
    pending: Option<mpsc::Receiver<Scan>>,
}

#[derive(Default)]
struct Scan {
    stamps: HashMap<PathBuf, Option<SystemTime>>,
    changed: bool,
    books: Vec<Book>,
    removed: HashSet<PathBuf>,
    failed: usize,
    repaired: usize,
    manual: bool,
}

fn repair_covers<'a>(
    known: impl Iterator<Item = &'a PathBuf>,
    dir: &Path,
    validate: bool,
) -> usize {
    let mut repaired = 0;
    for path in known {
        if !matches!(
            ext(path).as_str(),
            "cbr" | "cbz" | "pdf" | "epub" | "fb2" | "fb2.zip"
        ) {
            continue;
        }
        let cover = dir.join(format!("{}.png", hash(path)));
        if cover.is_file() && (!validate || image::open(&cover).is_ok()) {
            continue;
        }
        // Only regenerate the image. Keep the original title, position and bookmarks.
        if books::import(path.clone(), &cover).is_ok() && image::open(&cover).is_ok() {
            repaired += 1;
        }
    }
    repaired
}

// An inaccessible file may still contain a book with valuable reading history.
pub(super) fn missing(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(metadata) => !metadata.is_file(),
        Err(e) => matches!(
            e.kind(),
            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
        ),
    }
}

// Check directory timestamps in the worker. Only enumerate changed directories,
// adding newly discovered subtrees to the same pass.
fn scan(
    root: PathBuf,
    known: &HashMap<PathBuf, usize>,
    dir: PathBuf,
    manual: bool,
    mut stamps: HashMap<PathBuf, Option<SystemTime>>,
) -> Scan {
    let mut scan = Scan {
        manual,
        ..Default::default()
    };
    let initial = stamps.is_empty();
    let mut todo = vec![root];
    todo.extend(stamps.keys().cloned());
    let mut seen = HashSet::new();
    let mut checked = HashSet::new();
    while let Some(root) = todo.pop() {
        if !seen.insert(root.clone()) {
            continue;
        }
        let stamp = match fs::symlink_metadata(&root) {
            Ok(meta) if meta.is_dir() => meta.modified().ok(),
            result => {
                let gone = result.is_ok()
                    || result.is_err_and(|e| {
                        matches!(
                            e.kind(),
                            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                        )
                    });
                if gone && stamps.remove(&root).is_some() {
                    checked.insert(root);
                }
                scan.failed += 1;
                continue;
            }
        };
        if !manual && stamp.is_some() && stamps.get(&root) == Some(&stamp) {
            continue;
        }
        checked.insert(root.clone());
        stamps.insert(root.clone(), None);
        let Ok(entries) = fs::read_dir(&root) else {
            scan.failed += 1;
            continue;
        };
        let mut retry = false;
        for entry in entries {
            let Ok(entry) = entry else {
                scan.failed += 1;
                continue;
            };
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if !entry.file_name().to_string_lossy().starts_with('.') && path != dir {
                    todo.push(path);
                }
                continue;
            }
            if !kind.is_file() || known.contains_key(&path) || !books::supported(&ext(&path)) {
                continue;
            }
            let cover = dir.join(format!("{}.png", hash(&path)));
            match books::import(path, &cover) {
                Ok(book) => scan.books.push(book),
                Err(_) => {
                    scan.failed += 1;
                    // A new archive can appear in the directory before the copy finishes.
                    retry |= entry
                        .metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .is_some_and(|age| age < Duration::from_secs(15));
                }
            }
        }
        if !retry {
            stamps.insert(root, stamp);
        }
    }
    scan.changed = manual || !checked.is_empty();
    if scan.changed {
        for path in known.keys() {
            if (initial || manual || path.parent().is_some_and(|p| checked.contains(p)))
                && missing(path)
            {
                scan.removed.insert(path.clone());
            }
        }
    }
    scan.stamps = stamps;
    scan
}

impl App {
    pub fn watch(&mut self, root: &Path) -> Result<()> {
        let path = root.canonicalize()?;
        fs::read_dir(&path)?;
        if self.settings.folder.as_ref() != Some(&path) {
            let previous = self.settings.folder.replace(path);
            if let Err(error) = self.settings.save(&self.dir) {
                self.settings.folder = previous;
                return Err(error);
            }
            self.downloads = self.settings.downloads(&self.dir)?;
        }
        // Dropping the receiver prevents a previous folder's scan being applied.
        self.monitor = Monitor::default();
        self.browser = Default::default();
        self.covers.clear();
        self.selected = 0;
        self.reindex();
        self.rebuild_browser();
        Ok(())
    }

    pub fn refresh(&mut self, manual: bool) {
        let Some(root) = self.settings.folder.clone() else {
            return;
        };
        if self.monitor.pending.is_some() {
            if manual {
                self.monitor.rescan = true;
                self.message = "Refresh queued…".into();
            }
            return;
        }
        let stamps = std::mem::take(&mut self.monitor.stamps);
        let known = Arc::clone(&self.book_ids);
        let check_covers = manual || !self.monitor.checked_covers;
        self.monitor.checked_covers = true;
        let dir = self.dir.clone();
        let (tx, rx) = mpsc::channel();
        self.monitor.pending = Some(rx);
        if manual {
            self.message = "Refreshing library…".into();
        }
        std::thread::spawn(move || {
            let repaired = if check_covers {
                repair_covers(known.keys(), &dir, manual)
            } else {
                0
            };
            let mut result = scan(root, &known, dir, manual, stamps);
            result.repaired = repaired;
            let _ = tx.send(result);
        });
    }

    pub fn poll_folders(&mut self) -> Result<bool> {
        if self.standalone || self.settings.folder.is_none() {
            return Ok(false);
        }
        let Some(rx) = &self.monitor.pending else {
            if self.monitor.next.is_none_or(|t| Instant::now() >= t) {
                self.refresh(false);
            }
            return Ok(false);
        };
        let result = rx.try_recv();
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            return Ok(false);
        }
        self.monitor.pending = None;
        let scan = result?;
        self.monitor.stamps = scan.stamps;
        self.monitor.next = Some(Instant::now() + INTERVAL);
        if scan.repaired > 0 || scan.manual {
            self.covers.clear();
        }
        if !scan.changed && !self.monitor.rescan && scan.repaired == 0 {
            return Ok(false);
        }
        self.monitor.indexed = self.monitor.stamps.keys().cloned().collect();
        let original = self.books.len();
        if !scan.removed.is_empty() {
            let selected = self.books.get(self.selected).map(|b| b.path.clone());
            let reading = self
                .reader
                .as_ref()
                .and_then(|r| r.owner)
                .map(|i| self.books[i].path.clone());
            // A download or editor may have replaced the file since the scan.
            self.books
                .retain(|b| !scan.removed.contains(&b.path) || !missing(&b.path));
            self.reindex();
            self.covers.clear();
            self.selected = selected
                .and_then(|p| self.book_ids.get(&p).copied())
                .unwrap_or_else(|| self.selected.min(self.books.len().saturating_sub(1)));
            if let Some(reader) = &mut self.reader {
                reader.owner = reading.and_then(|p| self.book_ids.get(&p).copied());
            }
        }
        let before = self.books.len();
        let removed = original - before;
        for book in scan.books {
            if self.book_ids.contains_key(&book.path) || missing(&book.path) {
                continue;
            }
            Arc::make_mut(&mut self.book_ids).insert(book.path.clone(), self.books.len());
            self.books.push(book);
        }
        let count = self.books.len() - before;
        self.rebuild_browser();
        if std::mem::take(&mut self.monitor.rescan) {
            self.refresh(true);
        }
        if count > 0 || removed > 0 {
            self.save()?;
        }
        if self.library() && self.reader.is_none() && (scan.manual || count > 0 || removed > 0) {
            self.message = match count {
                _ if removed > 0 => format!("Removed {removed} missing · Added {count}"),
                0 if scan.failed > 0 => "No new titles added".into(),
                0 => "Library is up to date".into(),
                1 => "Added 1 new title".into(),
                _ => format!("Added {count} new titles"),
            };
            if scan.failed > 0 {
                self.message
                    .push_str(&format!(" · {} unreadable files or folders", scan.failed));
            }
            if scan.repaired > 0 {
                self.message
                    .push_str(&format!(" · Covers restored: {}", scan.repaired));
            }
            return Ok(true);
        }
        Ok(self.library() && self.reader.is_none())
    }

    pub fn folder_timeout(&self) -> Option<Duration> {
        if self.monitor.pending.is_some() {
            Some(Duration::from_millis(100))
        } else {
            self.monitor
                .next
                .map(|t| t.saturating_duration_since(Instant::now()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repair_missing_and_corrupt_comic_thumbnails() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("Issue #2.cbz");
        let mut archive = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        archive
            .start_file("001.png", zip::write::SimpleFileOptions::default())
            .unwrap();
        let mut page = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(80, 120)
            .write_to(&mut page, image::ImageFormat::Png)
            .unwrap();
        std::io::Write::write_all(&mut archive, page.get_ref()).unwrap();
        archive.finish().unwrap();
        let cover = temp.path().join(format!("{}.png", hash(&path)));
        let known = HashSet::from([path]);
        assert_eq!(repair_covers(known.iter(), temp.path(), false), 1);
        assert_eq!(image::image_dimensions(&cover).unwrap(), (240, 360));
        assert_eq!(repair_covers(known.iter(), temp.path(), true), 0);
        fs::write(&cover, b"truncated").unwrap();
        assert_eq!(repair_covers(known.iter(), temp.path(), true), 1);
        assert!(image::open(cover).is_ok());
    }

    #[test]
    fn refresh_validates_saved_files() {
        let dir = tempfile::tempdir().unwrap();
        let valid = dir.path().join("valid.txt");
        let deleted = dir.path().join("deleted.txt");
        fs::write(&valid, "kept").unwrap();
        let known = HashMap::from([(valid, 0), (deleted.clone(), 1), (dir.path().to_owned(), 2)]);
        let result = scan(
            dir.path().into(),
            &known,
            dir.path().into(),
            true,
            HashMap::new(),
        );
        assert_eq!(
            result.removed,
            HashSet::from([deleted, dir.path().to_owned()])
        );
    }

    #[test]
    fn automatic_scan_only_prunes_changed_folders() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("watched");
        fs::create_dir(&root).unwrap();
        let deleted = root.join("deleted.txt");
        let known = HashMap::from([(deleted.clone(), 0), (dir.path().join("other.txt"), 1)]);
        let result = scan(
            root,
            &known,
            dir.path().into(),
            false,
            HashMap::from([(dir.path().join("watched"), None)]),
        );
        assert_eq!(result.removed, HashSet::from([deleted]));
    }
}
