//! Reading state and navigation. Text positions use source byte offsets;
//! PDF and comic positions use zero-based page indices.

mod pages;
#[cfg(test)]
mod tests;
mod text;

use crate::{
    books::{self, Content},
    graphics::Page,
};
use anyhow::Result;
use crossterm::event::KeyCode::{self, *};
use image::DynamicImage;
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    rc::Rc,
    sync::mpsc,
};

pub struct Reader {
    pub title: String,
    pub owner: Option<usize>,
    pub pos: usize,
    // Byte ranges into the original text, including the offsets used by Find and resume.
    lines: Vec<(usize, usize)>,
    pub image: Option<Rc<Page>>,
    second: Option<Result<Rc<Page>>>,
    local_kitty: bool,
    // Recently decoded comic/PDF pages plus pages loading on background threads.
    pages: HashMap<usize, Rc<Page>>,
    page_order: VecDeque<usize>,
    pending: HashMap<usize, mpsc::Receiver<Result<Page>>>,
    workers: Vec<std::thread::JoinHandle<()>>,
    pub figures: books::Figures,
    pub visible_art: HashMap<usize, Option<std::sync::Arc<DynamicImage>>>,
    pub chapters: Vec<(usize, String)>,
    pub sidebar: Option<usize>,
    pub bookmarks: Vec<usize>,
    bookmark_panel: bool,
    pub spread: bool,
    pub fullscreen: bool,
    pub columns: usize,
    starts: Vec<usize>,
    anchor: usize,
    pub zoom: u32,
    fit_width: Option<bool>,
    comic: Option<ComicLayout>,
    pub pan: (u32, u32),
    pub height: usize,
    content: Content,
    path: PathBuf,
    width: usize,
    matches: Vec<std::ops::Range<usize>>,
    active: Option<usize>,
}

#[derive(Default)]
struct ComicLayout {
    pairing: bool,
    backwards: bool,
    // Remember where each spread began, including odd portrait runs before a wide page.
    previous: std::collections::HashMap<usize, usize>,
}

fn portrait(image: &Page) -> bool {
    let (w, h) = image.dimensions();
    h > w
}

impl Reader {
    pub fn new(
        title: String,
        owner: Option<usize>,
        path: PathBuf,
        content: Content,
        offset: usize,
        width: usize,
        local_kitty: bool,
    ) -> Result<Self> {
        let mut figures = books::Figures::new();
        let (content, chapters) = match content {
            Content::Indexed(text, mut toc, images) => {
                figures = images;
                if toc.is_empty() {
                    toc = books::headings(&text);
                }
                (Content::Text(text), toc)
            }
            Content::Text(text) => {
                let toc = books::headings(&text);
                (Content::Text(text), toc)
            }
            Content::Pages(names) => {
                let toc = if books::ext(&path) == "pdf" {
                    books::pdf_outline(&path, names.len()).unwrap_or_default()
                } else {
                    vec![]
                };
                (Content::Pages(names), toc)
            }
        };
        let comic = matches!(books::ext(&path).as_str(), "cbr" | "cbz").then(ComicLayout::default);
        let mut r = Self {
            title,
            owner,
            path,
            content,
            pos: 0,
            lines: vec![],
            image: None,
            second: None,
            local_kitty,
            pages: HashMap::new(),
            page_order: VecDeque::new(),
            pending: HashMap::new(),
            workers: Vec::new(),
            figures,
            visible_art: Default::default(),
            chapters,
            sidebar: None,
            bookmarks: vec![],
            bookmark_panel: false,
            spread: width >= 100,
            fullscreen: false,
            columns: 1,
            starts: vec![],
            anchor: offset,
            zoom: 100,
            fit_width: None,
            comic,
            pan: (50, 0),
            width: 0,
            height: 1,
            matches: vec![],
            active: None,
        };
        if let Content::Pages(names) = &r.content {
            r.turn(offset.min(names.len() - 1))?;
        }
        Ok(r)
    }

