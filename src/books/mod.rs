//! Document format dispatch, shared archive helpers and library metadata.

mod epub;
mod fb2;
mod pages;

use anyhow::{Context, Result, ensure};
use pages::pages;
pub use pages::{page, pdf_outline};
use roxmltree::Document;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};
use zip::ZipArchive;

#[derive(Serialize, Deserialize, Clone)]
pub struct Book {
    pub path: PathBuf,
    pub title: String,
    pub pos: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bookmarks: Vec<usize>,
}

pub fn ext(p: &Path) -> String {
    let extension = p
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    if extension == "zip"
        && p.file_stem()
            .and_then(|s| Path::new(s).extension())
            .is_some_and(|s| s.eq_ignore_ascii_case("fb2"))
    {
        return "fb2.zip".into();
    }
    extension
}

pub fn supported(s: &str) -> bool {
    matches!(
        s,
        "pdf"
            | "epub"
            | "fb2"
            | "fb2.zip"
            | "docx"
            | "cbz"
            | "cbr"
            | "txt"
            | "md"
            | "markdown"
            | "html"
            | "htm"
            | "rs"
            | "py"
            | "js"
            | "json"
            | "log"
    )
}

pub type Figures = std::collections::BTreeMap<usize, Figure>;

#[derive(Clone)]
enum FigureSource {
    Archive(String),
    Embedded(std::sync::Arc<[u8]>),
}

#[derive(Clone)]
pub struct Figure {
    src: FigureSource,
    pub alt: String,
    pub aspect: f64,
}

impl Figure {
    fn new(src: FigureSource, alt: &str, header: &[u8]) -> Option<Self> {
        let dimensions = image::ImageReader::new(std::io::Cursor::new(header))
            .with_guessed_format()
            .ok()?
            .into_dimensions();
        let aspect = dimensions.map_or(1., |(w, h)| w.max(1) as f64 / h.max(1) as f64);
        Some(Self {
            src,
            alt: alt.into(),
            aspect,
        })
    }

    pub fn load(&self, book: &Path) -> Result<image::DynamicImage> {
        Ok(match &self.src {
            FigureSource::Archive(name) => image::load_from_memory(&bytes(&mut zip(book)?, name)?)?,
            FigureSource::Embedded(data) => image::load_from_memory(data)?,
        })
    }
}

pub enum Content {
    Text(String),
    Indexed(String, Vec<(usize, String)>, Figures),
    Pages(Vec<String>),
}

type Zip = ZipArchive<File>;
fn zip(p: &Path) -> Result<Zip> {
    Ok(Zip::new(File::open(p)?)?)
}

fn bytes(z: &mut Zip, name: &str) -> Result<Vec<u8>> {
    let mut file = z.by_name(name)?;
    ensure!(file.size() <= 128 << 20, "Archive entry too large");
    let mut b = vec![];
    file.read_to_end(&mut b)?;
    Ok(b)
}

fn xml(z: &mut Zip, name: &str) -> Result<String> {
    Ok(String::from_utf8(bytes(z, name)?)?)
}

pub fn html(data: &[u8]) -> Result<String> {
    Ok(html2text::from_read(data, 2048)?)
}

pub fn headings(text: &str) -> Vec<(usize, String)> {
    let mut offset = 0;
    let mut toc = vec![];
    let mut code = false;
    for line in text.split_inclusive('\n') {
        let s = line.trim();
        if s.starts_with("```") || s.starts_with("~~~") {
            code = !code;
        }
        if !code && s.len() < 300 {
            let title = s.trim_start_matches('#');
            let lower = s.to_ascii_lowercase();
            if (title.len() < s.len() && title.starts_with(' '))
                || lower.starts_with("chapter ")
                || lower.starts_with("part ")
            {
                toc.push((offset, title.trim().to_owned()));
            }
        }
        offset += line.len();
    }
    toc
}

fn docx(p: &Path) -> Result<Content> {
    let data = xml(&mut zip(p)?, "word/document.xml")?;
    let doc = Document::parse(&data)?;
    let mut text = String::new();
    let mut toc = vec![];
    for para in doc.descendants().filter(|n| n.has_tag_name("p")) {
        let start = text.len();
        for n in para.descendants().filter(|n| n.is_element()) {
            match n.tag_name().name() {
                "t" => text.push_str(n.text().unwrap_or("")),
                "tab" => text.push_str("    "),
                "br" | "cr" => text.push('\n'),
                _ => (),
            }
        }
        if para.descendants().any(|n| {
            n.has_tag_name("pStyle")
                && n.attributes().any(|a| {
                    a.name() == "val" && a.value().to_ascii_lowercase().starts_with("heading")
                })
        }) && text.len() > start
        {
            toc.push((start, text[start..].to_owned()));
        }
        text.push_str("\n\n");
    }
    Ok(Content::Indexed(text, toc, Figures::new()))
}

pub fn open(p: &Path, title: String) -> Result<(String, Content)> {
    let content = match ext(p).as_str() {
        "pdf" | "cbz" | "cbr" => Content::Pages(pages(p)?),
        "docx" => docx(p)?,
        "epub" => epub::content(&mut zip(p)?)?,
        "fb2" | "fb2.zip" => return fb2::open(p, title),
        "htm" | "html" => Content::Text(html(&fs::read(p)?)?),
        _ => Content::Text(fs::read_to_string(p)?),
    };
    Ok((title, content))
}

pub fn import(path: PathBuf, cover: &Path) -> Result<Book> {
    ensure!(path.is_file() && supported(&ext(&path)), "Unsupported file");
    let mut title = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let art = match ext(&path).as_str() {
        "fb2" | "fb2.zip" => {
            let (name, cover) = fb2::metadata(&path, title)?;
            title = name;
            cover
        }
        "epub" => {
            let mut z = zip(&path)?;
            let meta = epub::package(&mut z)?;
            if let Some(t) = meta.title {
                title = t;
            }
            meta.cover
                .and_then(|name| image::load_from_memory(&bytes(&mut z, &name).ok()?).ok())
        }
        "pdf" | "cbz" | "cbr" => Some(page(&path, &pages(&path)?[0], 360)?),
        "docx" => {
            docx(&path)?;
            None
        }
        _ => None,
    };
    if let Some(img) = art {
        // A concurrent grid redraw must never see a partially written PNG.
        let mut file =
            tempfile::NamedTempFile::new_in(cover.parent().context("Missing cover directory")?)?;
        img.thumbnail(240, 360)
            .write_to(&mut file, image::ImageFormat::Png)?;
        file.persist(cover)?;
    }
    Ok(Book {
        path,
        title,
        pos: 0,
        bookmarks: vec![],
    })
}
