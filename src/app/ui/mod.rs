//! Shared frame, prompts, library grid and catalog lists.

mod reader;
mod themes;

use super::{App, Prompt, hash, theme::Palette};
use crate::books::ext;
use ratatui::{
    prelude::*,
    widgets::{Block, BorderType, Paragraph, Wrap},
};
use reader::draw_reader;

fn row(area: Rect, y: u16) -> Rect {
    Rect::new(area.x, area.y + y, area.width, 1)
}

fn inset(area: Rect, x: u16, y: u16) -> Rect {
    area.inner(Margin::new(x, y))
}

fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

impl App {
    pub fn draw(&mut self, f: &mut Frame) {
        let area = f.area();
        if self.library() || self.reader.is_some() || area.width < 36 || area.height < 12 {
            self.previews.select(None);
        }
        let p = self.displayed_theme().palette(self.custom_theme.palette);
        f.render_widget(Block::new().bg(p.bg).fg(p.text), area);
        if area.width < 36 || area.height < 12 {
            self.width = 0;
            f.render_widget(
                Paragraph::new("Resize to at least 36 × 12").fg(p.highlight),
                area,
            );
            return;
        }
        let popup = self.preview_theme.map(|_| themes::bounds(area));
        self.art.overlay = popup;
        let fullscreen = self.reader.as_ref().is_some_and(|r| r.fullscreen);
        let show_footer = !fullscreen || self.prompt.is_some() || !self.message.is_empty();
        let gap = if fullscreen || self.reader.as_ref().is_some_and(|r| r.image.is_some()) {
            0
        } else {
            1
        };
        let [header, _, body, _, footer] = Layout::vertical([
            Constraint::Length(u16::from(!fullscreen)),
            Constraint::Length(gap),
            Constraint::Fill(1),
            Constraint::Length(gap),
            Constraint::Length(u16::from(show_footer)),
        ])
        .areas(area);
        if !fullscreen {
            self.header(f, header, p);
        }
        let body = if fullscreen { body } else { inset(body, 2, 0) };
        self.width = body.width as usize;
        let tips = if let Some(r) = &mut self.reader {
            draw_reader(f, &mut self.art, r, body, p)
        } else if self.library() {
            use super::browser::Entry;
            self.grid(f, body, p);
            match self.browser.location() {
                Entry::Root => {
                    "  Enter open   / search all   f folders   M move   a set folder   r refresh"
                }
                Entry::Disk(_) => {
                    "  Enter open   / search all   N folder   M move   r refresh   Esc back"
                }
                _ => "  Enter open   / search all   Esc back",
            }
            .into()
        } else {
            self.list(f, body, p);
            if self.menus.len() == 1 {
                "  / search   Enter browse   Z Z-Library   s books   z bridge   o OPDS   u URL"
                    .into()
            } else {
                "  Enter open/save   d save   / filter   Z Z-Library   Esc back   Tab library"
                    .into()
            }
        };
        if show_footer {
            self.footer(f, footer, p, tips);
        }
        if let Some(rect) = popup {
            self.draw_themes(f, rect, p);
        }
    }