    pub fn offset(&self) -> usize {
        self.anchor
    }

    pub fn len(&self) -> usize {
        match &self.content {
            Content::Pages(names) => names.len(),
            Content::Indexed(..) => unreachable!(),
            _ => self.lines.len(),
        }
    }

    pub fn showing_bookmarks(&self) -> bool {
        self.bookmark_panel && self.sidebar.is_some()
    }

    fn page_offset(&self, page: usize) -> usize {
        if self.image.is_some() {
            page
        } else {
            self.lines.get(self.starts[page]).map_or(0, |l| l.0)
        }
    }

    pub fn bookmark_page(&self, offset: usize) -> usize {
        if self.image.is_some() {
            offset.min(self.page_count() - 1)
        } else {
            self.starts
                .partition_point(|&i| self.lines.get(i).is_some_and(|l| l.0 <= offset))
                .saturating_sub(1)
        }
    }

    fn bookmark_index(&self, page: usize) -> usize {
        self.bookmarks
            .partition_point(|&at| at < self.page_offset(page))
    }

    pub fn bookmarked(&self, page: usize) -> bool {
        self.bookmarks
            .get(self.bookmark_index(page))
            .is_some_and(|&at| self.bookmark_page(at) == page)
    }

    pub fn edit_bookmark(&mut self) {
        if let Some(i) = self.sidebar {
            if self.showing_bookmarks() && i < self.bookmarks.len() {
                self.bookmarks.remove(i);
                self.sidebar = Some(i.min(self.bookmarks.len().saturating_sub(1)));
            }
            return;
        }
        let page = self.page_index();
        let i = self.bookmark_index(page);
        if self.bookmarked(page) {
            self.bookmarks.remove(i);
        } else {
            self.bookmarks.insert(i, self.page_offset(page));
        }
    }

    pub fn nav_len(&self) -> usize {
        if self.showing_bookmarks() {
            self.bookmarks.len()
        } else if self.chapters.is_empty() {
            self.page_count()
        } else {
            self.chapters.len()
        }
    }

    fn turn(&mut self, n: usize) -> Result<()> {
        if matches!(self.content, Content::Pages(_)) {
            if self.comic.is_some() && self.spread {
                self.prefetch(n + 1);
            }
            let next = self.cached_page(n)?;
            if let Some(comic) = &mut self.comic {
                comic.backwards = n < self.pos && self.image.is_some();
                self.fit_width = None;
                self.zoom = 100;
            }
            self.image = Some(next);
            self.second = None;
            self.pan = (50, 0);
        }
        self.pos = n;
        self.active = None;
        self.anchor = self.lines.get(n).map_or(n, |l| l.0);
        if self.image.is_some() && self.comic.is_none() {
            self.prefetch_neighbors();
        }
        Ok(())
    }

