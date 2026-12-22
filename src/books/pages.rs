//! PDF and comic page discovery, extraction and rendering.

use super::{bytes, ext, zip};
use anyhow::{Context, Result, ensure};
use image::DynamicImage;
use roxmltree::Document;
use std::{path::Path, process::Command};

fn run(cmd: &mut Command) -> Result<Vec<u8>> {
    let out = cmd
        .env("LC_ALL", "C")
        .output()
        .with_context(|| format!("Cannot start {:?}", cmd.get_program()))?;
    ensure!(
        out.status.success(),
        "{}: {}",
        cmd.get_program().to_string_lossy(),
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(out.stdout)
}

pub fn pdf_outline(p: &Path, count: usize) -> Result<Vec<(usize, String)>> {
    // Poppler includes the entire outline even when rendering just the first page.
    let xml = String::from_utf8(run(Command::new("pdftohtml")
        .args(["-xml", "-stdout", "-i", "-l", "1"])
        .arg(p))?)?;
    let start = xml.find("<outline>").context("No PDF outline")?;
    let end = xml.rfind("</outline>").context("Incomplete PDF outline")? + "</outline>".len();
    let doc = Document::parse(&xml[start..end])?;
    let mut toc = vec![];
    for item in doc.descendants().filter(|n| n.has_tag_name("item")) {
        if let Some(page) = item.attribute("page").and_then(|v| v.parse::<usize>().ok())
            && (1..=count).contains(&page)
            && let Some(title) = item.text()
        {
            toc.push((page - 1, title.trim().to_owned()));
        }
    }
    toc.sort_by_key(|entry| entry.0);
    Ok(toc)
}

pub(super) fn pages(p: &Path) -> Result<Vec<String>> {
    let mut names: Vec<String> = match ext(p).as_str() {
        "pdf" => {
            let info = String::from_utf8_lossy(&run(Command::new("pdfinfo").arg(p))?).into_owned();
            let count: usize = info
                .lines()
                .find_map(|l| l.strip_prefix("Pages:"))
                .context("No page count")?
                .trim()
                .parse()?;
            ensure!(count > 0 && count <= 1_000_000, "Invalid page count");
            return Ok((1..=count).map(|n| n.to_string()).collect());
        }
        "cbz" => zip(p)?.file_names().map(str::to_owned).collect(),
        _ => String::from_utf8(run(Command::new("unrar").args(["lb", "-p-"]).arg(p))?)?
            .lines()
            .map(str::to_owned)
            .collect(),
    };
    names.retain(|n| {
        !n.starts_with("__MACOSX")
            && matches!(
                ext(Path::new(n)).as_str(),
                "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp"
            )
    });
    names.sort_by(|a, b| natord::compare(a, b));
    ensure!(!names.is_empty(), "No comic pages found");
    Ok(names)
}

pub fn page(p: &Path, name: &str, size: u32) -> Result<DynamicImage> {
    let b = match ext(p).as_str() {
        "pdf" => run(Command::new("pdftoppm")
            .args([
                "-png",
                "-singlefile",
                "-scale-to",
                &size.to_string(),
                "-f",
                name,
                "-l",
                name,
            ])
            .arg(p))?,
        "cbz" => bytes(&mut zip(p)?, name)?,
        _ => run(Command::new("unrar")
            .args(["p", "-inul", "-p-", "--"])
            .arg(p)
            .arg(name))?,
    };
    Ok(image::load_from_memory(&b)?)
}
