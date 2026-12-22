# <img src="assets/inkterm.svg" width="48" alt=""> Inkterm

[Screenshots](#screenshots) · [Quick start](#quick-start) · [Z-Library CLI](#z-library-cli) · [User guide](docs/usage.md) · [Contributing](CONTRIBUTING.md) · [MIT license](LICENSE)

Read ebooks, documents and comics in the terminal. Built with Rust and Ratatui, Inkterm combines a local **Library** with an **Online** catalog browser.

- Watch a folder for new books. Browse subfolders by cover or search the whole library.
- Read in single-page, two-page or fullscreen mode. Save bookmarks and resume where you left off.
- Search text, jump to chapters and view embedded EPUB illustrations.
- Browse Project Gutenberg, Z-Library and OPDS catalogs, then download books to your library.
- Preview seven built-in themes or edit a custom palette while you read.

## Screenshots

**Library** · Browse covers and resume a book where you left off.

![Inkterm’s fullscreen Library in Kitty showing four covers and a resume marker on Neuromancer](assets/screenshots/library.webp)

**EPUB** · *Neuromancer* by William Gibson in two-page mode.

![Chapter one of Neuromancer laid out across two pages with page numbers at the bottom](assets/screenshots/neuromancer.webp)

**CBZ** · *Absolute Batman* #2. Inkterm gives a wide page the entire spread.

![The red and black title page of Absolute Batman issue 2 with Inkterm’s page counter and keyboard controls visible](assets/screenshots/absolute-batman.webp)

<sub>Captured in a fullscreen Kitty terminal with Inkterm’s Midnight theme. The featured text and artwork belong to their respective rights holders and are excluded from Inkterm’s MIT license.</sub>

## Quick start

Install [stable Rust](https://rustup.rs/), then run this from the repository root to try the included user guide as your first book:

```sh
cargo run --release --locked -- docs/usage.md
```

The guide opens directly in the reader. Press `c` to browse headings, `Esc` to return to the Library or `q` to save and quit. Omit the path to reopen your library, or pass multiple files and directories after `--`:

```sh
cargo run --release --locked -- ~/Books ./notes.md
```

To install the `inkterm` command:

```sh
cargo install --path . --locked
inkterm "My Book.epub"
inkterm ~/Books
```

Passing a directory adds it to your [watched folders](docs/usage.md#watched-folders). Inkterm scans its subfolders and remembers it across launches. Run `inkterm` without arguments to return to the library.

### Linux file managers

After installing the command, install `desktop-file-utils` from your distribution and run this from the checkout:

```sh
sh packaging/linux/install.sh
```

Right-click a supported document and choose **Open With → Inkterm**. The installer adds a launcher and icon for your user and leaves existing file associations in place. It uses Kitty if installed, otherwise it asks the desktop to start a terminal. See the [user guide](docs/usage.md#opening-files) for details.

## Formats and requirements

| Feature | Runtime requirement |
| --- | --- |
| EPUB, DOCX, Markdown, HTML, plain text, CBZ | Built in |
| PDF | Poppler (`pdfinfo`, `pdftoppm`; `pdftohtml` for outlines) |
| CBR | `unrar` |
| Gutenberg, OPDS and direct URLs | `curl` |
| [Z-Library](docs/usage.md#z-library) | [heartleo/zlib](https://github.com/heartleo/zlib) on `PATH`; run `zlib login` once |

Run directly in Kitty for full-resolution covers, PDFs and comics. Terminals without Kitty graphics use a color half-block preview. Set `INKTERM_KITTY=1` to force Kitty graphics or `INKTERM_KITTY=0` to disable them.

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
| `a` / `r` | Import a file or folder / refresh the library |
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
