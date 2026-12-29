# Contributing to Inkterm

## Getting started

Fork the repository, clone your fork and create a branch for one change. The [architecture guide](docs/architecture.md) maps features to source files.

Use stable Rust with `rustfmt` and `clippy`:

```sh
rustup component add rustfmt clippy
cargo run --locked -- docs/usage.md
```

Optional system tools for PDF, CBR and online support are listed in the [README](README.md#formats-and-requirements).

## Before opening a pull request

Run these checks from the repository root:

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
cargo package --locked --allow-dirty
```

Commit `Cargo.lock` with dependency changes. The automated checks do not need a running terminal, online account, or personal book collection.

Explain the user-visible effect and how you tested it. Add regression coverage for bug fixes where practical. Keep fixtures small and use material you can redistribute. Update the [user guide](docs/usage.md) for changes to controls or settings.

## Manual checks

On Linux, use a temporary library to try local changes without modifying your usual library:

```sh
test_data="$(mktemp -d)"
XDG_DATA_HOME="$test_data/data" XDG_CONFIG_HOME="$test_data/config" cargo run --release --locked -- docs
XDG_DATA_HOME="$test_data/data" XDG_CONFIG_HOME="$test_data/config" INKTERM_KITTY=0 cargo run --release --locked
```

In the first session, open `usage.md` from the Library, turn a page, add a bookmark and quit. In the second session, reopen it and check the saved position and bookmark. For rendering changes, also try an illustrated book in a direct Kitty session and with `INKTERM_KITTY=0`. Check a resize, then switch between single-page and two-page views.

## Reporting issues

When reporting a bug, include the terminal, OS, file format, steps to reproduce, and what you expected to see.

For security issues, see [SECURITY.md](SECURITY.md). Contributions are licensed under the project's [MIT license](LICENSE).