    fn header(&self, f: &mut Frame, header: Rect, p: Palette) {
        let tab = |label: &'static str, on: bool| {
            if on {
                label.bg(p.accent).fg(p.on_accent).bold()
            } else {
                label.fg(p.muted)
            }
        };
        let mut head = vec!["  Inkterm   ".fg(p.accent).bold()];
        if let Some(r) = &self.reader {
            head.push(clean(&r.title).bold());
            if self.standalone {
                head.push(" · Temporary".fg(p.muted));
            }
        } else {
            head.extend([
                tab(" Library ", !self.online),
                "  ".into(),
                tab(" Online ", self.online),
            ]);
        }
        f.render_widget(Block::new().bg(p.panel), header);
        let [left, right] = Layout::horizontal([
            Constraint::Fill(1),
            Constraint::Length(if header.width >= 50 { 16 } else { 0 }),
        ])
        .areas(header);
        f.render_widget(Line::from(head), left);
        f.render_widget(
            Line::raw(format!("t · {} ", self.displayed_theme().name()))
                .right_aligned()
                .fg(p.muted),
            right,
        );
    }

    fn footer(&self, f: &mut Frame, footer: Rect, p: Palette, tips: String) {
        let (line, color) = if let Some((prompt, s)) = &self.prompt {
            let label = match prompt {
                Prompt::NewFolder => "New disk folder",
                Prompt::MoveFile => "Move file to directory",
                Prompt::LibraryFolder => "Set Library folder",
                Prompt::Feed => "OPDS feed URL",
                Prompt::Search => "Gutenberg search",
                Prompt::Url => "Download URL",
                Prompt::Find => "Find",
                Prompt::Catalog => "Search books",
                Prompt::ZSetup => "Z-Library OPDS bridge URL",
                Prompt::DirectSearch => "Z-Library (empty for popular)",
                Prompt::ZSearch => "Search Z-Library (empty to browse)",
                Prompt::Filter if self.library() => "Search all books and folders",
                Prompt::Filter => "Search",
            };
            let line = Line::raw(format!("  {label} › {s}▏"))
                .fg(p.accent)
                .bg(p.panel);
            // Ratatui truncates right-aligned lines from the left, preserving the cursor.
            let line = if line.width() > footer.width as usize {
                line.right_aligned()
            } else {
                line
            };
            f.render_widget(line, footer);
            return;
        } else if let Some(job) = &self.job {
            let frames = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
            let elapsed = job.started.elapsed();
            let frame = frames[(elapsed.as_millis() / 90) as usize % frames.len()];
            let [status, cancel] =
                Layout::horizontal([Constraint::Fill(1), Constraint::Length(12)]).areas(footer);
            let time = if footer.width >= 46 {
                format!("  {}s", elapsed.as_secs())
            } else {
                String::new()
            };
            f.render_widget(
                Line::from(vec![
                    format!(" {frame} ").fg(p.accent).bold(),
                    job.activity.fg(p.highlight),
                    time.fg(p.muted),
                ])
                .bg(p.panel),
                status,
            );
            f.render_widget(Line::raw(" Esc cancel ").fg(p.text).bg(p.panel), cancel);
            return;
        } else if !self.message.is_empty() {
            (format!("  {}", clean(&self.message)), p.highlight)
        } else {
            (tips, p.muted)
        };
        f.render_widget(Line::from(line).fg(color).bg(p.panel), footer);
    }

    fn grid(&mut self, f: &mut Frame, body: Rect, p: Palette) {
        use super::browser::{Entry, folder_name};
        let (query, preview) = match &self.prompt {
            Some((Prompt::Filter, s)) => (s.as_str(), true),
            _ => match self.browser.location() {
                Entry::Search(s) => (s.as_str(), false),
                _ => ("", false),
            },
        };
        let preview_ids = preview.then(|| self.search_library(query));
        let ids = preview_ids.as_deref().unwrap_or(&self.browser.rows);
        let count = ids.len();
        if count == 0 && !query.is_empty() {
            f.render_widget(
                Line::raw(format!("No matches for “{query}” · Esc clears search")).fg(p.highlight),
                body,
            );
            return;
        }
        if count == 0 {
            let empty = match self.browser.location() {
                Entry::Disk(path) => Some((folder_name(path), "No books or subfolders")),
                Entry::Folders => Some(("Folders".into(), "a  Set Library folder")),
                _ => None,
            };
            if let Some((heading, hint)) = empty {
                f.render_widget(Line::raw(clean(&heading)).bold().fg(p.accent), row(body, 0));
                f.render_widget(
                    Line::raw(hint).centered().fg(p.muted),
                    row(body, body.height / 2),
                );
                return;
            }
            let y = body.height / 2 - 2;
            for (i, s) in [
                "Your library is empty",
                "",
                "a   Set Library folder",
                "Tab   Browse online books",
            ]
            .iter()
            .enumerate()
            {
                f.render_widget(
                    Line::raw(*s)
                        .centered()
                        .fg(if i == 0 { p.accent } else { p.text }),
                    row(body, y + i as u16),
                );
            }
            return;
        }
        let selected = if preview { 0 } else { self.browser.selected };
        let [title, grid] =
            Layout::vertical([Constraint::Length(2), Constraint::Fill(1)]).areas(body);
        let counter = format!("{} / {count}", selected + 1);
        let [name, info] = Layout::horizontal([
            Constraint::Fill(1),
            Constraint::Length(
                (counter.len()
                    + if query.is_empty() {
                        0
                    } else {
                        query.chars().count() + 6
                    })
                .min(title.width as usize / 2) as u16,
            ),
        ])
        .areas(title);
        let heading = match &ids[selected] {
            Entry::Disk(path)
                if preview
                    || matches!(self.browser.location(), Entry::Folders | Entry::Search(_)) =>
            {
                path.display().to_string()
            }
            Entry::Disk(path) => folder_name(path),
            Entry::Book(path) => self.books[self.book_ids[path]].title.clone(),
            _ => unreachable!(),
        };
        let context = match self.browser.location() {
            _ if preview => None,
            Entry::Disk(path) => Some(folder_name(path)),
            Entry::Folders => Some("Folders".into()),
            _ => None,
        };
        let mut heading = Line::raw(clean(&heading)).bold();
        if let Some(context) = context {
            heading
                .spans
                .insert(0, format!("{} / ", clean(&context)).fg(p.accent));
        }
        f.render_widget(heading, name);
        f.render_widget(
            Line::from(vec![
                if query.is_empty() {
                    Span::raw("")
                } else {
                    format!("/{query}   ").fg(p.highlight)
                },
                counter.fg(p.accent),
            ])
            .right_aligned(),
            info,
        );
        let cols = (grid.width / 22).max(1);
        let rows = (grid.height / 14).max(1);
        self.cols = cols as usize;
        self.height = (cols * rows) as usize;
        let start = selected / self.height * self.height;
        let (w, h) = (grid.width / cols, grid.height / rows);
        let visible = &ids[start..ids.len().min(start + self.height)];
        self.covers.retain(|id, _| {
            visible
                .iter()
                .any(|item| matches!(item,Entry::Book(path) if self.book_ids.get(path)==Some(id)))
        });
        for (slot, entry) in visible.iter().enumerate() {
            let j = slot as u16;
            let rect = Rect::new(grid.x + j % cols * w, grid.y + j / cols * h, w - 1, h);
            let active = start + slot == selected;
            let border = if active { p.accent } else { p.border };
            let k = match entry {
                Entry::Book(path) => self.book_ids[path],
                _ => {
                    let (kind, label, total) = match entry {
                        Entry::Disk(path) => (
                            "Folder",
                            folder_name(path),
                            self.book_ids.keys().filter(|p| p.starts_with(path)).count(),
                        ),
                        _ => unreachable!(),
                    };
                    let mut block = Block::bordered()
                        .border_type(BorderType::Rounded)
                        .border_style(border)
                        .bg(p.panel)
                        .title(format!(" {kind} ").fg(if active { p.accent } else { p.muted }));
                    if total > 0 {
                        block = block.title_bottom(
                            format!(" {total} {} ", if total == 1 { "book" } else { "books" })
                                .fg(p.muted),
                        );
                    }
                    f.render_widget(block, rect);
                    let mut inner = inset(rect, 2, 1);
                    if inner.height >= 5 {
                        let y = (inner.height - 5) / 2;
                        for (i, line) in ["╭───╮     ", "│   ╰────╮", "│        │", "╰────────╯"]
                            .iter()
                            .enumerate()
                        {
                            f.render_widget(
                                Line::raw(*line).centered().fg(if active {
                                    p.accent
                                } else {
                                    p.muted
                                }),
                                row(inner, y + i as u16),
                            );
                        }
                        inner.y += y + 4;
                        inner.height -= y + 4;
                    }
                    f.render_widget(
                        Paragraph::new(clean(&label))
                            .centered()
                            .bold()
                            .fg(p.text)
                            .wrap(Wrap { trim: true }),
                        inner,
                    );
                    continue;
                }
            };
            let b = &self.books[k];
            let kind = ext(&b.path).to_uppercase();
            let label = &kind;
            let mut block = Block::bordered()
                .border_type(BorderType::Rounded)
                .border_style(border)
                .title(format!(" {label} ").fg(if active { p.accent } else { p.muted }));
            if b.pos > 0 {
                block = block.title_bottom(" resume ".fg(p.highlight))
            }
            f.render_widget(block, rect);
            let inner = inset(rect, 2, 1);
            let cover = self.covers.entry(k).or_insert_with(|| {
                image::open(self.dir.join(format!("{}.png", hash(&b.path))))
                    .ok()
                    .map(std::sync::Arc::new)
            });
            if let Some(img) = cover {
                let [cover, name] =
                    Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(inner);
                self.art.draw_cover(f, cover, img);
                f.render_widget(Line::raw(clean(&b.title)).left_aligned().fg(p.text), name);
            } else {
                let color = p.covers[k % 4];
                f.render_widget(Block::new().bg(color), inner);
                let y = inner.height / 4;
                let mut area = inset(inner, 1, 0);
                area.y += y;
                area.height -= y;
                f.render_widget(
                    Paragraph::new(clean(&b.title))
                        .bold()
                        .left_aligned()
                        .wrap(Wrap { trim: true }),
                    area,
                );
            }
        }
    }

    fn list(&mut self, f: &mut Frame, area: Rect, p: Palette) {
        let [title, body] =
            Layout::vertical([Constraint::Length(2), Constraint::Fill(1)]).areas(area);
        let menu = self.menus.last().unwrap();
        let preview = menu.items.iter().any(|item| {
            item.cover.is_some()
                || matches!(
                    item.action,
                    super::Action::ZDownload { .. } | super::Action::Download(..)
                )
        });
        let [body, panel] = if preview {
            let width = (body.width / 3).min(38).min(body.height.saturating_mul(2));
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(width)]).areas(body)
        } else {
            [body, Rect::default()]
        };
        let lines = if preview {
            if body.width < 72 { 3 } else { 2 }
        } else {
            1
        };
        self.height = (body.height / lines).max(1) as usize;
        let (query, selected) = match &self.prompt {
            Some((Prompt::Filter, s)) => (s, 0),
            _ => (&menu.filter, menu.selected),
        };
        let visible = menu.search(query);
        let current = visible.get(selected);
        let image = self
            .previews
            .select(current.and_then(|item| item.cover.as_deref()));
        if !panel.is_empty()
            && let Some(item) = current
        {
            let frame = Block::bordered()
                .border_type(BorderType::Rounded)
                .border_style(p.border);
            let inner = frame.inner(panel);
            f.render_widget(frame, panel);
            if let Some(img) = image {
                self.art.draw_cover(f, inner, &img);
            } else {
                f.render_widget(
                    Paragraph::new(clean(&item.name))
                        .centered()
                        .wrap(Wrap { trim: true })
                        .bg(p.covers[selected % 4])
                        .fg(p.text)
                        .bold(),
                    inner,
                );
            }
        }
        let filter = if query.is_empty() {
            String::new()
        } else {
            format!("  / {query}")
        };
        f.render_widget(
            Line::from(vec![
                clean(&menu.title).bold().fg(p.accent),
                filter.fg(p.highlight),
                format!("   {}", visible.len()).fg(p.muted),
            ]),
            title,
        );
        if visible.is_empty() {
            f.render_widget("No matches · Esc clears filter", body);
            return;
        }
        let start = selected / self.height * self.height;
        for (i, item) in visible.iter().skip(start).take(self.height).enumerate() {
            let active = i + start == selected;
            let r = Rect::new(body.x, body.y + i as u16 * lines, body.width, lines);
            let [name, detail] = if preview {
                [
                    row(r, 0),
                    Rect::new(r.x + 3, r.y + 1, r.width - 3, lines - 1),
                ]
            } else {
                Layout::horizontal([Constraint::Percentage(60), Constraint::Fill(1)]).areas(r)
            };
            if active {
                f.render_widget(Block::new().bg(p.panel), r)
            }
            let mark = if active { " › " } else { "   " };
            f.render_widget(
                Line::raw(format!("{mark}{}", clean(&item.name))).fg(if active {
                    p.accent
                } else {
                    p.text
                }),
                name,
            );
            let metadata =
                Paragraph::new(clean(&item.detail)).fg(if active { p.highlight } else { p.muted });
            f.render_widget(
                if preview {
                    metadata.wrap(Wrap { trim: true })
                } else {
                    metadata
                },
                detail,
            );
        }
    }
}
