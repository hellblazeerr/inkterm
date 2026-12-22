//! EPUB package metadata, navigation and illustrated chapter extraction.

use super::{Content, Zip, bytes, headings, xml, zip};
use anyhow::{Context, Result, ensure};
use image::DynamicImage;
use roxmltree::Document;
use std::{io::Read, path::Path};
pub type Figures = std::collections::BTreeMap<usize, Figure>;
pub struct Figure {
    pub src: String,
    pub alt: String,
    pub aspect: f64,
}

impl Figure {
    fn resolve(z: &mut Zip, base: &url::Url, source: &str, alt: &str) -> Option<Self> {
        let target = base.join(source).ok()?;
        if target.scheme() != "file" || target.host().is_some() {
            return None;
        }
        let src = percent_encoding::percent_decode_str(target.path().trim_start_matches('/'))
            .decode_utf8()
            .ok()?
            .into_owned();
        // Read only the header for layout. Pixel data is decoded on demand.
        let mut header = vec![];
        z.by_name(&src)
            .ok()?
            .take(65536)
            .read_to_end(&mut header)
            .ok()?;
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

    pub fn load(&self, book: &Path) -> Result<DynamicImage> {
        let data = bytes(&mut zip(book)?, &self.src)?;
        Ok(image::load_from_memory(&data)?)
    }
}

pub(super) struct Epub {
    pub(super) title: Option<String>,
    pub(super) cover: Option<String>,
    chapters: Vec<String>,
    nav: Option<String>,
    ncx: Option<String>,
}

pub(super) fn package(z: &mut Zip) -> Result<Epub> {
    let container = xml(z, "META-INF/container.xml")?;
    let doc = Document::parse(&container)?;
    let path = doc
        .descendants()
        .find_map(|n| n.attribute("full-path"))
        .context("No EPUB package")?;
    let base = url::Url::parse("file:///")?.join(path)?;
    let opf = xml(z, path)?;
    let doc = Document::parse(&opf)?;
    let title = doc
        .descendants()
        .find(|n| n.has_tag_name("title"))
        .and_then(|n| n.text())
        .map(str::to_owned);
    let id = doc
        .descendants()
        .find(|n| n.attribute("name") == Some("cover"))
        .and_then(|n| n.attribute("content"));
    let mut items = std::collections::HashMap::new();
    let mut cover = None;
    let (mut nav, mut ncx) = (None, None);
    for n in doc.descendants().filter(|n| n.has_tag_name("item")) {
        let (Some(key), Some(href)) = (n.attribute("id"), n.attribute("href")) else {
            continue;
        };
        let url = base.join(href)?;
        let name = percent_encoding::percent_decode_str(url.path().trim_start_matches('/'))
            .decode_utf8()?
            .into_owned();
        if n.attribute("media-type")
            .unwrap_or("")
            .starts_with("image/")
            && (Some(key) == id
                || n.attribute("properties")
                    .unwrap_or("")
                    .split_whitespace()
                    .any(|x| x == "cover-image")
                || (cover.is_none()
                    && (key.eq_ignore_ascii_case("cover")
                        || name.to_lowercase().contains("cover"))))
        {
            cover = Some(name.clone());
        }
        if n.attribute("properties")
            .unwrap_or("")
            .split_whitespace()
            .any(|v| v == "nav")
        {
            nav = Some(name.clone());
        }
        if n.attribute("media-type") == Some("application/x-dtbncx+xml") {
            ncx = Some(name.clone());
        }
        items.insert(key, name);
    }
    let chapters = doc
        .descendants()
        .filter(|n| n.has_tag_name("itemref"))
        .filter_map(|n| items.get(n.attribute("idref")?).cloned())
        .collect();
    Ok(Epub {
        title,
        cover,
        chapters,
        nav,
        ncx,
    })
}

type Navigation = std::collections::HashMap<String, std::collections::HashMap<String, String>>;
fn navigation(data: &str, path: &str) -> Result<Navigation> {
    let doc = Document::parse(data)?;
    let base = url::Url::parse("file:///")?.join(path)?;
    let mut result = Navigation::new();
    for n in doc.descendants() {
        let (href, label) = if n.has_tag_name("a")
            && n.ancestors().any(|a| {
                a.has_tag_name("nav")
                    && (a.attribute("role") == Some("doc-toc")
                        || a.attributes().any(|v| {
                            v.name() == "type" && v.value().split_whitespace().any(|s| s == "toc")
                        }))
            }) {
            (n.attribute("href"), Some(n))
        } else if n.has_tag_name("content") {
            (
                n.attribute("src"),
                n.parent()
                    .and_then(|p| p.children().find(|c| c.has_tag_name("navLabel"))),
            )
        } else {
            continue;
        };
        let (Some(href), Some(label)) = (href, label) else {
            continue;
        };
        let target = base.join(href)?;
        let decode = |s: &str| {
            percent_encoding::percent_decode_str(s)
                .decode_utf8_lossy()
                .into_owned()
        };
        let title = label
            .descendants()
            .filter(|c| c.is_text())
            .filter_map(|c| c.text())
            .flat_map(str::split_whitespace)
            .collect::<Vec<_>>()
            .join(" ");
        if !title.is_empty() {
            result
                .entry(decode(target.path().trim_start_matches('/')))
                .or_default()
                .insert(decode(target.fragment().unwrap_or("")), title);
        }
    }
    Ok(result)
}

// Fixed-layout EPUBs often wrap a single raster page in an SVG viewport.
// html2text only exposes the SVG title, so surface the underlying image first.
fn unwrap_svg_images(data: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    let Ok(html) = std::str::from_utf8(data) else {
        return data.into();
    };
    if !html.contains("<svg") {
        return data.into();
    }
    let Ok(doc) = Document::parse(html) else {
        return data.into();
    };
    let mut out = String::new();
    let mut from = 0;
    for svg in doc.descendants().filter(|n| n.has_tag_name("svg")) {
        let range = svg.range();
        if range.start < from {
            continue;
        }
        let mut images = svg.descendants().filter(|n| n.has_tag_name("image"));
        let Some(src) = images
            .next()
            .and_then(|img| img.attributes().find(|a| a.name() == "href"))
        else {
            continue;
        };
        if images.next().is_some() {
            continue;
        }
        out.push_str(&html[from..range.start]);
        out.push_str("<img src=\"");
        out.push_str(
            &src.value()
                .replace('&', "&amp;")
                .replace('"', "&quot;")
                .replace('<', "&lt;"),
        );
        out.push_str("\"/>");
        from = range.end;
    }
    if from == 0 {
        return data.into();
    }
    out.push_str(&html[from..]);
    out.into_bytes().into()
}

pub(super) fn content(z: &mut Zip) -> Result<Content> {
    use html2text::{
        config::ImageRenderMode,
        render::{RichAnnotation, TaggedLineElement},
    };
    let book = package(z)?;
    let nav = [book.nav, book.ncx]
        .into_iter()
        .flatten()
        .filter_map(|p| navigation(&xml(z, &p).ok()?, &p).ok())
        .find(|n| !n.is_empty())
        .unwrap_or_default();
    let mut text = String::new();
    let mut toc = vec![];
    let mut spine = vec![];
    let mut figures = Figures::new();
    for chapter in book.chapters {
        let data = bytes(z, &chapter)?;
        let data = unwrap_svg_images(&data);
        let mut base = url::Url::parse("file:///")?;
        base.set_path(&chapter);
        let mut illustrations = vec![];
        let links = nav.get(&chapter);
        let mut part = String::new();
        let mut entries = vec![];
        if let Some(label) = links.and_then(|l| l.get("")) {
            entries.push((0, label.clone()));
        }
        // Leave paragraph wrapping to the reader so both page widths reflow naturally.
        for line in html2text::config::rich()
            .empty_img_mode(ImageRenderMode::Replace("Image"))
            .lines_from_read(&data[..], 2048)?
        {
            let start = part.len();
            for token in line.iter() {
                match token {
                    TaggedLineElement::Str(s) => {
                        let source = s.tag.iter().find_map(|tag| match tag {
                            RichAnnotation::Image(src) if !src.is_empty() => Some(src),
                            _ => None,
                        });
                        if let Some(figure) =
                            source.and_then(|src| Figure::resolve(z, &base, src, &s.s))
                        {
                            if part[start..].trim().trim_matches('#').is_empty() {
                                part.truncate(start);
                            } else if !part.ends_with('\n') {
                                part.push('\n');
                            }
                            illustrations.push((part.len(), figure));
                            // One object replacement character gives the image a stable
                            // location for bookmarks, independent of its display height.
                            part.push_str("\u{fffc}\n");
                        } else {
                            part.push_str(&s.s)
                        }
                    }
                    TaggedLineElement::FragmentStart(id) => {
                        if let Some(label) = links.and_then(|l| l.get(id)) {
                            entries.push((start, label.clone()));
                        }
                    }
                }
            }
            if matches!(
                part[start..].trim(),
                "#" | "##" | "###" | "####" | "#####" | "######"
            ) {
                part.truncate(start);
            } else if part.len() == start || !part.ends_with('\n') {
                part.push('\n');
            }
        }
        if part.trim().is_empty() {
            continue;
        }
        let skip = part.len() - part.trim_start().len();
        let part = part.trim();
        for (offset, figure) in illustrations {
            figures.insert(text.len() + offset - skip, figure);
        }
        for (at, label) in entries {
            let offset = at.saturating_sub(skip);
            if offset < part.len() {
                toc.push((text.len() + offset, label));
            }
        }
        spine.push((
            text.len(),
            part.lines()
                .find(|s| !s.contains('\u{fffc}') && !s.trim().is_empty())
                .unwrap_or("Illustration")
                .trim_start_matches('#')
                .trim()
                .chars()
                .take(80)
                .collect(),
        ));
        text.push_str(part);
        text.push_str("\n\n");
    }
    ensure!(!text.is_empty(), "No readable text in EPUB");
    if toc.is_empty() {
        toc = headings(&text);
        if toc.is_empty() && spine.len() > 1 {
            toc = spine;
        }
    }
    Ok(Content::Indexed(text, toc, figures))
}
