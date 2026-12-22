//! Non-interactive heartleo/zlib commands using the CLI's saved session.

use super::{Action, BOOK_LIMIT, FEED_LIMIT, Item, Menu};
use crate::books;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    fs,
    io::{Read, Seek},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempPath;

#[derive(Deserialize)]
struct Edition {
    cover: Option<String>,
    id: String,
    name: String,
    #[serde(default)]
    authors: Vec<String>,
    #[serde(default)]
    extension: String,
    #[serde(default)]
    size: String,
    #[serde(default)]
    language: String,
    #[serde(default)]
    year: String,
    #[serde(default)]
    publisher: String,
    #[serde(default)]
    pages: String,
    #[serde(default)]
    isbn: String,
}

#[derive(Deserialize)]
struct Results {
    books: Option<Vec<Edition>>,
    total_pages: u32,
}

#[derive(Deserialize)]
struct Download {
    path: PathBuf,
}

fn run<T: DeserializeOwned>(
    cmd: &mut Command,
    stage: Option<&Path>,
    cancelled: &AtomicBool,
) -> Result<T> {
    let mut output = tempfile::tempfile()?;
    let mut errors = tempfile::tempfile()?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(errors.try_clone()?)
        .spawn()
        .context("Cannot start zlib. Install heartleo/zlib and run `zlib login`")?;
    let start = Instant::now();
    let check = || -> Result<()> {
        ensure!(!cancelled.load(Ordering::Relaxed), "Cancelled");
        ensure!(start.elapsed().as_secs() < 150, "Z-Library timed out");
        ensure!(
            output.metadata()?.len() <= FEED_LIMIT && errors.metadata()?.len() <= FEED_LIMIT,
            "Excessive zlib output"
        );
        if let Some(dir) = stage {
            for entry in fs::read_dir(dir)? {
                ensure!(
                    entry?.metadata()?.len() <= BOOK_LIMIT,
                    "Book exceeds 256 MiB"
                );
            }
        }
        Ok(())
    };
    let status = loop {
        if let Err(e) = check() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        thread::sleep(Duration::from_millis(50));
    };
    if !status.success() {
        errors.rewind()?;
        let mut bytes = Vec::new();
        errors.take(8192).read_to_end(&mut bytes)?;
        let message = String::from_utf8_lossy(&bytes);
        bail!(
            "zlib: {}",
            message
                .lines()
                .rev()
                .find(|s| !s.trim().is_empty())
                .unwrap_or("Check `zlib login`")
        );
    }
    output.rewind()?;
    serde_json::from_reader(output.take(FEED_LIMIT))
        .context("Invalid zlib JSON; check your CLI version")
}

pub(super) fn search(query: String, page: u32, cancelled: &AtomicBool) -> Result<Menu> {
    let mut cmd = Command::new("zlib");
    let (title, results) = if query.is_empty() {
        let books = run(cmd.args(["most-popular", "--json"]), None, cancelled)?;
        (
            "Z-Library · Popular".into(),
            Results {
                books,
                total_pages: 1,
            },
        )
    } else {
        let results = run(
            cmd.args([
                "search",
                "--json",
                "--page",
                &page.to_string(),
                "--",
                &query,
            ]),
            None,
            cancelled,
        )?;
        (format!("Z-Library · {query} · Page {page}"), results)
    };
    menu(title, results, query, page)
}

fn menu(title: String, results: Results, query: String, page: u32) -> Result<Menu> {
    let mut items = Vec::new();
    for book in results.books.unwrap_or_default() {
        let kind = book.extension.to_ascii_lowercase();
        if !books::supported(&kind) || book.id.is_empty() || book.name.trim().is_empty() {
            continue;
        }
        let detail = [
            book.language,
            kind.to_uppercase(),
            book.year,
            book.size,
            book.authors.join(", "),
            book.publisher,
            if book.pages.is_empty() {
                String::new()
            } else {
                format!("{} pp.", book.pages)
            },
            if book.isbn.is_empty() {
                String::new()
            } else {
                format!("ISBN {}", book.isbn)
            },
        ]
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        let mut item = Item::new(
            &book.name,
            &detail,
            Action::ZDownload {
                id: book.id,
                kind,
                read: true,
            },
        );
        item.cover = book.cover.filter(|url| !url.is_empty());
        items.push(item);
    }
    if page < results.total_pages {
        items.push(Item::new(
            "Next page →",
            "Z-Library",
            Action::ZSearch(query, page + 1),
        ));
    }
    ensure!(!items.is_empty(), "No supported editions found");
    Ok(Menu::new(&title, items))
}

pub(super) fn download(
    id: &str,
    kind: &str,
    dir: &Path,
    cancelled: &AtomicBool,
) -> Result<TempPath> {
    let stage = tempfile::tempdir_in(dir)?;
    let result: Download = run(
        Command::new("zlib")
            .args(["download", "--json", "--dir"])
            .arg(stage.path())
            .args(["--", id]),
        Some(stage.path()),
        cancelled,
    )?;
    let path = result.path.canonicalize()?;
    ensure!(
        path.parent() == Some(stage.path().canonicalize()?.as_path()) && path.is_file(),
        "Unexpected zlib download path"
    );
    ensure!(
        books::ext(&path) == kind && books::supported(kind),
        "Unexpected zlib download format"
    );
    ensure!(
        (1..=BOOK_LIMIT).contains(&path.metadata()?.len()),
        "Empty or oversized download"
    );
    let out = tempfile::NamedTempFile::new_in(dir)?.into_temp_path();
    fs::rename(path, &out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_download_reference_and_paginates_past_unsupported_editions() {
        let results = serde_json::from_str(
            r#"{"books":[
            {"name":"Novel","id":"12:abc","extension":"EPUB","authors":["A"],
             "language":"Spanish","year":"2024","size":"3 MB","publisher":"Press","cover":"https://example.org/a.jpg"},
            {"name":"Other","id":"13:xyz","extension":"mobi"}
        ],"page":1,"total_pages":3}"#,
        )
        .unwrap();
        let list = menu("Results".into(), results, "novel".into(), 1).unwrap();
        assert_eq!(list.items.len(), 2);
        assert_eq!(
            list.items[0].cover.as_deref(),
            Some("https://example.org/a.jpg")
        );
        assert_eq!(
            list.search("spanish")[0].detail,
            "Spanish · EPUB · 2024 · 3 MB · A · Press"
        );
        assert!(
            matches!(&list.items[0].action, Action::ZDownload{id,kind,..} if id=="12:abc" && kind=="epub")
        );
        assert!(matches!(&list.items[1].action, Action::ZSearch(q,2) if q=="novel"));
    }
}
