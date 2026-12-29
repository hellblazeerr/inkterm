//! Folder navigation uses paths so a background scan can safely reindex books.
use super::{App, Prompt, hash};
use anyhow::{Context, Result, ensure};
use crossterm::event::KeyCode::{self, *};
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, PartialEq)]
pub(super) enum Entry {
    Root,
    Folders,
    Search(String),
    Disk(PathBuf),
    Book(PathBuf),
}

#[derive(Default)]
pub(super) struct Browser {
    stack: Vec<(Entry, usize)>,
    pub rows: Vec<Entry>,
    pub selected: usize,
    target: Option<PathBuf>,
}

impl Browser {
    pub fn location(&self) -> &Entry {
        self.stack.last().map(|v| &v.0).unwrap_or(&Entry::Root)
    }
    fn current(&self) -> Option<&Entry> {
        self.rows.get(self.selected)
    }
}

fn child(dir: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        matches!(
            Path::new(name).components().collect::<Vec<_>>().as_slice(),
            [Component::Normal(_)]
        ),
        "Enter a single folder name"
    );
    Ok(dir.join(name))
}

// Compare digit runs by magnitude without parsing arbitrarily long numbers.
fn series_order(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut x, mut y) = (a.as_bytes(), b.as_bytes());
    while let (Some(left), Some(right)) = (x.first(), y.first()) {
        let order = if left.is_ascii_digit() && right.is_ascii_digit() {
            let digits = |s: &[u8]| s.iter().take_while(|v| v.is_ascii_digit()).count();
            let (l, r) = (digits(x), digits(y));
            let (first, second) = (&x[..l], &y[..r]);
            x = &x[l..];
            y = &y[r..];
            let zeros = |s: &[u8]| s.iter().take_while(|&&v| v == b'0').count();
            let (first, second) = (&first[zeros(first)..], &second[zeros(second)..]);
            first
                .len()
                .cmp(&second.len())
                .then_with(|| first.cmp(second))
        } else {
            x = &x[1..];
            y = &y[1..];
            left.to_ascii_lowercase().cmp(&right.to_ascii_lowercase())
        };
        if !order.is_eq() {
            return order;
        }
    }
    x.len().cmp(&y.len()).then_with(|| a.cmp(b))
}

impl App {
    pub(super) fn search_library(&self, query: &str) -> Vec<Entry> {
        let q = query.trim().to_lowercase();
        let matches = |text: &str| text.to_lowercase().contains(&q);
        let mut rows = vec![];
        let mut dirs = self.monitor.indexed.clone();
        for path in self.book_ids.keys() {
            if let Some(parent) = path.parent()
                && parent != self.dir
            {
                dirs.insert(parent.to_owned());
            }
        }
        rows.extend(
            dirs.into_iter()
                .filter(|dir| matches(&folder_name(dir)))
                .map(Entry::Disk),
        );
        self.append_series(
            &mut rows,
            self.book_ids.keys().filter(|path| {
                matches(&self.books[self.book_ids[*path]].title)
                    || matches(&path.file_name().unwrap_or_default().to_string_lossy())
                    || path
                        .parent()
                        .is_some_and(|dir| dir != self.dir && matches(&folder_name(dir)))
            }),
        );
        rows
    }

    pub(super) fn search_results(&mut self, query: &str) -> Result<()> {
        if matches!(self.browser.location(), Entry::Search(_)) {
            self.back_folder();
        }
        if !query.is_empty() {
            self.enter_folder(Entry::Search(query.into()))?;
        }
        Ok(())
    }

