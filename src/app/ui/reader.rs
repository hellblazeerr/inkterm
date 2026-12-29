//! Paginated text, page images and navigation panels.

use super::{Palette, clean, row};
use crate::{graphics::Art, reader::Reader};
use ratatui::{
    prelude::*,
    widgets::{Block, Paragraph, Wrap},
};
fn display(s: &str) -> std::borrow::Cow<'_, str> {
    if s.chars().any(char::is_control) {
        clean(&s.replace('\t', "    ")).into()
    } else {
        s.into()
    }
}

pub(super) fn draw_reader(
    f: &mut Frame,
    art: &mut Art,
    r: &mut Reader,
    body: Rect,
    p: Palette,
) -> String {
    let sidebar = r.sidebar.map(|_| (body.width / 3).clamp(16, 38));
    let mut area = body;
    let overlay = r.chapters.is_empty() && r.image.is_none() && r.figures.is_empty();
    if let Some(w) = sidebar
        && !r.showing_bookmarks()
        && !overlay
    {
        area.x += w + 2;
        area.width -= w + 2;
    }
    let columns = r.page_columns(area.width);
    let width = if columns == 2 {
        (area.width - 3) / 2
    } else {
        area.width
    };
    let width = if r.image.is_some() {
        width
    } else {
        width.min(92)
    };
    let height = area.height - 1;
    r.layout(width.into(), height.into(), columns);
    let panel = |f: &mut Frame, r: &Reader, selected: usize, w: u16| {
        let panel = Rect::new(body.x, body.y, w, body.height);
        f.render_widget(ratatui::widgets::Clear, panel);
        f.render_widget(Block::new().bg(p.panel).fg(p.text), panel);
        let title = if r.showing_bookmarks() {
            "Bookmarks"
        } else if r.chapters.is_empty() {
            "Pages"
        } else {
            "Chapters"
        };
        f.render_widget(
            Line::raw(format!(
                " {title}  {}/{}",
                (selected + 1).min(r.nav_len()),
                r.nav_len()
            ))
            .bold()
            .fg(p.highlight),
            row(panel, 0),
        );
        if r.showing_bookmarks() {
            let hint = if r.bookmarks.is_empty() {
                " No bookmarks yet. Press Esc, then b to add one."
            } else {
                " ↑↓ select   Enter jump   d delete   Esc close"
            };
            f.render_widget(
                Paragraph::new(hint).wrap(Wrap { trim: false }).fg(p.muted),
                Rect::new(panel.x, panel.y + 1, panel.width, 2),
            );
        }
        let top = if r.showing_bookmarks() { 3 } else { 2 };
        let rows = panel.height as usize - top;
        let start = selected
            .saturating_sub(rows / 2)
            .min(r.nav_len().saturating_sub(rows));
        for i in start..(start + rows).min(r.nav_len()) {
            let title = if r.showing_bookmarks() {
                let offset = r.bookmarks[i];
                let page = r.bookmark_page(offset);
                let mut label = format!("Page {}", page + 1);
                if r.image.is_none() {
                    let preview = r
                        .page_lines(page)
                        .map(|j| r.line(j))
                        .filter(|(at, s)| !s.trim().is_empty() && !r.figures.contains_key(at))
                        .min_by_key(|(at, _)| at.abs_diff(offset));
                    if let Some((_, s)) = preview {
                        label.push_str(&format!(" · {}", clean(s.trim())));
                    }
                }
                label
            } else {
                r.chapters.get(i).map_or_else(
                    || format!("Page {}", i + 1),
                    |(_, s)| {
                        // Some illustrated books prefix the chapter number with a caption.
                        let start = s.rfind("CHAPTER ").unwrap_or(0);
                        clean(&s[start..])
                    },
                )
            };
            let rect = row(panel, (i - start + top) as u16);
            if i == selected {
                f.render_widget(Block::new().bg(p.accent), rect);
                f.render_widget(
                    Line::raw(format!(" › {title}")).bold().fg(p.on_accent),
                    rect,
                );
            } else {
                f.render_widget(Line::raw(format!("   {title}")).fg(p.text), rect);
            }
        }
    };
    if let Some(selected) = r.sidebar
        && r.showing_bookmarks()
    {
        panel(f, r, selected, body.width);
        return String::new();
    }
    let start = r.page_index();
    let count = r.page_count();
    let left = area.x + (area.width - (width * columns as u16 + 3 * (columns - 1) as u16)) / 2;
    if columns == 2 {
        for y in 0..height {
            f.render_widget(
                "│".fg(p.border),
                Rect::new(left + width + 1, area.y + y, 1, 1),
            );
        }
    }
    for col in 0..columns {
        let page = start + col;
        if page >= count {
            break;
        }
        let rect = Rect::new(left + col as u16 * (width + 3), area.y, width, height);
        if r.image.is_some() {
            let (zoom, pan) = (r.zoom, r.pan);
            let fit_width = r.width_mode();
            let image = if col == 0 {
                Ok(r.image.as_ref().unwrap())
            } else {
                r.right_image()
            };
            match image {
                Ok(img) => art.draw_page(f, rect, img, zoom, pan, fit_width),
                Err(e) => {
                    f.render_widget(Paragraph::new(clean(&e.to_string())).fg(p.highlight), rect)
                }
            }
        } else {
            let mut y = 0;
            for i in r.page_lines(page) {
                let (at, s) = r.line(i);
                if let Some(figure) = r.figures.get(&at) {
                    let rows = r.line_height(at) as u16;
                    let slot = Rect::new(rect.x, rect.y + y, rect.width, rows);
                    if let Some(Some(img)) = r.visible_art.get(&at) {
                        art.draw_cover(f, slot, img);
                    } else {
                        f.render_widget(
                            Paragraph::new(clean(&figure.alt))
                                .wrap(Wrap { trim: true })
                                .fg(p.muted),
                            slot,
                        );
                    }
                    y += rows;
                    continue;
                }
                let style = if s.starts_with('#')
                    || r.chapters.binary_search_by_key(&at, |c| c.0).is_ok()
                {
                    Style::new().bold().fg(p.accent)
                } else if s.starts_with("    ") {
                    Style::new().fg(p.highlight)
                } else {
                    Style::new().fg(p.text)
                };
                let mut spans = vec![];
                let mut from = 0;
                for (range, active) in r.highlights(i) {
                    if from < range.start {
                        spans.push(Span::styled(display(&s[from..range.start]), style));
                    }
                    from = range.end;
                    let color = if active { p.accent } else { p.highlight };
                    spans.push(
                        Span::raw(display(&s[range]))
                            .bg(color)
                            .fg(p.on_accent)
                            .bold(),
                    );
                }
                spans.push(Span::styled(display(&s[from..]), style));
                f.render_widget(Line::from(spans), row(rect, y));
                y += 1;
            }
        }
        let marked = r.bookmarked(page);
        let marker = if marked { "★" } else { "—" };
        f.render_widget(
            Line::raw(format!("{marker} {} / {} —", page + 1, count))
                .centered()
                .fg(if marked { p.highlight } else { p.muted }),
            row(rect, height),
        );
    }
    if let (Some(selected), Some(w)) = (r.sidebar, sidebar) {
        panel(f, r, selected, w);
        return "  ↑↓ select   Enter jump   c / Esc close".into();
    }
    if r.fullscreen {
        return String::new();
    }
    if let Some(status) = r.search_status() {
        return format!(
            "  {status} matches   n next   N previous   / find   / Enter clear   Esc close"
        );
    }
    if r.width_mode() {
        return format!(
            "  Width {}%   f fullscreen   b mark   B bookmarks   ↑↓ scroll   n/N page   w fit page   +/- zoom   2 spread   Esc close",
            r.zoom
        );
    }
    let toggle = if r.pairing() {
        "2 single"
    } else if area.width < 65 {
        "widen for spread"
    } else {
        "2 spread"
    };
    let nav = if r.chapters.is_empty() {
        "pages"
    } else {
        "chapters"
    };
    let tools = if r.image.is_some() {
        format!("w width  +/- zoom {}%", r.zoom)
    } else {
        "/ find".into()
    };
    format!(
        "  f fullscreen   b mark   B bookmarks   c {nav}   {toggle}   n/N next/prev   {tools}   Esc close"
    )
}
