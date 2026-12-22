//! Application themes and color palettes.

use anyhow::{Context, Result};
use ratatui::style::Color;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Default, Deserialize, Serialize, Debug, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Midnight,
    Mocha,
    Nord,
    Sepia,
    Paper,
    #[serde(rename = "AMOLED")]
    Amoled,
    Translucent,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Palette {
    pub bg: Color,
    pub on_accent: Color,
    pub panel: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub highlight: Color,
    pub border: Color,
    pub covers: [Color; 4],
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            bg: rgb(0x141923),
            panel: rgb(0x202837),
            text: rgb(0xf1f3f9),
            muted: rgb(0xabb9ce),
            accent: rgb(0xffab91),
            on_accent: rgb(0x231818),
            highlight: rgb(0x8cdbff),
            border: rgb(0x52627b),
            covers: [0x413552, 0x294858, 0x50363e, 0x314d45].map(rgb),
        }
    }
}

pub struct CustomTheme {
    pub path: PathBuf,
    pub palette: Palette,
    pub error: Option<String>,
    next: Instant,
}

impl CustomTheme {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            palette: Palette::default(),
            error: None,
            next: Instant::now(),
        }
    }

    // Create an editable starter once. Never replace an existing user file.
    pub fn open(&mut self) {
        if !self.path.exists() {
            let create = || -> Result<()> {
                let parent = self.path.parent().context("No config directory")?;
                fs::create_dir_all(parent)?;
                let mut file = tempfile::NamedTempFile::new_in(parent)?;
                serde_json::to_writer_pretty(&mut file, &Palette::default())?;
                file.persist_noclobber(&self.path)?;
                Ok(())
            };
            if let Err(e) = create()
                && !self.path.exists()
            {
                self.error = Some(e.to_string());
                return;
            }
        }
        self.reload();
    }

    pub fn timeout(&self) -> Duration {
        self.next.saturating_duration_since(Instant::now())
    }

    pub fn reload(&mut self) -> bool {
        self.next = Instant::now() + Duration::from_millis(500);
        let old = (self.palette, self.error.take());
        let read = || -> Result<Palette> { Ok(serde_json::from_slice(&fs::read(&self.path)?)?) };
        match read() {
            Ok(colors) => self.palette = colors,
            Err(e) => self.error = Some(e.to_string()),
        }
        self.palette != old.0 || self.error != old.1
    }
}

fn rgb(n: u32) -> Color {
    Color::Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}

impl Theme {
    pub const ALL: [Self; 8] = [
        Self::Midnight,
        Self::Mocha,
        Self::Nord,
        Self::Sepia,
        Self::Paper,
        Self::Amoled,
        Self::Translucent,
        Self::Custom,
    ];