    pub(super) fn rebuild_browser(&mut self) {
        let previous = self.browser.current().cloned();
        let mut rows = vec![];
        match self.browser.location() {
            Entry::Search(query) => rows = self.search_library(query),
            Entry::Root => {
                let mut folders = std::collections::BTreeSet::new();
                let mut loose = vec![];
                for path in self.book_ids.keys() {
                    let folder = self.settings.folder.as_ref().and_then(|root| {
                        let parent = path.parent()?.strip_prefix(root).ok()?;
                        Some(root.join(parent.iter().next()?))
                    });
                    if let Some(folder) = folder {
                        folders.insert(folder);
                    } else {
                        loose.push(path);
                    }
                }
                let mut folders: Vec<_> = folders.into_iter().collect();
                folders.sort_by(|a, b| series_order(&folder_name(a), &folder_name(b)));
                rows.extend(folders.into_iter().map(Entry::Disk));
                self.append_series(&mut rows, loose.into_iter());
            }
            Entry::Folders => {
                rows.extend(self.settings.folder.iter().cloned().map(Entry::Disk));
            }
            Entry::Disk(dir) => {
                let mut folders = vec![];
                if let Ok(entries) = fs::read_dir(dir) {
                    for entry in entries.flatten() {
                        if entry.file_type().is_ok_and(|t| t.is_dir())
                            && !entry.file_name().to_string_lossy().starts_with('.')
                            && entry.path() != self.dir
                        {
                            folders.push(entry.path());
                        }
                    }
                }
                folders.sort_by(|a, b| series_order(&a.to_string_lossy(), &b.to_string_lossy()));
                rows.extend(folders.into_iter().map(Entry::Disk));
                let paths = self.book_ids.keys().filter(|p| p.parent() == Some(dir));
                self.append_series(&mut rows, paths);
            }
            Entry::Book(_) => unreachable!(),
        }
        self.browser.selected = previous
            .and_then(|e| rows.iter().position(|r| *r == e))
            .unwrap_or_else(|| self.browser.selected.min(rows.len().saturating_sub(1)));
        self.browser.rows = rows;
    }

