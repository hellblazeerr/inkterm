//! FictionBook XML and single-book ZIP containers.
use super::{Content, Figure, FigureSource, Figures, ext, zip};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use encoding_rs::{Encoding, UTF_8};
use roxmltree::{Document, Node};
use std::{collections::HashMap, fs::File, io::Read, path::Path, sync::Arc};

const MAX_XML: u64 = 128 << 20;

fn source(path: &Path) -> Result<String> {
    let mut data = Vec::new();
    if ext(path) == "fb2.zip" {
        let mut archive = zip(path)?;
        let name = {
            let mut names = archive.file_names().filter(|n| ext(Path::new(n)) == "fb2");
            let name = names
                .next()
                .context("No FB2 document in archive")?
                .to_owned();
            ensure!(
                names.next().is_none(),
                "Expected a single FB2 document in archive"
            );
            name
        };
        archive
            .by_name(&name)?
            .take(MAX_XML + 1)
            .read_to_end(&mut data)?;
    } else {
        File::open(path)?.take(MAX_XML + 1).read_to_end(&mut data)?;
    }
    ensure!(data.len() as u64 <= MAX_XML, "FB2 document exceeds 128 MiB");
    // Many older FictionBook editions declare Windows-1251 rather than UTF-8.
    let (encoding, skip) = if let Some(bom) = Encoding::for_bom(&data) {
        bom
    } else {
        let header = &data[..data.len().min(512)];
        let label = header
            .strip_prefix(b"<?xml")
            .and_then(|h| h.split(|&c| c == b'>').next())
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| h.split_once("encoding"))
            .and_then(|(_, s)| s.split(['\'', '"']).nth(1));
        let encoding = match label {
            Some(label) => Encoding::for_label(label.as_bytes()).context("Unknown FB2 encoding")?,
            None => UTF_8,
        };
        (encoding, 0)
    };
    if encoding == UTF_8 {
        return Ok(String::from_utf8(data)?);
    }
    let (xml, errors) = encoding.decode_without_bom_handling(&data[skip..]);
    ensure!(!errors, "Invalid FB2 character encoding");
    Ok(xml.into_owned())
}

fn text(node: Node<'_, '_>) -> String {
    node.descendants()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn reference<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == "href")?
        .value()
        .strip_prefix('#')
}

fn binary(node: Node<'_, '_>) -> Option<Vec<u8>> {
    let mut encoded = node.text()?.as_bytes().to_vec();
    encoded.retain(|c| !c.is_ascii_whitespace());
    STANDARD.decode(encoded).ok()
}

fn describe(root: Node<'_, '_>, fallback: String) -> Result<String> {
    ensure!(
        root.has_tag_name("FictionBook") && root.children().any(|n| n.has_tag_name("body")),
        "Invalid FictionBook document"
    );
    let Some(info) = root.descendants().find(|n| n.has_tag_name("title-info")) else {
        return Ok(fallback);
    };
    let Some(title) = info
        .children()
        .find(|n| n.has_tag_name("book-title"))
        .map(text)
        .filter(|s| !s.is_empty())
    else {
        return Ok(fallback);
    };
    let mut authors = Vec::new();
    for author in info.children().filter(|n| n.has_tag_name("author")) {
        let field = |tag: &str| {
            author
                .children()
                .find(|n| n.has_tag_name(tag))
                .map(text)
                .filter(|s| !s.is_empty())
        };
        let mut name = ["first-name", "middle-name", "last-name"]
            .into_iter()
            .filter_map(field)
            .collect::<Vec<_>>()
            .join(" ");
        if name.is_empty() {
            name = field("nickname").unwrap_or_default();
        }
        if !name.is_empty() {
            authors.push(name);
        }
    }
    Ok(if authors.is_empty() {
        title
    } else {
        format!("{title} — {}", authors.join(", "))
    })
}

pub(super) fn metadata(
    path: &Path,
    fallback: String,
) -> Result<(String, Option<image::DynamicImage>)> {
    let xml = source(path)?;
    let doc = Document::parse(&xml)?;
    let root = doc.root_element();
    let title = describe(root, fallback)?;
    let cover = root
        .descendants()
        .find(|n| n.has_tag_name("coverpage"))
        .and_then(|n| n.children().find_map(reference))
        .and_then(|id| {
            root.children()
                .find(|n| n.has_tag_name("binary") && n.attribute("id") == Some(id))
        })
        .and_then(binary)
        .and_then(|data| image::load_from_memory(&data).ok());
    Ok((title, cover))
}

