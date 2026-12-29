//! OPDS links, acquisition formats and bridge URLs.

use super::{Action, Item, Menu};
use anyhow::{Context, Result, ensure};
use url::Url;

// Gutenberg search feeds supply generic icons instead of book artwork.
fn gutenberg_cover(url: &Url) -> Option<String> {
    if !matches!(url.host_str()?, "www.gutenberg.org" | "gutenberg.org") {
        return None;
    }
    let id = url
        .path()
        .strip_prefix("/ebooks/")?
        .strip_suffix(".opds")?
        .parse::<u32>()
        .ok()?;
    Some(format!(
        "https://www.gutenberg.org/cache/epub/{id}/pg{id}.cover.medium.jpg"
    ))
}

pub(super) fn feed(url: &str, data: &str) -> Result<Menu> {
    let base = Url::parse(url)?;
    let doc = roxmltree::Document::parse(data)?;
    let root = doc.root_element();
    let title = |n: roxmltree::Node| {
        n.children()
            .find(|n| n.has_tag_name("title"))
            .and_then(|n| n.text())
            .unwrap_or("Catalog")
            .to_owned()
    };
    let mut items = vec![];
    for entry in root.children().filter(|n| n.has_tag_name("entry")) {
        let author = entry
            .descendants()
            .find(|n| n.has_tag_name("name"))
            .and_then(|n| n.text())
            .unwrap_or("");
        let mut sub = None;
        let mut cover = None;
        let mut downloads = vec![];
        for link in entry.children().filter(|n| n.has_tag_name("link")) {
            let Some(href) = link.attribute("href") else {
                continue;
            };
            let mime = link.attribute("type").unwrap_or("");
            let rel = link.attribute("rel").unwrap_or("");
            let role = rel.rsplit('/').next().unwrap_or("");
            if matches!(role, "image" | "thumbnail" | "cover" | "image-thumbnail")
                && (cover.is_none() || matches!(role, "image" | "cover"))
                && let Ok(url) = base.join(href)
                && matches!(url.scheme(), "http" | "https")
            {
                cover = Some(url.to_string());
            }
            if mime.starts_with("application/atom+xml") && !rel.contains("related") {
                sub = Some(base.join(href)?);
                continue;
            }
            let kind = match mime.split(';').next().unwrap_or("") {
                "application/epub+zip" => "epub",
                "application/x-fictionbook+xml"
                | "application/x-fictionbook"
                | "application/fb2+xml" => "fb2",
                "application/x-zip-compressed-fb2" | "application/fb2+zip" => "fb2.zip",
                "application/pdf" => "pdf",
                "text/plain" => "txt",
                "application/vnd.comicbook+zip" => "cbz",
                _ => continue,
            };
            if !rel.contains("acquisition") {
                continue;
            }
            let detail = format!("{}  {}", link.attribute("title").unwrap_or(kind), author);
            downloads.push(Item::new(
                &title(entry),
                &detail,
                Action::Download(base.join(href)?.into(), kind.into()),
            ));
        }
        if downloads.is_empty() {
            if let Some(url) = sub {
                let mut item = Item::new(&title(entry), author, Action::Feed(url.to_string()));
                item.cover = cover.or_else(|| gutenberg_cover(&url));
                items.push(item);
            }
        } else {
            let cover = cover.or_else(|| gutenberg_cover(&base));
            for item in &mut downloads {
                item.cover.clone_from(&cover);
            }
            items.extend(downloads)
        }
    }
    if let Some(href) = root
        .children()
        .find(|n| n.attribute("rel") == Some("next"))
        .and_then(|n| n.attribute("href"))
    {
        items.push(Item::new(
            "Next page →",
            "",
            Action::Feed(base.join(href)?.into()),
        ));
    }
    ensure!(!items.is_empty(), "No supported titles found");
    Ok(Menu::new(&title(root), items))
}

pub fn zlibrary_url(base: &str, query: &str) -> Result<String> {
    let mut url = Url::parse(base.trim()).context("Enter an OPDS bridge URL")?;
    ensure!(
        matches!(url.scheme(), "http" | "https") && url.has_host(),
        "Expected an HTTP(S) bridge URL"
    );
    ensure!(
        url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "Use a bridge base URL without credentials, query or fragment"
    );
    if !query.is_empty() {
        url.path_segments_mut()
            .unwrap()
            .pop_if_empty()
            .push("search");
        url.query_pairs_mut().append_pair("q", query);
    }
    Ok(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gutenberg_book_previews_replace_generic_navigation_icons() {
        let list = feed(
            super::super::GUT,
            r#"<feed><entry>
            <link type="application/atom+xml" href="/ebooks/1342.opds"/>
            <link rel="http://opds-spec.org/image/thumbnail" href="data:image/png;base64,AA=="/>
        </entry></feed>"#,
        )
        .unwrap();
        assert_eq!(
            list.items[0].cover.as_deref(),
            Some("https://www.gutenberg.org/cache/epub/1342/pg1342.cover.medium.jpg")
        );
    }

    #[test]
    fn zlibrary_search_preserves_bridge_path_and_encodes_query() {
        let url = zlibrary_url("http://localhost:8000/opds/", "C++ & Rust").unwrap();
        assert_eq!(url, "http://localhost:8000/opds/search?q=C%2B%2B+%26+Rust");
        assert!(zlibrary_url("https://user:pass@example.org/opds", "abc").is_err());
    }

    #[test]
    fn opds_resolves_relative_links_and_next_page() {
        let m=feed("https://example.org/feed/books",r#"<feed xmlns="http://www.w3.org/2005/Atom">
        <entry><title>Sample</title><link rel="http://opds-spec.org/acquisition/open-access" type="application/epub+zip" href="../free.epub"/>
        <link rel="http://opds-spec.org/image/thumbnail" href="small.jpg"/>
        <link rel="http://opds-spec.org/image" href="../cover.jpg"/></entry>
        <link rel="next" href="?page=2"/></feed>"#).unwrap();
        assert_eq!(
            m.items[0].cover.as_deref(),
            Some("https://example.org/cover.jpg")
        );
        assert!(
            matches!(&m.items[0].action,Action::Download(u,kind) if u=="https://example.org/free.epub"&&kind=="epub")
        );
        assert!(
            matches!(&m.items[1].action,Action::Feed(u) if u=="https://example.org/feed/books?page=2")
        );
    }
}
