//! OPDS discovery, book search and downloads.

mod covers;
pub use covers::Covers;
mod opds;
mod transport;
mod zlib;

use anyhow::{Result, ensure};
pub use opds::zlibrary_url;
use std::{
    io::{Read, Seek},
    path::Path,
    sync::atomic::AtomicBool,
};
use tempfile::NamedTempFile;
pub use transport::Job;
use transport::fetch;
use url::Url;

#[derive(Clone)]
pub enum Action {
    Search(String, Option<String>),
    ZLibrary,
    Bridge,
    Opds,
    CopySaved {
        path: std::path::PathBuf,
        key: String,
        kind: String,
    },
    ZSearch(String, u32),
    ZDownload {
        id: String,
        kind: String,
        read: bool,
    },
    Feed(String),
    Download(String, String),
}

pub struct Item {
    pub cover: Option<String>,
    pub name: String,
    pub detail: String,
    pub action: Action,
}

impl Item {
    pub fn new(name: &str, detail: &str, action: Action) -> Self {
        Self {
            cover: None,
            name: name.into(),
            detail: detail.into(),
            action,
        }
    }
}

#[derive(Default)]
pub struct Menu {
    pub title: String,
    pub items: Vec<Item>,
    pub selected: usize,
    pub filter: String,
}

impl Menu {
    pub fn new(title: &str, items: Vec<Item>) -> Self {
        Self {
            title: title.into(),
            items,
            ..Default::default()
        }
    }

    pub fn visible(&self) -> Vec<&Item> {
        self.search(&self.filter)
    }

    pub fn search(&self, query: &str) -> Vec<&Item> {
        let q = query.trim().to_lowercase();
        self.items
            .iter()
            .filter(|i| {
                q.is_empty()
                    || i.name.to_lowercase().contains(&q)
                    || i.detail.to_lowercase().contains(&q)
            })
            .collect()
    }
}

pub const GUT: &str = "https://www.gutenberg.org/ebooks/search.opds/";

const FEED_LIMIT: u64 = 16 << 20;
const BOOK_LIMIT: u64 = 256 << 20;

pub enum Response {
    List(Menu),
    Save(String, String, String, tempfile::TempPath, bool),
}

fn fetch_feed(url: &str, timeout: &str, cancelled: &AtomicBool) -> Result<Menu> {
    let mut file = tempfile::tempfile()?;
    fetch(url, timeout, &file, FEED_LIMIT, cancelled)?;
    file.rewind()?;
    let mut xml = String::new();
    file.read_to_string(&mut xml)?;
    opds::feed(url, &xml)
}

fn catalog_search(query: String, bridge: Option<String>, cancelled: &AtomicBool) -> Result<Menu> {
    let mut url = Url::parse(GUT)?;
    url.query_pairs_mut().append_pair("query", &query);
    let (books, extra) = std::thread::scope(|scope| {
        let extra = bridge
            .as_ref()
            .map(|base| scope.spawn(|| fetch_feed(&zlibrary_url(base, &query)?, "15", cancelled)));
        let books = fetch_feed(url.as_str(), "150", cancelled);
        (
            books,
            extra.map(|job| {
                job.join()
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("Bridge unavailable")))
            }),
        )
    });
    let mut results = Menu::new(&format!("Search · {query}"), vec![]);
    if let Some(extra) = extra {
        match extra {
            Ok(menu) => results.items.extend(menu.items.into_iter().map(|mut item| {
                item.detail = format!("Z-Library · {}", item.detail);
                item
            })),
            Err(_) => results.title.push_str(" · No Z-Library results"),
        }
    }
    match books {
        Ok(menu) => results.items.extend(menu.items),
        Err(e) if results.items.is_empty() => return Err(e.context(results.title)),
        Err(e) => results.title.push_str(&format!(" · Books: {e}")),
    }
    Ok(results)
}

fn request(action: Action, title: String, dir: &Path, cancelled: &AtomicBool) -> Result<Response> {
    if matches!(
        action,
        Action::Download(..) | Action::ZDownload { .. } | Action::CopySaved { .. }
    ) {
        std::fs::create_dir_all(dir)
            .map_err(|e| anyhow::anyhow!("Cannot create {}: {e}", dir.display()))?;
    }
    let list = match action {
        Action::CopySaved { path, key, kind } => {
            let mut file = NamedTempFile::new_in(dir)?;
            std::io::copy(&mut std::fs::File::open(path)?, &mut file)?;
            return Ok(Response::Save(
                title,
                key,
                kind,
                file.into_temp_path(),
                false,
            ));
        }
        Action::Search(query, bridge) => catalog_search(query, bridge, cancelled)?,
        Action::ZLibrary | Action::Bridge | Action::Opds => anyhow::bail!("Choose a catalog first"),
        Action::ZSearch(query, page) => zlib::search(query, page, cancelled)?,
        Action::ZDownload { id, kind, read } => {
            let data = zlib::download(&id, &kind, dir, cancelled)?;
            return Ok(Response::Save(
                title,
                format!("zlib:{id}"),
                kind,
                data,
                read,
            ));
        }
        Action::Feed(url) => fetch_feed(&url, "150", cancelled)?,
        Action::Download(url, kind) => {
            let data = NamedTempFile::new_in(dir)?;
            fetch(&url, "150", data.as_file(), BOOK_LIMIT, cancelled)?;
            ensure!(data.as_file().metadata()?.len() > 0, "Empty download");
            return Ok(Response::Save(
                title,
                url,
                kind,
                data.into_temp_path(),
                false,
            ));
        }
    };
    Ok(Response::List(list))
}
