//! Live theme preview over the current library, catalog or reader.

use super::{App, Palette, clean, inset, row};
use crate::app::theme::Theme;
use ratatui::{
    prelude::*,
    widgets::{Block, BorderType, Clear},
};

pub(super) fn bounds(area: Rect) -> Rect {
    let width = area.width.saturating_sub(2).min(54);
    let height = area.height.min(15);
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

impl App {
    pub(super) fn draw_themes(&self, f: &mut Frame, area: Rect, p: Palette) {
        let selected = self.displayed_theme();
        let compact = area.height < 15;
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(p.accent)
            .bg(p.panel)
            .fg(p.text)
            .title(" Themes ".bold().fg(p.accent))
            .title(Line::raw(" Live preview ").fg(p.muted).right_aligned());
        f.render_widget(Clear, area);
        f.render_widget(block, area);
        let inner = inset(area, 2, 1);
        let top = u16::from(!compact);
        for (i, theme) in Theme::ALL.into_iter().enumerate() {
            let active = selected == theme;
            let colors = theme.palette(self.custom_theme.palette);
            let item = row(inner, top + i as u16);
            let (fg, bg) = if active {
                (p.on_accent, p.accent)
            } else {
                (p.text, p.panel)
            };
            f.render_widget(Block::new().bg(bg).fg(fg), item);
            let arrow = if active { "›" } else { " " };
            let check = if self.settings.theme == theme {
                " ✓"
            } else {
                ""
            };
            let name = format!(" {arrow} {}{check}", theme.name());
            f.render_widget(
                Line::raw(name).style(if active {
                    Style::new().bold()
                } else {
                    Style::new()
                }),
                item,
            );
            // Reset means terminal background for the first swatch, but
            // terminal foreground for text. Keep gaps off the selection bar.
            let gap = if item.width < 34 { "" } else { " " };
            let mut swatches = vec![Span::raw("  ").bg(colors.bg)];
            for color in [colors.border, colors.accent, colors.highlight, colors.text] {
                swatches.push(Span::raw(gap).bg(p.panel));
                swatches.push(Span::raw("██").fg(color).bg(p.panel));
            }
            f.render_widget(Line::from(swatches).right_aligned(), inset(item, 1, 0));
        }
        if !compact {
            f.render_widget(
                Line::raw("─".repeat(inner.width.into())).fg(p.border),
                row(inner, top + Theme::ALL.len() as u16),
            );
        }
        let note = match selected {
            Theme::Custom => {
                if let Some(error) = &self.custom_theme.error {
                    Line::raw(format!("theme.json: {}", clean(error))).fg(p.highlight)
                } else {
                    let path = self.custom_theme.path.to_string_lossy();
                    let path = dirs::home_dir()
                        .and_then(|home| self.custom_theme.path.strip_prefix(home).ok())
                        .map(|suffix| format!("~/{}", suffix.display()))
                        .unwrap_or_else(|| path.into_owned());
                    let line = Line::raw(format!("Edit {}", clean(&path))).fg(p.highlight);
                    if line.width() > inner.width as usize {
                        line.right_aligned()
                    } else {
                        line
                    }
                }
            }
            Theme::Translucent => Line::raw("Uses your terminal background").fg(p.highlight),
            _ => Line::raw(format!("✓ Current: {}", self.settings.theme.name())).fg(p.muted),
        };
        f.render_widget(note, row(inner, inner.height - 2));
        let help = if inner.width < 39 {
            "↑↓ move  Enter save  Esc back"
        } else {
            "↑↓ preview    Enter save    Esc cancel"
        };
        f.render_widget(
            Line::raw(help).centered().fg(p.accent),
            row(inner, inner.height - 1),
        );
    }
}
