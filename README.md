# <img src="assets/inkterm.svg" width="48" alt=""> Inkterm

[Quick start](#quick-start) · [Screenshots](#screenshots) · [Z-Library CLI](#z-library-cli) · [User guide](docs/usage.md) · [Contributing](CONTRIBUTING.md) · [MIT license](LICENSE)

Read ebooks, documents and comics in the terminal. Built with Rust and Ratatui, Inkterm combines a local **Library** with an **Online** catalog browser.

> **Compatibility:** Inkterm targets **Linux and macOS**. Windows is unsupported. For full-resolution covers, illustrations, PDFs and comics, use a terminal that supports the Kitty graphics protocol, such as [Kitty](https://sw.kovidgoyal.net/kitty/), [Ghostty](https://ghostty.org/) or [WezTerm](https://wezterm.org/). Other terminals can still display text and use colored block characters for images.

- Watch a folder for new books. Browse subfolders by cover or search the whole library.
- Read in single-page, two-page or fullscreen mode. Save bookmarks and resume where you left off.
- Search text, jump to chapters and view embedded EPUB and FictionBook illustrations.
- Browse Project Gutenberg, Z-Library and OPDS catalogs, then download books to your library.
- Preview seven built-in themes or edit a custom palette while you read.

## Quick start

With [Rust and Cargo](https://rustup.rs/) installed, run this from any directory to install Inkterm from [crates.io](https://crates.io/crates/inkterm):

```sh
cargo install inkterm
```

Run `inkterm` to open the Library, or pass a file or folder:

```sh
inkterm abc.txt         # Read temporarily
inkterm "My Book.epub"  # Works with any supported document
inkterm novel.fb2.zip   # Read a compressed FictionBook directly
inkterm ~/Books         # Set the Library folder and scan its subfolders
```

Opening a file directly or through **Open With** starts a temporary reader. `Esc` or `q` exits without changing your Library, bookmarks or reading progress. To resume a book, run `inkterm` and select it from the Library. Inkterm remembers [one Library folder](docs/usage.md#watched-folders) across launches.

If a dependency fails to build, try `cargo install inkterm --locked` to use the versions tested with the release. See [runtime requirements](#formats-and-requirements) for PDF, CBR and online support, or [Linux file managers](#linux-file-managers) to add **Open With → Inkterm**.

## Screenshots

**Library** · Browse covers and resume a book where you left off.

![Inkterm’s fullscreen Library in Kitty showing four covers and a resume marker on Neuromancer](assets/screenshots/library.webp)

**EPUB** · *Neuromancer* by William Gibson in two-page mode.

![Chapter one of Neuromancer laid out across two pages with page numbers at the bottom](assets/screenshots/neuromancer.webp)

**CBZ** · *Absolute Batman* #2. Inkterm gives a wide page the entire spread.

![The red and black title page of Absolute Batman issue 2 with Inkterm’s page counter and keyboard controls visible](assets/screenshots/absolute-batman.webp)

<sub>Captured in a fullscreen Kitty terminal with Inkterm’s Midnight theme. The featured text and artwork belong to their respective rights holders and are excluded from Inkterm’s MIT license.</sub>

## Install from source

To build the latest code from GitHub:

```sh
git clone https://github.com/hellblazeerr/inkterm.git
cd inkterm
cargo install --path . --locked
inkterm docs/usage.md
```

## Linux file managers

The optional launcher works with either installation method. Install `desktop-file-utils` from your distribution, [clone the repository](#install-from-source) if needed, and run this from its root:

```sh
sh packaging/linux/install.sh
```

Right-click a supported document and choose **Open With → Inkterm**. The installer adds a launcher and icon for your user and leaves existing file associations in place. It uses Kitty if installed, otherwise it asks the desktop to start a terminal. See the [user guide](docs/usage.md#opening-files) for details.

## Formats and requirements

| Feature | Runtime requirement |
| --- | --- |
| EPUB, [FB2 and FB2.ZIP](docs/usage.md#fictionbook), DOCX, Markdown, HTML, plain text, CBZ | Built in |
| PDF | Poppler (`pdfinfo`, `pdftoppm`; `pdftohtml` for outlines) |
| CBR | `unrar` |
| Gutenberg, OPDS and direct URLs | `curl` |
| [Z-Library](docs/usage.md#z-library) | [heartleo/zlib](https://github.com/heartleo/zlib) on `PATH`; run `zlib login` once |

Inkterm detects Kitty, Ghostty and WezTerm automatically. Run directly in the terminal for full-resolution images. Inside tmux or GNU Screen, Inkterm defaults to half-block previews. Set `INKTERM_KITTY=1` to force the graphics protocol or `INKTERM_KITTY=0` to disable it.

### Z-Library CLI

Z-Library is optional. Install [heartleo/zlib](https://github.com/heartleo/zlib#install) on your `PATH`, then sign in from your terminal:

```sh
zlib version
zlib login
```

Inkterm uses the CLI's saved session. The direct integration was tested with `zlib` v0.0.17 and requires no OPDS bridge. `curl` is used for cover previews.

1. Press `Tab` to open **Online**, then `Z` to search by title or author. Submit an empty search to browse popular books.
2. Press `/` to filter the current results by language, format or other metadata.
3. Press `Enter` to download and read, or `d` to save for later. Both keep a [local copy](docs/usage.md#storage) and use your account's download allowance for new downloads.

See the [catalog guide](docs/usage.md#z-library) for pagination and optional OPDS bridge setup.

## Essential controls

| Key | Action |
| --- | --- |
| `a` / `r` | Set the Library folder / refresh the Library |
| `Enter` on a folder | List its [books and subfolders](docs/usage.md#folders-and-series) |
| `M` | Move a book to a directory on disk |
| `o` in Online | Open an OPDS catalog URL |
| `Tab` | Switch between Library and Online |
| `Enter` | Open the selected item |
| `/` | Search the library, filter catalog results or find text in a book |
| `←` / `→` | Turn pages; pan when zoomed in |
| `1` / `2` | Show one page / toggle a spread |
| `f` | Toggle fullscreen reading |
| `b` / `B` | Toggle a bookmark / browse bookmarks |
| `t` / `T` | Open the [live theme picker](docs/usage.md#themes). Preview with `↑` / `↓`, save with `Enter` |
| `Esc` / `q` | Go back / save and quit |

The [user guide](docs/usage.md) covers all shortcuts, themes, storage and catalog setup.

## Contributing

Start with the [contribution guide](CONTRIBUTING.md) for local checks and the [source map](docs/architecture.md) for where to make a change. For sensitive reports, follow the [security policy](SECURITY.md).

## License

Inkterm is available under the [MIT license](LICENSE).