    pub fn key(&mut self, key: KeyCode) -> Result<()> {
        if matches!(key, Char('f') | F(11)) {
            self.fullscreen = !self.fullscreen;
            return Ok(());
        }
        let img = self.image.is_some();
        if matches!(key, Char('c' | 'B')) {
            let bookmarks = key == Char('B');
            self.sidebar = if self.sidebar.is_some() && self.bookmark_panel == bookmarks {
                None
            } else if bookmarks {
                Some(
                    self.bookmark_index(self.page_index())
                        .min(self.bookmarks.len().saturating_sub(1)),
                )
            } else if self.chapters.is_empty() {
                Some(self.page_index())
            } else {
                Some(
                    self.chapters
                        .partition_point(|c| c.0 <= self.anchor)
                        .saturating_sub(1),
                )
            };
            self.bookmark_panel = bookmarks;
            return Ok(());
        }
        let key = match key {
            Char('n' | 'N') if self.sidebar.is_none() && !self.matches.is_empty() => {
                self.seek_match(key == Char('N'));
                return Ok(());
            }
            Char('n') => PageDown,
            Char('N') => PageUp,
            other => other,
        };
        if let Some(i) = self.sidebar {
            let last = self.nav_len().saturating_sub(1);
            let step = self.height.saturating_sub(2).max(1);
            self.sidebar = match key {
                Esc => None,
                Enter if self.showing_bookmarks() => {
                    if let Some(&offset) = self.bookmarks.get(i) {
                        if img {
                            self.turn(self.bookmark_page(offset))?;
                        } else {
                            self.turn(
                                self.lines
                                    .partition_point(|l| l.0 <= offset)
                                    .saturating_sub(1),
                            )?;
                            self.anchor = offset;
                        }
                    }
                    None
                }
                Enter => {
                    let target = if img {
                        self.chapters.get(i).map_or(i, |entry| entry.0)
                    } else if let Some((offset, _)) = self.chapters.get(i) {
                        self.lines
                            .partition_point(|l| l.0 <= *offset)
                            .saturating_sub(1)
                    } else {
                        self.starts[i]
                    };
                    self.turn(target)?;
                    None
                }
                Up | Char('k') => Some(i.saturating_sub(1)),
                Down | Char('j') => Some((i + 1).min(last)),
                PageUp => Some(i.saturating_sub(step)),
                PageDown => Some((i + step).min(last)),
                Home | Char('g') => Some(0),
                End | Char('G') => Some(last),
                _ => Some(i),
            };
            return Ok(());
        }
        let page = self.page_index();
        let count = self.page_count();
        let step = self.columns;
        let next = match key {
            Char('2') => {
                self.spread = !self.spread;
                if self.comic.is_some() {
                    self.reset_comic_view();
                }
                return Ok(());
            }
            Char('1') => {
                self.spread = false;
                if self.comic.is_some() {
                    self.reset_comic_view();
                }
                return Ok(());
            }
            Char('w') if img => {
                self.fit_width = Some(!self.width_mode());
                self.spread = false;
                self.pan = (50, 0);
                self.zoom = 100;
                return Ok(());
            }
            Char('+') | Char('=') if img => {
                self.zoom = (self.zoom + 25).min(500);
                return Ok(());
            }
            Char('-') if img => {
                let minimum = if self.width_mode() { 25 } else { 100 };
                self.zoom = self.zoom.saturating_sub(25).max(minimum);
                return Ok(());
            }
            Char('0') if img => {
                self.zoom = 100;
                self.fit_width = Some(false);
                self.pan = (50, 0);
                return Ok(());
            }
            Up | Char('k') if self.zoom > 100 || self.width_mode() => {
                self.pan.1 = self.pan.1.saturating_sub(10);
                return Ok(());
            }
            Down | Char('j') if self.zoom > 100 || self.width_mode() => {
                self.pan.1 = (self.pan.1 + 10).min(100);
                return Ok(());
            }
            Left | Char('h') if self.zoom > 100 => {
                self.pan.0 = self.pan.0.saturating_sub(10);
                return Ok(());
            }
            Right | Char('l') if self.zoom > 100 => {
                self.pan.0 = (self.pan.0 + 10).min(100);
                return Ok(());
            }
            Up | Char('k') | Left | Char('h') | PageUp
                if self.comic.is_some() && self.pairing() =>
            {
                self.previous_spread(page)
            }
            Up | Char('k') | Left | Char('h') | PageUp => page.saturating_sub(step),
            Down | Char('j') | Right | Char('l' | ' ') | PageDown if page + step < count => {
                page + step
            }
            Home | Char('g') => 0,
            End | Char('G') if self.comic.is_some() && self.pairing() => {
                self.previous_spread(count)
            }
            End | Char('G') => (count - 1) / step * step,
            _ => return Ok(()),
        };
        if next != page {
            self.turn(if img { next } else { self.starts[next] })?;
        }
        Ok(())
    }

    fn reset_comic_view(&mut self) {
        self.fit_width = None;
        self.pan = (50, 0);
        self.zoom = 100;
    }
}
