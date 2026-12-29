//! Keyboard shortcuts and prompt submission.

use super::{App, Prompt, theme};
use crate::{
    books::{self, ext},
    online::{self, Action},
};
use anyhow::{Context, Result, ensure};
use crossterm::event::KeyCode::{self, *};
use std::{
    fs,
    path::{Path, PathBuf},
};
impl App {
    fn submit(&mut self, p: Prompt, s: String) -> Result<()> {
        let value = s.trim();
        match p {
            Prompt::MoveFile | Prompt::NewFolder => self.organize(p, value)?,
            Prompt::Catalog => {
                ensure!(!value.is_empty(), "Enter a title or author");
                self.start(
                    Action::Search(value.into(), self.bridge.clone()),
                    String::new(),
                );
            }
            Prompt::ZSetup => {
                let base = online::zlibrary_url(value, "")?;
                fs::write(self.dir.join("zlibrary.url"), &base)?;
                if self.bridge.replace(base).is_none() {
                    self.menus[0].items.push(online::Item::new(
                        "OPDS Bridge",
                        "Search Z-Library",
                        Action::Bridge,
                    ));
                }
                self.prompt = Some((Prompt::ZSearch, String::new()));
            }
            Prompt::DirectSearch => self.start(Action::ZSearch(value.into(), 1), String::new()),
            Prompt::ZSearch => {
                let base = self
                    .bridge
                    .as_deref()
                    .context("Connect an OPDS bridge first")?;
                let url = online::zlibrary_url(base, value)?;
                self.start(Action::Feed(url), String::new());
            }
            Prompt::Filter if self.library() => {
                self.search_results(value)?;
            }
            Prompt::Filter => {
                let menu = self.menu_mut();
                menu.filter = value.into();
                menu.selected = 0;
            }
            Prompt::LibraryFolder => {
                ensure!(!value.is_empty(), "Enter a Library folder");
                let path = if let Some(rest) = value.strip_prefix("~/") {
                    dirs::home_dir().context("No home directory")?.join(rest)
                } else {
                    PathBuf::from(value)
                };
                self.watch(&path)?;
            }
            Prompt::Find => self.reader.as_mut().unwrap().find(s)?,
            Prompt::Search => {
                let mut url = url::Url::parse(online::GUT)?;
                url.query_pairs_mut().append_pair("query", value);
                self.start(Action::Feed(url.into()), s);
            }
            Prompt::Feed => self.start(Action::Feed(value.into()), s),
            Prompt::Url => {
                let url = url::Url::parse(value)?;
                let name = url
                    .path_segments()
                    .and_then(|mut xs| xs.next_back())
                    .context("No filename")?;
                let kind = ext(Path::new(name));
                ensure!(
                    books::supported(&kind),
                    "URL must end in a supported file extension"
                );
                self.start(Action::Download(value.into(), kind), name.into());
            }
        }
        Ok(())
    }

