//! Kitty image transfers, page placements and half-block rendering.

mod page;
pub use page::Page;

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, GenericImageView, imageops::FilterType};
use ratatui::{Frame, layout::Rect, style::Color};
use std::{
    borrow::Cow,
    env,
    io::{self, Write},
    rc::{Rc, Weak},
    sync::Arc,
};

// Keep decoded pages in Kitty. Scroll and zoom then only change the placement.
struct Texture {
    image: Weak<Page>,
    id: u32,
}

#[derive(Default)]
struct PageGraphics {
    textures: Vec<Texture>,
    visible: Vec<u32>,
    next: Vec<u32>,
    uploads: String,
    placements: String,
    previous: String,
}

impl PageGraphics {
    fn texture(&mut self, img: &Rc<Page>, path: &std::path::Path) -> u32 {
        let image = Rc::downgrade(img);
        if let Some(index) = self.textures.iter().position(|t| t.image.ptr_eq(&image)) {
            let texture = self.textures.remove(index);
            let id = texture.id;
            self.textures.push(texture);
            return id;
        }
        let id = if self.textures.len() == 4 {
            let old = self.textures.remove(0);
            self.uploads
                .push_str(&format!("\x1b_Ga=d,d=I,i={},q=2\x1b\\", old.id));
            old.id
        } else {
            0x54520001 + self.textures.len() as u32
        };
        let name = STANDARD.encode(path.as_os_str().as_encoded_bytes());
        self.uploads.push_str(&format!(
            "\x1b_Ga=t,t=f,f=24,i={id},s={},v={},q=2;{name}\x1b\\",
            img.dimensions().0,
            img.dimensions().1
        ));
        self.textures.push(Texture { image, id });
        id
    }

    fn flush(&mut self, out: &mut impl Write) -> io::Result<()> {
        if self.next.is_empty() {
            for texture in self.textures.drain(..) {
                write!(out, "\x1b_Ga=d,d=I,i={},q=2\x1b\\", texture.id)?;
            }
            self.visible.clear();
            self.previous.clear();
        } else if !self.uploads.is_empty() || self.placements != self.previous {
            out.write_all(self.uploads.as_bytes())?;
            for id in self.visible.drain(..) {
                write!(out, "\x1b_Ga=d,d=i,i={id},q=2\x1b\\")?;
            }
            write!(out, "\x1b7{}\x1b8", self.placements)?;
            std::mem::swap(&mut self.visible, &mut self.next);
            std::mem::swap(&mut self.previous, &mut self.placements);
        }
        self.next.clear();
        self.uploads.clear();
        self.placements.clear();
        Ok(())
    }
}

#[derive(Clone)]
struct Drawn {
    natural_area: Option<Rect>,
    image: std::sync::Weak<DynamicImage>,
    view: Viewport,
    cell: (u32, u32),
    command: Rc<String>,
}

pub struct Art {
    kitty: bool,
    pub local_kitty: bool,
    pages: PageGraphics,
    // Encoded Kitty payloads from the frame currently on screen.
    sent: Vec<Drawn>,
    frame: Vec<Drawn>,
    cell: (u32, u32),
    // Kitty paints over text cells. Suppress placements under modal dialogs.
    pub overlay: Option<Rect>,
}

impl Art {
    pub fn new() -> Self {
        let kitty = env::var("INKTERM_KITTY")
            .or_else(|_| env::var("TUIREAD_KITTY"))
            .map(|s| s != "0")
            .unwrap_or_else(|_| {
                if env::var_os("TMUX").is_some() || env::var_os("STY").is_some() {
                    return false;
                }
                env::var_os("KITTY_WINDOW_ID").is_some()
                    || env::var_os("WEZTERM_PANE").is_some()
                    || env::var("TERM").is_ok_and(|t| t.contains("kitty") || t.contains("ghostty"))
            });
        Self {
            kitty,
            local_kitty: kitty
                && env::var_os("KITTY_WINDOW_ID").is_some()
                && env::var_os("SSH_CONNECTION").is_none()
                && env::var_os("TMUX").is_none(),
            pages: PageGraphics::default(),
            sent: vec![],
            frame: vec![],
            cell: (9, 18),
            overlay: None,
        }
    }