    fn append_series<'a>(&self, rows: &mut Vec<Entry>, paths: impl Iterator<Item = &'a PathBuf>) {
        let mut volumes: Vec<_> = paths.collect();
        let title = |path: &PathBuf| &self.books[self.book_ids[path]].title;
        volumes.sort_by(|a, b| series_order(title(a), title(b)).then_with(|| a.cmp(b)));
        rows.extend(volumes.into_iter().cloned().map(Entry::Book));
    }

    fn enter_folder(&mut self, entry: Entry) -> Result<()> {
        if let Entry::Disk(dir) = &entry {
            fs::read_dir(dir).context("Cannot open folder")?;
        }
        self.browser.stack.push((entry, self.browser.selected));
        self.browser.rows.clear();
        self.browser.selected = 0;
        self.rebuild_browser();
        Ok(())
    }

    fn back_folder(&mut self) {
        if let Some((_, index)) = self.browser.stack.pop() {
            self.browser.rows.clear();
            self.browser.selected = index;
            self.rebuild_browser();
        }
    }

    pub(super) fn folder_key(&mut self, key: KeyCode) -> Result<bool> {
        match key {
            Char('f') if matches!(self.browser.location(), Entry::Root) => {
                self.enter_folder(Entry::Folders)?
            }
            Char('f') => {
                self.browser = Browser::default();
                self.rebuild_browser();
            }
            Char('/') => return Ok(false),
            Char('M') => {
                let path = match self.browser.current() {
                    Some(Entry::Book(path)) => path.clone(),
                    _ => anyhow::bail!("Select a book first"),
                };
                let initial = format!("{}/", path.parent().context("Missing parent")?.display());
                self.browser.target = Some(path);
                self.prompt = Some((Prompt::MoveFile, initial));
            }
            Tab | BackTab | Char('r' | 'a') => return Ok(false),
            Esc | Backspace => self.back_folder(),
            Enter => match self.browser.current().cloned() {
                Some(Entry::Book(path)) => {
                    self.selected = *self.book_ids.get(&path).context("Book unavailable")?;
                    self.read_selected()?;
                }
                Some(entry) => self.enter_folder(entry)?,
                None => (),
            },
            Char('N') if matches!(self.browser.location(), Entry::Disk(_)) => {
                self.prompt = Some((Prompt::NewFolder, String::new()))
            }
            _ => {
                let b = &mut self.browser;
                let last = b.rows.len().saturating_sub(1);
                let cols = self.cols;
                let page = self.height;
                b.selected = match key {
                    Left | Char('h') => b.selected.saturating_sub(1),
                    Right | Char('l') => (b.selected + 1).min(last),
                    Up | Char('k') => b.selected.saturating_sub(cols),
                    Down | Char('j') => (b.selected + cols).min(last),
                    Home | Char('g') => 0,
                    End | Char('G') => last,
                    PageUp => b.selected.saturating_sub(page),
                    PageDown => (b.selected + page).min(last),
                    _ => b.selected,
                };
            }
        }
        Ok(true)
    }

    pub(super) fn organize(&mut self, prompt: Prompt, value: &str) -> Result<()> {
        ensure!(!value.is_empty(), "Enter a name or path");
        match prompt {
            Prompt::NewFolder => {
                if let Entry::Disk(dir) = self.browser.location() {
                    fs::create_dir(child(dir, value)?)?;
                }
            }
            Prompt::MoveFile => {
                let source = self.browser.target.take().context("Select a book")?;
                let dir = if let Ok(rest) = Path::new(value).strip_prefix("~") {
                    dirs::home_dir()
                        .context("Missing home directory")?
                        .join(rest)
                } else {
                    PathBuf::from(value)
                };
                self.move_file(source, dir)?;
            }
            _ => unreachable!(),
        }
        self.rebuild_browser();
        Ok(())
    }

    fn move_file(&mut self, source: PathBuf, dir: PathBuf) -> Result<()> {
        let id = *self.book_ids.get(&source).context("Book unavailable")?;
        ensure!(dir.is_absolute(), "Enter an absolute directory path");
        let root = self
            .settings
            .folder
            .as_ref()
            .context("Choose a Library folder")?;
        ensure!(
            dir.starts_with(root) && !dir.components().any(|c| c == Component::ParentDir),
            "Choose a destination in the Library folder"
        );
        fs::create_dir_all(&dir)?;
        let target = dir
            .canonicalize()?
            .join(source.file_name().context("Missing filename")?);
        ensure!(
            self.settings.contains(&target),
            "Destination outside the Library folder"
        );
        ensure!(
            source.symlink_metadata()?.is_file(),
            "Source is not a regular file"
        );
        // Linking first keeps the original intact until the new metadata is saved,
        // and cannot overwrite another edition with an identical filename.
        fs::hard_link(&source, &target)
            .context("Cannot move: choose an unused filename on the same filesystem")?;
        self.books[id].path = target.clone();
        let result = self.save().and_then(|()| Ok(fs::remove_file(&source)?));
        if let Err(err) = result {
            self.books[id].path = source.clone();
            self.save()?;
            if source.is_file() {
                fs::remove_file(target)?;
            }
            return Err(err);
        }
        let ids = std::sync::Arc::make_mut(&mut self.book_ids);
        ids.remove(&source);
        ids.insert(target.clone(), id);
        let cover = |p: &Path| self.dir.join(format!("{}.png", hash(p)));
        let _ = fs::rename(cover(&source), cover(&target));
        self.message = format!("Moved to {}", target.display());
        Ok(())
    }
}