    pub(super) fn key(&mut self, k: KeyCode) -> Result<bool> {
        // A tiny terminal skips layout. Don't navigate with missing page offsets.
        if self.width == 0 && !matches!(k, Esc | Char('q')) {
            return Ok(false);
        }
        self.message.clear();
        if let Some((_, s)) = &mut self.prompt {
            match k {
                Esc => self.prompt = None,
                Enter => {
                    let (p, s) = self.prompt.take().unwrap();
                    self.submit(p, s)?
                }
                Char(c) => s.push(c),
                Backspace => {
                    s.pop();
                }
                _ => (),
            }
            return Ok(false);
        }
        if let Some(selected) = self.preview_theme {
            use theme::Theme;
            match k {
                Esc | Char('q') => self.preview_theme = None,
                Up | Left | Char('k' | 'T') | BackTab => {
                    self.preview_theme = Some(selected.cycle(true))
                }
                Down | Right | Char('j' | 't') | Tab => {
                    self.preview_theme = Some(selected.cycle(false))
                }
                Home | Char('g') => self.preview_theme = Theme::ALL.first().copied(),
                End | Char('G') => self.preview_theme = Theme::ALL.last().copied(),
                Enter => {
                    if selected == Theme::Custom {
                        self.custom_theme.reload();
                        if self.custom_theme.error.is_some() {
                            return Ok(false);
                        }
                    }
                    self.preview_theme = None;
                    let previous = std::mem::replace(&mut self.settings.theme, selected);
                    if let Err(e) = self.settings.save(&self.dir) {
                        self.settings.theme = previous;
                        return Err(e.context("Could not save theme to settings.json"));
                    }
                    if !self.reader.as_ref().is_some_and(|reader| reader.fullscreen) {
                        self.message = format!("Theme saved: {}", selected.name());
                    }
                }
                _ => (),
            }
            return Ok(false);
        }
        if k == Char('q') {
            return Ok(true);
        }
        if let Char('t' | 'T') = k {
            self.custom_theme.open();
            self.preview_theme = Some(self.settings.theme);
            return Ok(false);
        }
        if self.job.is_some() {
            if k == Esc {
                self.job = None;
                self.message = "Cancelled".into();
            }
            return Ok(false);
        }
        if let Some(r) = &mut self.reader {
            if (k == Char('b') && r.sidebar.is_none())
                || (matches!(k, Char('d') | Delete) && r.showing_bookmarks())
            {
                r.edit_bookmark();
                if let Some(i) = r.owner {
                    let previous =
                        std::mem::replace(&mut self.books[i].bookmarks, r.bookmarks.clone());
                    if let Err(error) =
                        super::library::save_json(&self.dir, "library.json", &self.books)
                    {
                        r.bookmarks.clone_from(&previous);
                        self.books[i].bookmarks = previous;
                        return Err(error);
                    }
                }
                return Ok(false);
            }
            if r.sidebar.is_some() {
                r.key(k)?;
                return Ok(false);
            }
            match k {
                Esc if r.fullscreen => r.fullscreen = false,
                Esc if self.standalone => return Ok(true),
                Esc => self.close()?,
                Char('/') if r.image.is_none() => self.prompt = Some((Prompt::Find, String::new())),
                _ => r.key(k)?,
            }
            return Ok(false);
        }
        let library = self.library();
        if library && self.folder_key(k)? {
            return Ok(false);
        }
        let prompt = match k {
            Char('a') if library => Some(Prompt::LibraryFolder),
            Char('/') if self.online && self.menus.len() == 1 => Some(Prompt::Catalog),
            Char('/') => Some(Prompt::Filter),
            Char('s') if self.online => Some(Prompt::Search),
            Char('z') if self.online => Some(Prompt::ZSetup),
            Char('Z') if self.online => Some(Prompt::DirectSearch),
            Char('u') if self.online => Some(Prompt::Url),
            Char('o') if self.online => Some(Prompt::Feed),
            _ => None,
        };
        if let Some(p) = prompt {
            self.prompt = Some((p, String::new()));
            return Ok(false);
        }
        match k {
            Tab | BackTab => self.online = !self.online,
            Char('r') if library => self.refresh(true),
            Esc | Backspace => {
                if !self.menu().filter.is_empty() {
                    let m = self.menu_mut();
                    m.filter.clear();
                    m.selected = 0;
                } else if self.online && self.menus.len() > 1 {
                    self.menus.pop();
                } else {
                    self.online = false;
                }
            }
            Enter => self.open_online(false)?,
            Char('d') if self.online => self.open_online(true)?,
            _ => {
                let height = self.height;
                let m = self.menu();
                let (n, i) = (m.visible().len(), m.selected);
                let last = n.saturating_sub(1);
                let next = match k {
                    Left | Char('h') => i.saturating_sub(1),
                    Right | Char('l') => i + 1,
                    Up | Char('k') => i.saturating_sub(1),
                    Down | Char('j') => i + 1,
                    PageDown => i + height,
                    PageUp => i.saturating_sub(height),
                    Home | Char('g') => 0,
                    End | Char('G') => last,
                    _ => i,
                }
                .min(last);
                self.menu_mut().selected = next;
            }
        }
        Ok(false)
    }
}
