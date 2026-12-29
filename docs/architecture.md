# How Inkterm works

Inkterm is a single Rust binary. [`main.rs`](../src/main.rs) configures the process and calls `app::run`. The application owns terminal setup, the event loop and cleanup.

## Where to make a change

| Area | Start here |
| --- | --- |
| Key bindings and prompts | [`app/input.rs`](../src/app/input.rs) |
| Library imports and JSON persistence | [`app/library.rs`](../src/app/library.rs) |
| Folder monitoring and settings | [`app/folders.rs`](../src/app/folders.rs) |
| Folder navigation, global search and file moves | [`app/browser.rs`](../src/app/browser.rs) |
| Themes and widgets | [`app/theme.rs`](../src/app/theme.rs), [`app/ui/`](../src/app/ui/) |
| File formats and metadata | [`books/mod.rs`](../src/books/mod.rs), [`books/epub.rs`](../src/books/epub.rs), [`books/fb2.rs`](../src/books/fb2.rs), [`books/pages.rs`](../src/books/pages.rs) |
| Navigation, bookmarks and search | [`reader/mod.rs`](../src/reader/mod.rs), [`reader/text.rs`](../src/reader/text.rs) |
| Comic spreads and prefetching | [`reader/pages.rs`](../src/reader/pages.rs) |
| Terminal images and transfer files | [`graphics/mod.rs`](../src/graphics/mod.rs), [`graphics/page.rs`](../src/graphics/page.rs) |
| Catalogs and downloads | [`online/mod.rs`](../src/online/mod.rs), [`online/opds.rs`](../src/online/opds.rs), [`online/transport.rs`](../src/online/transport.rs) |
| Z-Library CLI and online covers | [`online/zlib.rs`](../src/online/zlib.rs), [`online/covers.rs`](../src/online/covers.rs) |

## From file to screen

1. The Library indexes one folder. `books::import` reads metadata and creates a thumbnail when a cover is available. History for other folders stays in `library.json`. Direct file launches skip this index, the scanner and cover creation, and use a reader without a Library owner.
2. Opening a title calls `books::open`. It returns text, text with an outline and illustrations, or an ordered list of page identifiers.
3. `Reader` restores the saved position. The UI supplies the available dimensions, and the reader determines page boundaries or comic spreads.
4. Ratatui draws text and widgets. The graphics module draws half-block cells directly or sends Kitty commands after the text frame.

Text bookmarks and reading positions are **UTF-8 byte offsets** into the extracted text. PDF and comic positions are **zero-based page indices**. A displayed page number can change after a resize, so it should never be persisted as a text position.

## Background work

The event loop owns application state. Directory scans return new books to the loop, online requests run in a cancellable job, and image prefetch uses up to two background workers. A page that is not ready can still block a turn.

For local Kitty sessions, a prepared page may own a temporary RGB file instead of a pixel buffer. When profiling memory, report reader RSS, temporary storage and terminal memory separately.

## Tests

Run `cargo test --locked` for the full suite. To focus on one area, use `cargo test --locked reader::`, `cargo test --locked graphics::` or `cargo test --locked online::`. See [Contributing](../CONTRIBUTING.md) for manual checks with an isolated library.