    pub fn cycle(self, back: bool) -> Self {
        let all = Self::ALL;
        let step = if back { all.len() - 1 } else { 1 };
        all[(self as usize + step) % all.len()]
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Midnight => "Midnight",
            Self::Mocha => "Mocha",
            Self::Nord => "Nord",
            Self::Sepia => "Sepia",
            Self::Paper => "Paper",
            Self::Amoled => "AMOLED",
            Self::Translucent => "Translucent",
            Self::Custom => "Custom",
        }
    }

    pub fn palette(self, custom: Palette) -> Palette {
        let (colors, covers) = match self {
            Self::Custom => return custom,
            Self::Translucent => {
                return Palette {
                    bg: Color::Reset,
                    panel: Color::Reset,
                    on_accent: rgb(0x21162f),
                    text: rgb(0xf6f1ff),
                    muted: rgb(0xc9badd),
                    accent: rgb(0xd4afff),
                    highlight: rgb(0xffa8cb),
                    border: rgb(0x9076af),
                    covers: [Color::Reset; 4],
                };
            }
            Self::Midnight => (
                [
                    0x13161f, 0x1f2431, 0xe5e9f1, 0x99a5bb, 0x69dfc1, 0xf9c178, 0x3c475a,
                ],
                [0x374469, 0x2c5353, 0x5e4155, 0x614b36],
            ),
            Self::Mocha => (
                [
                    0x1e1e2e, 0x313244, 0xcdd6f4, 0xa6adc8, 0xcba6f7, 0xfab387, 0x585b70,
                ],
                [0x45385e, 0x394566, 0x523748, 0x344c4c],
            ),
            Self::Nord => (
                [
                    0x2e3440, 0x3b4252, 0xeceff4, 0xc1cbdb, 0x88c0d0, 0xebcb8b, 0x616e88,
                ],
                [0x425875, 0x395c62, 0x554460, 0x534c45],
            ),
            Self::Sepia => (
                [
                    0xf4e8cf, 0xe7d7b8, 0x382c21, 0x68533e, 0x80421e, 0x356251, 0xb39974,
                ],
                [0xdec39a, 0xcad3b8, 0xe8c7b6, 0xd9cbbd],
            ),
            Self::Paper => (
                [
                    0xf8f9fc, 0xe6eaf1, 0x202939, 0x53637b, 0x1855a0, 0x95305a, 0xacb7ca,
                ],
                [0xc8daf2, 0xc6e5d9, 0xe2d5ed, 0xf4dcc6],
            ),
            Self::Amoled => {
                // Kitty applies opacity to colors matching its default background.
                let black = if std::env::var_os("KITTY_WINDOW_ID").is_some()
                    || std::env::var("TERM").is_ok_and(|term| term.contains("kitty"))
                {
                    0x010101
                } else {
                    0x000000
                };
                (
                    [
                        black, 0x0c0c0e, 0xeaeaec, 0xa3a3ad, 0x64e5ff, 0xffce75, 0x414148,
                    ],
                    [0x101921, 0x0c1c18, 0x1b1321, 0x1e1810],
                )
            }
        };
        let [bg, panel, text, muted, accent, highlight, border] = colors.map(rgb);
        Palette {
            bg,
            on_accent: bg,
            panel,
            text,
            muted,
            accent,
            highlight,
            border,
            covers: covers.map(rgb),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crossterm::event::KeyCode::{Char, Down, Enter, Esc, Home};

    #[test]
    fn every_theme_survives_restart_and_cancel_keeps_the_saved_choice() {
        let temp = tempfile::tempdir().unwrap();
        let load = || App::load_from(temp.path().join("data"), temp.path().join("config")).unwrap();
        let mut app = load();
        for (index, theme) in Theme::ALL.into_iter().enumerate() {
            app.key(Char('t')).unwrap();
            app.key(Home).unwrap();
            for _ in 0..index {
                app.key(Down).unwrap();
            }
            assert_eq!(app.displayed_theme(), theme);
            app.key(Enter).unwrap();
            app = load();
            assert_eq!(app.displayed_theme(), theme);
            app.key(Char('t')).unwrap();
            app.key(Down).unwrap();
            app.key(Esc).unwrap();
            assert_eq!(app.displayed_theme(), theme);
            assert_eq!(load().displayed_theme(), theme);
        }
    }

    #[test]
    fn failed_theme_save_restores_previous_palette() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = App::load_from(temp.path().join("data"), temp.path().join("config")).unwrap();
        let original = app.displayed_theme();
        fs::create_dir(app.dir.join("settings.json")).unwrap();
        app.key(Char('t')).unwrap();
        app.key(Down).unwrap();
        assert!(app.key(Enter).is_err());
        assert_eq!(app.displayed_theme(), original);
        assert!(app.preview_theme.is_none());
    }

    #[test]
    fn custom_palette_preserves_user_edits_and_recovers_after_invalid_json() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("inkterm/theme.json");
        let mut theme = CustomTheme::new(path.clone());
        theme.open();
        assert_eq!(
            serde_json::from_slice::<Palette>(&fs::read(&path).unwrap()).unwrap(),
            Palette::default()
        );

        let custom = r##"{"accent":"#12AB34","bg":"Reset"}"##;
        fs::write(&path, custom).unwrap();
        theme.open();
        assert_eq!(fs::read_to_string(&path).unwrap(), custom);
        assert_eq!(theme.palette.accent, rgb(0x12ab34));
        assert_eq!(theme.palette.bg, Color::Reset);
        assert_eq!(theme.palette.text, Palette::default().text);
        let valid = theme.palette;
        for bad in ["{", r#"{"accent":"invalid"}"#, r#"{"acccent":"blue"}"#] {
            fs::write(&path, bad).unwrap();
            theme.reload();
            assert!(theme.error.is_some());
            assert_eq!(theme.palette, valid);
        }
        fs::write(&path, "{}").unwrap();
        assert!(theme.reload());
        assert!(theme.error.is_none());
        assert_eq!(theme.palette, Palette::default());
        assert!(!theme.reload());
    }
}