    pub fn begin(&mut self) {
        self.frame.clear();
        self.overlay = None;
        if let Ok(s) = crossterm::terminal::window_size()
            && s.columns > 0
            && s.rows > 0
            && s.width >= s.columns
            && s.height >= s.rows
        {
            self.cell = ((s.width / s.columns) as u32, (s.height / s.rows) as u32);
        }
    }

    // Text-only frames leave placements alone. Image changes replace the whole set.
    pub fn flush(&mut self) -> io::Result<()> {
        if !self.kitty {
            return Ok(());
        }
        let mut out = io::stdout().lock();
        if self.frame.len() != self.sent.len()
            || self
                .frame
                .iter()
                .zip(&self.sent)
                .any(|(a, b)| !Rc::ptr_eq(&a.command, &b.command))
        {
            // A spread may contain a file-backed page and an inline fallback.
            // Never clear the cached page textures when replacing inline images.
            if self.local_kitty {
                for i in 0..self.sent.len() {
                    write!(out, "\x1b_Ga=d,d=I,i={},q=2\x1b\\", INLINE_BASE + i)?;
                }
            } else {
                out.write_all(b"\x1b_Ga=d,d=A,q=2\x1b\\")?;
            }
            out.write_all(b"\x1b7")?;
            for drawn in &self.frame {
                out.write_all(drawn.command.as_bytes())?;
            }
            out.write_all(b"\x1b8")?;
            std::mem::swap(&mut self.frame, &mut self.sent);
        }
        self.frame.clear();
        self.pages.flush(&mut out)?;
        out.flush()
    }

    pub fn draw_page(
        &mut self,
        f: &mut Frame,
        r: Rect,
        img: &Rc<Page>,
        zoom: u32,
        pan: (u32, u32),
        fit_width: bool,
    ) {
        if r.is_empty() || self.kitty && self.overlay.is_some_and(|area| area.intersects(r)) {
            return;
        }
        match img.as_ref() {
            Page::File { path, size } => {
                let id = self.pages.texture(img, path);
                let view = self.viewport(r, *size, zoom, pan, fit_width);
                let (x, y, w, h) = view.source;
                let Rect {
                    x: left,
                    y: top,
                    width: cols,
                    height: rows,
                } = view.target;
                self.pages.next.push(id);
                self.pages.placements.push_str(&format!(
                "\x1b[{};{}H\x1b_Ga=p,i={id},x={x},y={y},w={w},h={h},c={cols},r={rows},C=1,q=2\x1b\\",
                top+1,left+1
            ));
            }
            Page::Pixels(pixels) => {
                let view = self.viewport(r, pixels.dimensions(), zoom, pan, fit_width);
                self.render_image(f, r, pixels, view, false);
            }
        }
    }

    fn viewport(
        &self,
        r: Rect,
        (iw, ih): (u32, u32),
        zoom: u32,
        pan: (u32, u32),
        fit_width: bool,
    ) -> Viewport {
        let (cw, ch) = self.cell;
        let (w, h) = (r.width as u32 * cw, r.height as u32 * ch);
        let sx = w as f64 / iw as f64;
        let sy = h as f64 / ih as f64;
        let scale = if fit_width { sx } else { sx.min(sy) } * zoom as f64 / 100.;
        let sw = ((w as f64 / scale).round() as u32).clamp(1, iw);
        let sh = ((h as f64 / scale).round() as u32).clamp(1, ih);
        let x = (iw - sw) * pan.0 / 100;
        let y = (ih - sh) * pan.1 / 100;
        let cols = ((sw as f64 * scale / cw as f64).round() as u16).clamp(1, r.width);
        let rows = ((sh as f64 * scale / ch as f64).round() as u16).clamp(1, r.height);
        let left = r.x + (r.width - cols) / 2;
        let top = r.y + (r.height - rows) / 2;
        Viewport {
            source: (x, y, sw, sh),
            target: Rect::new(left, top, cols, rows),
        }
    }

    pub fn draw_cover(&mut self, f: &mut Frame, r: Rect, img: &Arc<DynamicImage>) {
        if r.is_empty() {
            return;
        }
        let view = self.viewport(r, img.dimensions(), 100, (50, 50), false);
        self.render_image(f, r, img, view, true);
    }