pub(super) fn folder_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watched_root_is_transparent_and_keeps_nested_books_in_folders() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Documents");
        let series = root.join("Series");
        let nested = series.join("Part 2");
        fs::create_dir_all(&nested).unwrap();
        let loose = root.join("Novel.txt");
        let volume = nested.join("Volume 2.txt");
        fs::write(&loose, "loose").unwrap();
        fs::write(&volume, "nested").unwrap();
        let mut app = App::load_from(temp.path().join("data"), temp.path().join("config")).unwrap();
        app.watch(&root).unwrap();
        app.refresh(false);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !app.poll_folders().unwrap() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_eq!(app.browser.rows.len(), 2);
        assert!(matches!(&app.browser.rows[0],Entry::Disk(p) if *p==series));
        assert!(matches!(&app.browser.rows[1],Entry::Book(p) if *p==loose));
        assert!(matches!(app.search_library("Volume 2").as_slice(),[Entry::Book(p)] if *p==volume));
        app.folder_key(Home).unwrap();
        app.folder_key(Enter).unwrap();
        assert!(matches!(app.browser.rows.as_slice(),[Entry::Disk(p)] if *p==nested));
        app.folder_key(Enter).unwrap();
        assert!(matches!(app.browser.rows.as_slice(),[Entry::Book(p)] if *p==volume));
    }

    #[test]
    fn changing_folder_preserves_history_and_limits_search() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let mut app = App::load_from(dir.join("data"), dir.join("config")).unwrap();
        let root = dir.join("Books");
        fs::create_dir(&root).unwrap();
        let old = dir.join("Old");
        fs::create_dir(&old).unwrap();
        let volume = old.join("Volume.txt");
        let loose = old.join("Loose.txt");
        let book = root.join("Other.txt");
        for path in [&volume, &loose, &book] {
            fs::write(path, "content").unwrap();
        }
        app.watch(&old).unwrap();
        app.open_download(&volume, "Volume".into(), false, false)
            .unwrap();
        app.books[0].bookmarks.push(3);
        app.save().unwrap();
        app.refresh(false);
        app.watch(&root).unwrap();
        app.open_download(&book, "Other".into(), false, false)
            .unwrap();
        assert_eq!(app.browser.rows.len(), 1);
        app.folder_key(Char('f')).unwrap();
        app.folder_key(Enter).unwrap();
        assert!(matches!(app.browser.rows.as_slice(),[Entry::Book(p)] if p.ends_with("Other.txt")));
        app.search_results("VOLUME").unwrap();
        assert!(app.browser.rows.is_empty());
        app.folder_key(Esc).unwrap();
        assert!(matches!(app.browser.location(),Entry::Disk(p) if p.ends_with("Books")));
        assert_eq!(app.search_library("txt").len(), 1);
        let mut app = App::load_from(dir.join("data"), dir.join("config")).unwrap();
        assert_eq!(app.settings.folder.as_ref(), Some(&root));
        app.watch(&old).unwrap();
        assert_eq!(app.books[app.book_ids[&volume]].bookmarks, [3]);
    }

    #[test]
    fn home_sorts_folders_then_books_by_display_title() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let mut app = App::load_from(dir.join("data"), dir.join("config")).unwrap();
        let root = dir.join("Documents");
        fs::create_dir_all(root.join("Zebra")).unwrap();
        fs::create_dir_all(root.join("anthologies")).unwrap();
        app.watch(&root).unwrap();
        for (file, title) in [
            ("a.txt", "Volume 10"),
            ("b.txt", "Volume 2"),
            ("z.txt", "alpha"),
            ("Zebra/book.txt", "Nested"),
            ("anthologies/book.txt", "Nested"),
        ] {
            let path = root.join(file);
            fs::write(&path, "content").unwrap();
            app.open_download(&path, title.into(), false, false)
                .unwrap();
        }
        app.rebuild_browser();
        let labels: Vec<_> = app
            .browser
            .rows
            .iter()
            .map(|entry| match entry {
                Entry::Disk(path) => folder_name(path),
                Entry::Book(path) => app.books[app.book_ids[path]].title.clone(),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(
            labels,
            ["anthologies", "Zebra", "alpha", "Volume 2", "Volume 10"]
        );
    }

    #[test]
    fn series_numbers_sort_naturally() {
        let mut titles = ["Volume 10", "volume 2", "Volume 01", "Volume 100"];
        titles.sort_by(|a, b| series_order(a, b));
        assert_eq!(titles, ["Volume 01", "volume 2", "Volume 10", "Volume 100"]);
    }

    #[test]
    fn disk_folder_names_cannot_escape_the_parent() {
        let root = Path::new("books");
        assert_eq!(child(root, "Series").unwrap(), root.join("Series"));
        for name in [".", "..", "../other", "one/two", "/outside"] {
            assert!(child(root, name).is_err());
        }
    }
}