pub(super) fn open(path: &Path, fallback: String) -> Result<(String, Content)> {
    let xml = source(path)?;
    let doc = Document::parse(&xml)?;
    let root = doc.root_element();
    let title = describe(root, fallback)?;
    let binaries: HashMap<_, _> = root
        .children()
        .filter(|n| n.has_tag_name("binary"))
        .filter_map(|n| Some((n.attribute("id")?, n)))
        .collect();
    // Keep compressed image bytes only for referenced illustrations. Decode
    // pixels when the reader displays the page, sharing repeated references.
    let mut images: HashMap<&str, Option<Figure>> = HashMap::new();
    let mut figures = Figures::new();
    let mut toc = Vec::new();
    let mut out = String::new();
    let mut space = false;
    for body in root.children().filter(|n| n.has_tag_name("body")) {
        for n in body.descendants() {
            if n.is_text() {
                for c in n.text().unwrap_or_default().chars() {
                    if c.is_whitespace() {
                        space = true;
                    } else {
                        if space && !out.is_empty() && !out.ends_with('\n') {
                            out.push(' ');
                        }
                        space = false;
                        out.push(c);
                    }
                }
                continue;
            }
            if !n.is_element() {
                continue;
            }
            let tag = n.tag_name().name();
            if matches!(
                tag,
                "p" | "v"
                    | "subtitle"
                    | "title"
                    | "section"
                    | "text-author"
                    | "date"
                    | "tr"
                    | "body"
                    | "empty-line"
                    | "image"
            ) && !out.is_empty()
                && !out.ends_with('\n')
            {
                out.push('\n');
            }
            match tag {
                "title" => {
                    let label = n
                        .children()
                        .filter(|c| c.has_tag_name("p"))
                        .map(text)
                        .collect::<Vec<_>>()
                        .join(" ");
                    let label = if label.is_empty() { text(n) } else { label };
                    if !label.is_empty() {
                        toc.push((out.len(), label));
                    }
                }
                "image" => {
                    let alt = n.attribute("alt").unwrap_or("Illustration");
                    let image = reference(n).and_then(|id| {
                        images
                            .entry(id)
                            .or_insert_with(|| {
                                let data: Arc<[u8]> = binary(*binaries.get(id)?)?.into();
                                Figure::new(FigureSource::Embedded(data.clone()), alt, &data)
                            })
                            .as_ref()
                    });
                    if let Some(image) = image {
                        figures.insert(out.len(), image.clone());
                        out.push('\u{fffc}');
                    } else {
                        out.push_str(alt);
                    }
                    out.push('\n');
                }
                "empty-line" => out.push('\n'),
                "td" | "th" => space = true,
                _ => (),
            }
        }
    }
    ensure!(!out.trim().is_empty(), "Empty FB2 document");
    Ok((title, Content::Indexed(out, toc, figures)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{books, reader::Reader};
    use std::{
        fs,
        io::{Cursor, Write},
    };

    fn archive(path: &Path, entries: &[(&str, &[u8])]) {
        let mut archive = zip::ZipWriter::new(File::create(path).unwrap());
        for &(name, data) in entries {
            archive
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            archive.write_all(data).unwrap();
        }
        archive.finish().unwrap();
    }

    #[test]
    fn plain_and_zipped_books_have_identical_offsets_and_illustrations() {
        let dir = tempfile::tempdir().unwrap();
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(10, 20)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let image = STANDARD.encode(png.into_inner());
        let xml = format!(
            r##"<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" xmlns:l="http://www.w3.org/1999/xlink">
            <description><title-info><author><first-name>Ada</first-name><last-name>Kay</last-name></author>
            <book-title>Test &amp; More</book-title><coverpage><image l:href="#art"/></coverpage></title-info></description>
            <body><section><title><p>Начало</p></title><p>A <emphasis>blue</emphasis> bird.</p>
            <image l:href="#art"/><section><title><p>Chapter 2</p></title><p>Last line</p></section></section></body>
            <binary id="art" content-type="image/png">
            {image}
            </binary></FictionBook>"##
        );
        let plain = dir.path().join("book.FB2");
        let packed = dir.path().join("book.FB2.ZIP");
        fs::write(&plain, &xml).unwrap();
        archive(
            &packed,
            &[("readme.txt", b"skip"), ("books/test.fb2", xml.as_bytes())],
        );
        let mut saved = None;
        for path in [plain, packed] {
            let cover = dir.path().join("cover.png");
            let book = books::import(path.clone(), &cover).unwrap();
            assert_eq!(book.title, "Test & More — Ada Kay");
            assert_eq!(image::image_dimensions(&cover).unwrap(), (180, 360));
            fs::remove_file(cover).unwrap();
            let (title, content) = books::open(&path, "fallback".into()).unwrap();
            assert_eq!(title, book.title);
            let Content::Indexed(text, toc, figures) = &content else {
                panic!()
            };
            assert_eq!(text, "Начало\nA blue bird.\n\u{fffc}\nChapter 2\nLast line");
            assert_eq!(toc[1].0, text.find("Chapter 2").unwrap());
            assert_eq!(figures.len(), 1);
            let image = &figures[&text.find('\u{fffc}').unwrap()];
            assert_eq!(image.load(&path).unwrap().width(), 10);
            let mut reader = Reader::new(title, None, path, content, 0, 80, false).unwrap();
            reader.layout(40, 20, 1);
            reader.find("Last line".into()).unwrap();
            reader.edit_bookmark();
            assert_eq!(reader.bookmarks.len(), 1);
            assert_eq!(reader.bookmarks[0], reader.chapters[1].0);
            assert_eq!(*saved.get_or_insert(reader.offset()), reader.offset());
        }
    }

    #[test]
    fn legacy_encoding_and_missing_illustration() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.fb2");
        let xml = r##"<?xml version="1.0" encoding="windows-1251"?><FictionBook><body><section><p>Привет</p><image href="#missing" alt="Diagram"/></section></body></FictionBook>"##;
        fs::write(&path, encoding_rs::WINDOWS_1251.encode(xml).0).unwrap();
        let (_, Content::Indexed(text, _, _)) = open(&path, "Legacy".into()).unwrap() else {
            panic!()
        };
        assert_eq!(text, "Привет\nDiagram\n");
    }

    #[test]
    fn rejects_non_books_and_ambiguous_archives() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.fb2.zip");
        archive(&path, &[("a.txt", b"no")]);
        assert!(source(&path).is_err());
        archive(&path, &[("a.fb2", b"a"), ("b.fb2", b"b")]);
        assert!(source(&path).is_err());
        archive(&path, &[("bad.fb2", b"<not-a-book/>")]);
        assert!(open(&path, "Test".into()).is_err());
        assert!(!books::supported(&ext(Path::new("ordinary.zip"))));
    }
}
