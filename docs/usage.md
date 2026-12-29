# Using Inkterm

[Quick start](../README.md) · [Controls](#controls) · [Reading](#reading) · [Themes](#themes) · [Watched folders](#watched-folders) · [Online catalogs](#online-catalogs) · [Storage](#storage)

## Opening files

`inkterm abc.txt` opens a temporary reader at the beginning of the file. Quote paths with spaces: `inkterm "Volume 2.cbz"`. Bookmarks last only for this session. `Esc` in the normal reader or `q` exits. This also applies to **Open With** and to files already in the Library. Your saved theme still applies.

Run `inkterm` and open a book from the Library to resume reading and save progress. Use `inkterm ~/Books` to select a different Library folder. Pass only one file or directory per launch.

On Linux, follow the [desktop installation instructions](../README.md#linux-file-managers) to open ebooks, PDFs, comics, DOCX, Markdown, HTML and text files from a file manager. The installer records the executable path. Rerun it after moving the executable or changing terminal setups.

To remove the launcher and icon while keeping the command and your books:

```sh
data="${XDG_DATA_HOME:-$HOME/.local/share}"
rm -f "$data/applications/inkterm.desktop" "$data/icons/hicolor/scalable/apps/inkterm.svg"
update-desktop-database "$data/applications"
```

### FictionBook

Use `inkterm novel.fb2` or `inkterm novel.fb2.zip` to read a FictionBook directly. A `.fb2.zip` archive must contain exactly one `.fb2` document. Inkterm reads it in memory without extracting files to disk. The uncompressed XML size limit is 128 MiB.

The Library uses the book title, authors and embedded cover when available. Press `c` to browse chapter titles and `/` to search. Embedded raster illustrations appear in the text. To keep bookmarks and progress, open the book from the Library. UTF-8 and declared legacy encodings such as Windows-1251 are supported.

## Controls

### General

| Key | Action |
| --- | --- |
| `Tab` | Switch Library / Online |
| `t` / `T` | Open the theme picker, including while reading |
| Arrows or `h j k l` | Move selection |
| `Enter` | Open selection or save a downloadable edition |
| `Esc` | Return to previous view or clear a filter |
| `q` | Save position and quit |

### Library and Online

| Key | Action |
| --- | --- |
| `a` in Library | Set the Library folder |
| `r` in Library | Check saved files, repair missing or damaged covers and rescan the Library folder |
| `f` in Library | Show only [folders and series](#folders-and-series), or return home |
| `M` on a book | Move the file to another directory |
| `s` in Online | Search Project Gutenberg by title or author |
| `Z` in Online | Search Z-Library directly, or submit an empty query for popular books |
| `z` in Online | Set or replace the Z-Library OPDS bridge URL |
| `o` / `u` in Online | Enter an OPDS 1.x Atom feed or a direct file URL |
| `/` anywhere in Library | Search all books and folders. Enter keeps results; Esc returns to the previous view |
| `/` on the Online home screen | Search Project Gutenberg and your configured Z-Library bridge |
| `/` inside a list | Search names and details live. Press Enter to keep results |

### Reader

| Key | Action |
| --- | --- |
| `Space` / `PgDn`, `PgUp` or `←` / `→` | Turn a page or a whole spread |
| `2` / `1` | Toggle the two-page spread / force single-page mode |
| `f` or `F11` in the reader | Toggle fullscreen reading. Page numbers stay visible; the title and help bar are hidden. `Esc` restores the normal view |
| `b` | Add or remove a bookmark on the current page (left page in a spread). A ★ marks saved pages, including in fullscreen |
| `B` | Browse this book’s bookmarks. Use `↑` / `↓` to select, `Enter` to jump, `d` or `Delete` to remove, `Esc` to close |
| `c` | Toggle the contents panel. Select with `↑↓` or `j k`, jump with `Enter`, dismiss with `Esc` |
| `g` / `G` | First / last |
| `n` / `N` | Next / previous page or spread. With Find results, move to the next / previous match instead |
| `/` in text | Find text. Submit an empty search to clear highlights and restore page navigation with `n` / `N` |
| `w` on image pages | Toggle fit width / fit whole page |
| `+`, `-`, `0` on image pages | Zoom in, out, reset to whole page; arrows pan while zoomed |

## Reading

The reader opens in two-page mode at 104 terminal columns or wider. You can enable it manually at 69 columns. Text pages reflow around the current reading position on resize. The contents panel uses EPUB navigation, PDF bookmarks (with Poppler's `pdftohtml`), DOCX heading styles, or detected text headings. For books without an outline, it lists page numbers.

Find is case-insensitive and treats punctuation literally. Each theme uses distinct colors for the current match and other matches, including repeated words on one line and phrases split across a page turn. Image pages (PDF and comics) do not support text Find.

CBR and CBZ layout adapts to each image. Landscape pages always appear alone, fitted to the screen. In two-page mode, only consecutive portrait pages share a spread. In single-page mode (`1`), portrait pages fill the width; use `↑` and `↓` to scroll. `w` overrides the fit for the current page. Use `PgUp` / `PgDn` to change pages at any zoom.

PDF pages include their original text, images and layout. EPUB text reflows around local raster illustrations (JPEG, PNG, GIF, WebP and BMP), including single images inside SVG wrappers. Complex SVG drawings and CSS layouts are not reproduced. DOCX uses text extraction and Markdown is displayed as source. Use unencrypted files.

## Themes

Press `t` or `T` to open the picker in Library, Online or the reader. Move with `↑` / `↓` or `k` / `j` to preview a palette immediately. The check mark indicates the theme you started with. Press `Enter` to apply or `Esc` to cancel. The picker also accepts `Home` / `End` and `Tab` / `Shift+Tab`.

The five swatches show **background, border, accent, highlight and text**, from left to right. The Translucent background uses your terminal's current background and opacity.

`Enter` saves any of the eight themes in `settings.json` beside `library.json`. Inkterm restores it on launch. `Esc` or `q` closes the picker without saving the preview. AMOLED uses near-black in Kitty to avoid matching a transparent black background. **Translucent** uses the terminal's default background and opacity. Theme colors do not recolor images or PDF pages.

### Custom theme

Open the picker once to create `theme.json` in the system config directory. On Linux this is `$XDG_CONFIG_HOME/inkterm/theme.json` or `~/.config/inkterm/theme.json`. Press `End` in the picker to preview **Custom** and see the path.

Edit the file in your preferred editor. For example, this gives the reader a black background, lavender accents and gold highlights:

```json
{
  "bg": "#000000",
  "panel": "#14111D",
  "text": "#F5F1FF",
  "muted": "#B3AAC8",
  "accent": "#D4AFFF",
  "on_accent": "#231634",
  "highlight": "#FFCE75",
  "border": "#665281",
  "covers": ["#392B4B", "#233D47", "#50363E", "#314D45"]
}
```

Use `#RRGGBB` colors or `"Reset"` for the terminal default. `on_accent` is text on selected items; `covers` sets the four placeholder cover colors. Omitted fields use the starter palette.

Saving the file refreshes the preview or active Custom theme within half a second. Invalid edits keep the last working palette. Select Custom to see errors. `Esc` cancels a theme selection, not edits made in your editor.

## Folders and series

Home shows folders first, sorted A–Z by name, followed by books sorted A–Z by displayed title. Numbers sort naturally, so Volume 2 comes before Volume 10.

Home mirrors the contents of each watched directory. If you watch `~/Documents`, `Documents/Novel.epub` appears as a cover, and `Documents/Series/Volume 1.epub` appears inside a **Series** tile. Folders with books deeper inside retain their subfolders. The `Documents` directory itself is available through `f`. Use the arrow keys or `h j k l` to navigate, `Enter` to open and `Esc` to go up one level. Volumes sort by title in reading order: Volume 2 precedes Volume 10.

Press `/` from home or inside a folder to search across the library by title, filename, extension, or folder name. Results update when a background scan finishes. Press `Enter` to navigate results, then `Esc` to return to your previous location.

**Organize files on disk.** Open a disk folder and press `N` to create a subfolder. To move a book, select it and press `M`. The prompt starts with its current directory. Append a subfolder name or edit the destination, then press `Enter`. Inkterm creates missing directories and preserves the filename, reading position and bookmarks. Moves require hard-link support on the same filesystem. Existing files are never overwritten.

Moves are limited to destinations inside the Library folder.

## Watched folders

Press `a` or run `inkterm ~/Documents` to choose one Library folder. Inkterm scans its subfolders at launch and on refresh, skipping hidden directories and symlinks. It checks for changes every two seconds in the background. Any supported file placed inside this folder can appear in the Library on the next scan, independently of temporary reading.

At startup and when you press `r`, Inkterm checks saved paths inside the active folder. Missing files lose their library entry, reading position and bookmarks. Permission errors leave entries intact. Connect removable drives before starting Inkterm or refreshing.

Switching folders leaves your files and saved history in place. Switch back to see previous progress. Older configurations use the first entry from `folders`; the next settings save stores the active path as `folder` in `settings.json`.

## Online catalogs

Open **Online** with `Tab`. Select **OPDS Catalog** or press `o` to enter a feed URL. Press `s` to search Project Gutenberg or `u` to paste a direct download URL. Select a downloadable edition and press `Enter` to save it to the Library.

Highlight a book to preview its cover beside the results. Inkterm uses `curl` to fetch artwork from Z-Library, Gutenberg and OPDS catalogs. It caches up to 24 previews in memory and shows the title when artwork is unavailable.

OPDS support covers public navigation feeds and EPUB, FB2, FB2.ZIP, PDF, plain text and CBZ acquisition links. Direct URLs must end in a supported extension. Catalog feeds are limited to 16 MiB and book downloads to 256 MiB. The animated footer shows the current operation and, when space allows, elapsed time. Press `Esc` to cancel a transfer and discard its partial file.

### Z-Library

Install [heartleo/zlib](https://github.com/heartleo/zlib#install) on your `PATH` (tested with v0.0.17). Run `zlib login` in a terminal. Inkterm uses the CLI's saved session.

Choose **Online → Z-Library** or press `Z` in Online. Enter a title or author, or submit a blank search to browse popular books. Only supported formats appear. Choose **Next page** for more search results and `Esc` to go back.

Each title lists its language, format, year, file size, authors, publisher, page count and ISBN when available. Press `/` to filter the current page by any of these details, such as `Spanish` or `EPUB`.

Press `Enter` on an edition to download it to the Library and start reading, or `d` to save it for later. Reopening the same edition uses the local copy. Press `Esc` while reading to return to the results. The CLI uses your account's download allowance.

#### Optional OPDS bridge

Press `z` in Online to configure a separate Z-Library bridge. Once configured, it appears as **OPDS Bridge**. Enter its catalog URL, for example `http://localhost:8000/opds` if that is where your local bridge runs. This is not the Z-Library website URL. The bridge must serve Atom feeds, accept `GET /opds/search?q=...` and provide OPDS acquisition links. Configure authentication on the bridge itself.

Enter a query to search, or submit an empty query to browse. The URL is stored in `zlibrary.url` in the app data directory. `INKTERM_ZLIB_OPDS` overrides it on launch. Once configured, Online home searches also send the query to this bridge.

## Storage

Library metadata and covers live in the OS local data directory (`$XDG_DATA_HOME/inkterm` or `~/.local/share/inkterm` on Linux). Local imports reference the original files. Positions are saved on leaving the reader. Bookmarks are saved when you add or remove them.

New downloads go to the Library folder, or the app data directory if no folder is selected. To override this, close Inkterm and add `"download_dir": "~/Documents/Books"` to `settings.json` beside `library.json`, keeping the other fields. Use an absolute path or `~/`. Downloads outside the active folder stay on disk and can be read temporarily, but only files in the active folder appear in the Library.

Upgrading from tuiRead? Inkterm continues using each existing `tuiread` data or config directory if its `inkterm` counterpart is absent. The old `TUIREAD_KITTY` and `TUIREAD_ZLIB_OPDS` variables remain valid when their `INKTERM_` equivalents are unset.
