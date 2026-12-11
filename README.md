# Fed

A fast, minimal code editor built in Rust with GPUI and Tree-sitter.

## Features

- **Native GPUI rendering** — GPU-accelerated UI with low memory and CPU usage.
- **Tree-sitter + syntect highlighting** — AST highlighting and structural selection (`Alt+Shift+Up` / `Alt+Shift+Down`) for Rust, JavaScript, TypeScript/TSX, JSON, CSS, and HTML, with syntect fallback for other languages.
- **Workspaces & Split Views** — Open two separate workspaces side-by-side or split files within a workspace (`Ctrl+\`).
- **Git Integration** — Commit graph, file diff inspector, inline git blame, staging, commit/amend, fetch, pull, and push.
- **Customizable** — User and per-workspace settings, custom CSS/JSON theme import/export, live theme switcher, and customizable keybindings.
- **CLI Formatter Support** — Format on save (`Alt+Shift+F`) via `rustfmt`, `biome`, `prettier`, `ruff`, or `gofmt`.

## Building

Requires Rust (`rust-toolchain.toml`):

```powershell
cargo build --release
```

The release binary is output to `target\release\fed.exe`.
