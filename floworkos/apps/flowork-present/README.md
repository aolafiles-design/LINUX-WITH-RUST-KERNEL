# Flowork Presentation Stage

Native Rust/Slint replacement for the GTK3/WebKit2 presentation popup.

## Usage

```text
flowork-present [--title TITLE] [--file PATH | --stdin | CONTENT]
```

Markdown can be provided from a file, standard input, or as an argument.
Headings, paragraphs, lists, quotes, tables, fenced code blocks, horizontal
rules, and raw SVG blocks are rendered in the native window. `A-` and `A+` adjust
the text size, `Copy` copies the original content with `wl-copy` or `xclip`,
and `Escape` closes the window.

## Build

```bash
cargo fmt -- --check
cargo test --locked
cargo build --release --locked
./build.sh
```

The build script installs `target/release/flowork-present` at
`/opt/floworkos/bin/flowork-present`.
