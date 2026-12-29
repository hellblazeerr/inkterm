//! Application state, navigation and terminal event loop.

mod browser;
mod folders;
mod input;
mod library;
mod theme;
mod ui;

use crate::{
    books::{self, Book, ext},
    graphics::Art,
    online::{self, Action, Item, Menu, Response},
    reader::Reader,
};
use anyhow::{Context, Result};
use crossterm::{
    event::{self, Event, KeyCode::Char, KeyEventKind, KeyModifiers},
    execute,
};
use image::DynamicImage;
use std::{
    collections::HashMap,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

fn hash(value: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

#[derive(Clone, Copy)]
enum Prompt {
    MoveFile,
    NewFolder,
    LibraryFolder,
    Filter,
    Catalog,
    ZSetup,
    ZSearch,
    DirectSearch,
    Search,
    Url,
    Feed,
    Find,
}

struct App {
    standalone: bool,
    browser: browser::Browser,
    dir: PathBuf,
    downloads: PathBuf,
    settings: folders::Settings,
    preview_theme: Option<theme::Theme>,
    custom_theme: theme::CustomTheme,
    monitor: folders::Monitor,
    books: Vec<Book>,
    covers: HashMap<usize, Option<std::sync::Arc<DynamicImage>>>,
    // Only the active folder is indexed. Other books retain their saved history.
    book_ids: Arc<HashMap<PathBuf, usize>>,
    selected: usize,
    online: bool,
    bridge: Option<String>,
    menus: Vec<Menu>,
    reader: Option<Reader>,
    prompt: Option<(Prompt, String)>,
    message: String,
    cols: usize,
    height: usize,
    width: usize,
    job: Option<online::Job>,
    previews: online::Covers,
    art: Art,
}

// Keep existing downloads at their original absolute paths after the rename.
fn app_dir(base: PathBuf) -> PathBuf {
    let current = base.join("inkterm");
    let legacy = base.join("tuiread");
    if !current.exists() && legacy.is_dir() {
        legacy
    } else {
        current
    }
}

impl App {
    fn load(path: Option<PathBuf>) -> Result<Self> {
        let dir = app_dir(dirs::data_local_dir().context("No local data directory")?);
        let config = dirs::config_dir()
            .map(app_dir)
            .unwrap_or_else(|| dir.clone());
        Self::launch(dir, config, path)
    }

    #[cfg(test)]
    fn load_from(dir: PathBuf, config: PathBuf) -> Result<Self> {
        Self::launch(dir, config, None)
    }

    fn launch(dir: PathBuf, config: PathBuf, argument: Option<PathBuf>) -> Result<Self> {
        let standalone = argument.as_ref().is_some_and(|p| !p.is_dir());
        if !standalone {
            fs::create_dir_all(&dir)?;
        }
        let path = dir.join("library.json");
        let books = if !standalone && path.exists() {
            serde_json::from_slice(&fs::read(path)?)?
        } else {
            vec![]
        };
        let settings = folders::Settings::load(&dir)?;
        let (downloads, bridge, menus) = if standalone {
            (PathBuf::new(), None, Vec::new())
        } else {
            let bridge = std::env::var("INKTERM_ZLIB_OPDS")
                .or_else(|_| std::env::var("TUIREAD_ZLIB_OPDS"))
                .ok()
                .or_else(|| fs::read_to_string(dir.join("zlibrary.url")).ok());
            let mut root = Menu::new(
                "Explore",
                vec![
                    Item::new(
                        "Books",
                        "Project Gutenberg",
                        Action::Feed(online::GUT.into()),
                    ),
                    Item::new(
                        "Z-Library",
                        "Search or browse popular books",
                        Action::ZLibrary,
                    ),
                    Item::new("OPDS Catalog", "Open a feed URL", Action::Opds),
                ],
            );
            if bridge.is_some() {
                root.items
                    .push(Item::new("OPDS Bridge", "Search Z-Library", Action::Bridge));
            }
            (settings.downloads(&dir)?, bridge, vec![root])
        };
        let mut custom_theme = theme::CustomTheme::new(config.join("theme.json"));
        if settings.theme == theme::Theme::Custom {
            custom_theme.open();
        }
        let mut app = Self {
            standalone,
            browser: browser::Browser::default(),
            downloads,
            preview_theme: None,
            custom_theme,
            settings,
            monitor: folders::Monitor::default(),
            dir,
            books,
            covers: HashMap::new(),
            book_ids: Arc::default(),
            selected: 0,
            online: false,
            bridge,
            menus,
            reader: None,
            prompt: None,
            message: String::new(),
            cols: 1,
            width: 80,
            height: 10,
            job: None,
            previews: online::Covers::default(),
            art: Art::new(),
        };
        match argument {
            Some(path) if standalone => {
                let title = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                if let Ok((columns, _)) = crossterm::terminal::size() {
                    app.width = columns.saturating_sub(4) as usize;
                }
                app.read_temporary(&path, title)?;
            }
            Some(root) => app.watch(&root)?,
            None => {
                app.reindex();
                app.rebuild_browser();
            }
        }
        Ok(app)
    }

    fn read_temporary(&mut self, path: &Path, title: String) -> Result<()> {
        anyhow::ensure!(path.is_file(), "File not found: {}", path.display());
        anyhow::ensure!(
            books::supported(&ext(path)),
            "Unsupported file: {}",
            path.display()
        );
        let (title, content) = books::open(path, title)?;
        self.reader = Some(Reader::new(
            title,
            None,
            path.to_owned(),
            content,
            0,
            self.width,
            self.art.local_kitty,
        )?);
        Ok(())
    }

    fn menu(&self) -> &Menu {
        self.menus.last().unwrap()
    }

    fn menu_mut(&mut self) -> &mut Menu {
        self.menus.last_mut().unwrap()
    }

    fn library(&self) -> bool {
        !self.online
    }

    fn displayed_theme(&self) -> theme::Theme {
        self.preview_theme.unwrap_or(self.settings.theme)
    }

    fn start(&mut self, action: Action, title: String) {
        self.job = Some(online::Job::start(action, title, self.downloads.clone()));
    }

    fn download_path(&self, key: &str, kind: &str, title: &str) -> PathBuf {
        let suffix = format!("{:x}.{kind}", hash(key));
        if self.downloads == self.dir {
            return self.dir.join(suffix);
        }
        let name: String = title
            .chars()
            .take(50)
            .map(|c| {
                if c.is_control() || r#"\/:*?"<>|"#.contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        let name = name.trim_matches([' ', '.']);
        self.downloads.join(format!("{name} - {suffix}"))
    }

    fn finish(&mut self, response: Response) -> Result<()> {
        match response {
            Response::List(menu) => self.menus.push(menu),
            Response::Save(title, url, kind, data, read) => {
                let path = self.download_path(&url, &kind, &title);
                let new_file = !path.exists();
                if new_file {
                    data.persist_noclobber(&path)?;
                }
                self.open_download(&path, title, read, new_file)?;
            }
        }
        Ok(())
    }

    fn read_selected(&mut self) -> Result<()> {
        let Some(b) = self.books.get(self.selected) else {
            return Ok(());
        };
        let (title, content) = books::open(&b.path, b.title.clone())?;
        let mut reader = Reader::new(
            title,
            Some(self.selected),
            b.path.clone(),
            content,
            b.pos,
            self.width,
            self.art.local_kitty,
        )?;
        reader.bookmarks.clone_from(&b.bookmarks);
        self.reader = Some(reader);
        Ok(())
    }

    fn open_online(&mut self, save: bool) -> Result<()> {
        let menu = self.menu();
        let Some(&item) = menu.visible().get(menu.selected) else {
            return Ok(());
        };
        let mut action = item.action.clone();
        let title = item.name.clone();
        let prompt = match action {
            Action::Opds => Some(Prompt::Feed),
            Action::ZLibrary => Some(Prompt::DirectSearch),
            Action::Bridge => Some(Prompt::ZSearch),
            _ => None,
        };
        if let Some(prompt) = prompt {
            self.prompt = Some((prompt, String::new()));
            return Ok(());
        }
        if let Action::ZDownload { id, kind, read } = &mut action {
            // Reopening an edition must not consume another download.
            let key = format!("zlib:{id}");
            let mut path = self.download_path(&key, kind, &title);
            let legacy = self.dir.join(format!("{:x}.{kind}", hash(&key)));
            if !path.is_file() && legacy.is_file() {
                if save {
                    self.start(
                        Action::CopySaved {
                            path: legacy,
                            key,
                            kind: kind.clone(),
                        },
                        title,
                    );
                    return Ok(());
                }
                path = legacy;
            }
            if path.is_file() {
                return self.open_download(&path, title, !save, false);
            }
            *read = !save;
        } else if save && !matches!(action, Action::Download(..)) {
            return Ok(());
        }
        self.start(action, title);
        Ok(())
    }

    fn close(&mut self) -> Result<()> {
        if let Some(r) = &self.reader
            && let Some(i) = r.owner
            && self.books[i].pos != r.offset()
        {
            let old = std::mem::replace(&mut self.books[i].pos, r.offset());
            if let Err(error) = self.save() {
                self.books[i].pos = old;
                return Err(error);
            }
        }
        self.reader = None;
        Ok(())
    }

    fn run(&mut self, term: &mut ratatui::DefaultTerminal) -> Result<()> {
        'redraw: loop {
            self.art.begin();
            term.draw(|f| self.draw(f))?;
            self.art.flush()?;
            loop {
                if self.previews.poll() {
                    continue 'redraw;
                }
                let watch_theme =
                    self.preview_theme.is_some() || self.settings.theme == theme::Theme::Custom;
                if watch_theme
                    && self.custom_theme.timeout().is_zero()
                    && self.custom_theme.reload()
                {
                    continue 'redraw;
                }
                match self.poll_folders() {
                    Ok(true) => continue 'redraw,
                    Ok(false) => (),
                    Err(e) => {
                        self.message = format!("Refresh failed: {e:#}");
                        continue 'redraw;
                    }
                }
                let Some(job) = &mut self.job else {
                    let timeout = self
                        .folder_timeout()
                        .into_iter()
                        .chain(watch_theme.then(|| self.custom_theme.timeout()))
                        .chain(self.previews.timeout())
                        .min();
                    if let Some(timeout) = timeout
                        && !event::poll(timeout)?
                    {
                        continue;
                    }
                    break;
                };
                if let Some(result) = job.poll() {
                    self.job = None;
                    if let Err(e) = result.and_then(|r| self.finish(r)) {
                        self.message = format!("{e:#}")
                    }
                    continue 'redraw;
                }
                if event::poll(Duration::from_millis(90))? {
                    break;
                }
                // Animate only while an online request is running.
                continue 'redraw;
            }
            match event::read()? {
                Event::Key(k) if k.kind != KeyEventKind::Release => {
                    if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == Char('c') {
                        break;
                    }
                    match self.key(k.code) {
                        Ok(true) => break,
                        Err(e) => self.message = format!("{e:#}"),
                        _ => (),
                    }
                }
                Event::Paste(text) => {
                    if let Some((_, s)) = &mut self.prompt {
                        s.extend(text.chars().filter(|c| !c.is_control()))
                    }
                }
                _ => (),
            }
        }
        self.close()
    }
}

pub fn run() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().map(PathBuf::from);
    anyhow::ensure!(args.next().is_none(), "Usage: inkterm [FILE | DIRECTORY]");
    let mut app = App::load(path)?;
    let mut term = ratatui::init();
    let result = execute!(std::io::stdout(), event::EnableBracketedPaste)
        .map_err(anyhow::Error::from)
        .and_then(|_| app.run(&mut term));
    app.art.begin();
    let _ = app.art.flush();
    let _ = execute!(std::io::stdout(), event::DisableBracketedPaste);
    ratatui::restore();
    result
}

#[cfg(test)]
mod launch_tests {
    use super::*;

    #[test]
    fn legacy_roots_select_one_and_temporary_reading_preserves_saved_progress() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        let config = tmp.path().join("config");
        let roots = [tmp.path().join("First"), tmp.path().join("Second")];
        fs::create_dir(&data).unwrap();
        for root in &roots {
            fs::create_dir(root).unwrap();
            fs::write(root.join("book.txt"), "one\ntwo\nthree\nfour").unwrap();
        }
        let file = roots[0].join("book.txt");
        let library = data.join("library.json");
        let saved = serde_json::json!([{"path":file,"title":"First","pos":4,"bookmarks":[4]},
            {"path":roots[1].join("book.txt"),"title":"Second","pos":0}])
        .to_string();
        fs::write(&library, &saved).unwrap();
        fs::write(
            data.join("settings.json"),
            serde_json::json!({"folders":roots}).to_string(),
        )
        .unwrap();
        let mut temp = App::launch(data.clone(), config.clone(), Some(file.clone())).unwrap();
        let reader = temp.reader.as_mut().unwrap();
        reader.layout(40, 1, 1);
        assert_eq!(reader.offset(), 0);
        assert!(reader.bookmarks.is_empty());
        temp.key(Char('b')).unwrap();
        temp.close().unwrap();
        assert_eq!(fs::read_to_string(&library).unwrap(), saved);
        let mut app = App::load_from(data, config).unwrap();
        assert_eq!(app.book_ids.len(), 1);
        assert!(app.book_ids.contains_key(&file));
        app.key(event::KeyCode::Enter).unwrap();
        let reader = app.reader.unwrap();
        assert_eq!(reader.bookmarks, [4]);
        assert_eq!(reader.offset(), 4);
    }

    #[test]
    fn temporary_file_skips_library_and_keeps_bookmarks_in_memory() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let data = root.join("data");
        fs::create_dir(&data).unwrap();
        let library = data.join("library.json");
        fs::write(&library, "invalid json").unwrap();
        fs::write(
            data.join("settings.json"),
            serde_json::json!({"folders":[root],"theme":"Nord"}).to_string(),
        )
        .unwrap();
        let second = root.join("Part #2 with spaces.md");
        fs::write(&second, "Second").unwrap();
        let mut app = App::launch(data, root.join("config"), Some(second)).unwrap();
        assert_eq!(app.displayed_theme(), theme::Theme::Nord);
        assert!(app.reader.as_ref().unwrap().owner.is_none());
        assert!(!app.poll_folders().unwrap());
        assert!(app.folder_timeout().is_none());
        app.reader.as_mut().unwrap().layout(40, 20, 1);
        app.key(Char('b')).unwrap();
        assert_eq!(app.reader.as_ref().unwrap().bookmarks, [0]);
        assert!(app.key(event::KeyCode::Esc).unwrap());
        app.close().unwrap();
        assert_eq!(fs::read_to_string(library).unwrap(), "invalid json");
    }
}
