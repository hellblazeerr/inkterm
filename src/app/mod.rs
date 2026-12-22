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
    path::PathBuf,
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
    Import,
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
    browser: browser::Browser,
    dir: PathBuf,
    downloads: PathBuf,
    settings: folders::Settings,
    preview_theme: Option<theme::Theme>,
    custom_theme: theme::CustomTheme,
    monitor: folders::Monitor,
    books: Vec<Book>,
    covers: HashMap<usize, Option<std::sync::Arc<DynamicImage>>>,
    book_ids: HashMap<PathBuf, usize>,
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
    fn load() -> Result<Self> {
        let dir = app_dir(dirs::data_local_dir().context("No local data directory")?);
        let config = dirs::config_dir()
            .map(app_dir)
            .unwrap_or_else(|| dir.clone());
        Self::load_from(dir, config)
    }

    fn load_from(dir: PathBuf, config: PathBuf) -> Result<Self> {
        fs::create_dir_all(&dir)?;
        let path = dir.join("library.json");
        let mut books: Vec<Book> = if path.exists() {
            serde_json::from_slice(&fs::read(path)?)?
        } else {
            vec![]
        };
        let loaded = books.len();
        books.retain(|book| ext(&book.path) != "devdocs" && !folders::missing(&book.path));
        if books.len() != loaded {
            library::save_json(&dir, "library.json", &books)?;
        }
        let book_ids = books
            .iter()
            .enumerate()
            .map(|(i, b)| (b.path.clone(), i))
            .collect();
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
        let settings = folders::Settings::load(&dir)?;
        let downloads = settings.downloads(&dir)?;
        let mut custom_theme = theme::CustomTheme::new(config.join("theme.json"));
        if settings.theme == theme::Theme::Custom {
            custom_theme.open();
        }
        Ok(Self {
            browser: browser::Browser::default(),
            downloads,
            preview_theme: None,
            custom_theme,
            settings,
            monitor: folders::Monitor::default(),
            dir,
            books,
            covers: HashMap::new(),
            book_ids,
            selected: 0,
            online: false,
            bridge,
            menus: vec![root],
            reader: None,
            prompt: None,
            message: String::new(),
            cols: 1,
            width: 80,
            height: 10,
            job: None,
            previews: online::Covers::default(),
            art: Art::new(),
        })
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
                let initial = self.books.len();
                if let Err(e) = self.add(&path, Some(title)) {
                    if new_file {
                        let _ = fs::remove_file(path);
                    }
                    return Err(e);
                }
                if self.books.len() != initial {
                    self.save()?;
                    self.rebuild_browser();
                }
                if read {
                    return self.read_selected();
                }
                self.message = format!("Saved to Library · {}", self.books[self.selected].title);
            }
        }
        Ok(())
    }

    fn read_selected(&mut self) -> Result<()> {
        let Some(b) = self.books.get(self.selected) else {
            return Ok(());
        };
        let mut reader = Reader::new(
            b.title.clone(),
            Some(self.selected),
            b.path.clone(),
            books::open(&b.path)?,
            b.pos,
            self.width,
            self.art.local_kitty,
        )?;
        reader.bookmarks.clone_from(&b.bookmarks);
        self.reader = Some(reader);
        Ok(())
    }

    fn open(&mut self, save: bool) -> Result<()> {
        if self.library() {
            return self.read_selected();
        } else {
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
                    self.add(&path, Some(title))?;
                    self.rebuild_browser();
                    self.save()?;
                    if !save {
                        return self.read_selected();
                    }
                    self.message = "Already in Library".into();
                    return Ok(());
                }
                *read = !save;
            } else if save && !matches!(action, Action::Download(..)) {
                return Ok(());
            }
            self.start(action, title);
        }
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

impl App {
    fn launch(&mut self, paths: Vec<PathBuf>) -> Result<()> {
        let direct = matches!(paths.as_slice(), [path] if path.is_file());
        self.import(paths)?;
        if direct {
            if let Ok((columns, _)) = crossterm::terminal::size() {
                self.width = columns.saturating_sub(4) as usize;
            }
            self.read_selected()?;
            let path = &self.books[self.selected].path;
            if let Some(index) = self.browser.rows.iter().position(|entry| {
                matches!(entry, browser::Entry::Book(p) if p == path)
                    || matches!(entry, browser::Entry::Disk(p) if path.starts_with(p))
            }) {
                self.browser.selected = index;
            }
        }
        Ok(())
    }
}

pub fn run() -> Result<()> {
    let mut app = App::load()?;
    app.launch(std::env::args_os().skip(1).map(PathBuf::from).collect())?;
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
    fn one_file_opens_directly_and_multiple_paths_open_the_library() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let load = || App::load_from(root.join("data"), root.join("config")).unwrap();
        let first = root.join("First.txt");
        let second = root.join("Part #2 with spaces.md");
        fs::write(&first, "First").unwrap();
        fs::write(&second, "Second").unwrap();
        let mut app = load();
        app.launch(vec![first, second.clone()]).unwrap();
        assert!(app.reader.is_none());
        app.books[1].bookmarks.push(0);
        app.save().unwrap();

        let mut app = load();
        app.launch(vec![second]).unwrap();
        let reader = app.reader.as_ref().unwrap();
        assert_eq!(reader.owner, Some(1));
        assert_eq!(reader.bookmarks, [0]);
        assert_eq!(app.books.len(), 2);
        app.close().unwrap();
        assert_eq!(app.browser.selected, 1);
    }
}