    fn render_image(
        &mut self,
        f: &mut Frame,
        r: Rect,
        img: &Arc<DynamicImage>,
        view: Viewport,
        natural: bool,
    ) {
        if r.is_empty() || self.kitty && self.overlay.is_some_and(|area| area.intersects(r)) {
            return;
        }
        let (cw, ch) = self.cell;
        let (w, h) = (r.width as u32 * cw, r.height as u32 * ch);
        let (x, y, sw, sh) = view.source;
        let Rect {
            x: left,
            y: top,
            width: cols,
            height: rows,
        } = view.target;
        // Compare identity, not sampled pixels: many scans share blank margins.
        if self.kitty
            && let Some(last) = self.sent.get(self.frame.len())
            && last.view == view
            && last.natural_area == natural.then_some(r)
            && last.cell == self.cell
            && last.image.ptr_eq(&Arc::downgrade(img))
        {
            self.frame.push(last.clone());
            return;
        }
        let crop = if sw == img.width() && sh == img.height() {
            Cow::Borrowed(img.as_ref())
        } else {
            Cow::Owned(img.crop_imm(x, y, sw, sh))
        };
        if self.kitty {
            // Let Kitty display covers at native pixel size. Specifying both
            // rows and columns stretches them to the nearest cell boundary.
            let scaled = if natural {
                Cow::Owned(crop.resize(w, h, FilterType::Triangle))
            } else if sw > w || sh > h {
                Cow::Owned(crop.thumbnail(w, h))
            } else {
                crop
            };
            let rgb = scaled
                .as_rgb8()
                .map_or_else(|| Cow::Owned(scaled.to_rgb8()), Cow::Borrowed);
            let mut png = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut png, rgb.width(), rgb.height());
                encoder.set_color(png::ColorType::Rgb);
                encoder.set_depth(png::BitDepth::Eight);
                encoder.set_compression(png::Compression::Fast);
                let mut writer = encoder
                    .write_header()
                    .expect("PNG header fits in memory buffer");
                writer
                    .write_image_data(rgb.as_raw())
                    .expect("PNG frame fits in memory buffer");
            }
            let id = if self.local_kitty {
                format!("i={},", INLINE_BASE + self.frame.len())
            } else {
                String::new()
            };
            let (left, top, placement) = if natural {
                let dx = (w - rgb.width()) / 2;
                let dy = (h - rgb.height()) / 2;
                (
                    r.x + (dx / cw) as u16,
                    r.y + (dy / ch) as u16,
                    format!("X={},Y={}", dx % cw, dy % ch),
                )
            } else {
                (left, top, format!("c={cols},r={rows}"))
            };
            let mut command = format!(
                "\x1b[{};{}H\x1b_Ga=T,f=100,{id}s={},v={},{placement},C=1,q=2,",
                top + 1,
                left + 1,
                rgb.width(),
                rgb.height()
            );
            let mut chunks = png.chunks(3072).peekable();
            while let Some(chunk) = chunks.next() {
                let more = chunks.peek().is_some();
                command.push_str(if more { "m=1;" } else { "m=0;" });
                STANDARD.encode_string(chunk, &mut command);
                command.push_str("\x1b\\");
                if more {
                    command.push_str("\x1b_Gq=2,");
                }
            }
            self.frame.push(Drawn {
                natural_area: natural.then_some(r),
                image: Arc::downgrade(img),
                view,
                cell: self.cell,
                command: Rc::new(command),
            });
        } else {
            let rgb = crop
                .resize_exact(cols.into(), rows as u32 * 2, FilterType::Triangle)
                .to_rgb8();
            for j in 0..rows {
                for i in 0..cols {
                    let color = |dy| {
                        let [r, g, b] = rgb.get_pixel(i.into(), j as u32 * 2 + dy).0;
                        Color::Rgb(r, g, b)
                    };
                    f.buffer_mut()[(left + i, top + j)]
                        .set_char('▀')
                        .set_fg(color(0))
                        .set_bg(color(1));
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Viewport {
    source: (u32, u32, u32, u32),
    target: Rect,
}

const INLINE_BASE: usize = 0x54530001;

#[cfg(test)]
mod tests;
