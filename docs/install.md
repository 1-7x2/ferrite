# Installing Ferrite

Ferrite ships as a single native binary (`ferrite` / `ferrite.exe`) compiled from zero-dependency Rust. To run compiled Ferrite programs (`ferrite run`, `ferrite test`, `ferrite repl`), you also need `rustc` on `PATH` (from [rustup.rs](https://rustup.rs)). Static commands (`check`, `fix`, `lint`, `fmt`, `build`, `lsp`, `gbnf`, `init`) work even without `rustc`.

## Quick install (recommended)

**Windows** (PowerShell):

```powershell
irm https://raw.githubusercontent.com/1-7x2/ferrite/main/install.ps1 | iex
```

**macOS and Linux** (terminal):

```bash
curl -fsSL https://raw.githubusercontent.com/1-7x2/ferrite/main/install.sh | sh
```

Both scripts fetch `SHA256SUMS` from the latest GitHub Release, download the matching binary, verify its SHA-256 checksum, and install it to:

- **Windows:** `%LOCALAPPDATA%\Ferrite\bin\ferrite.exe` (and adds it to your user `PATH`)
- **macOS / Linux:** `~/.local/bin/ferrite` (override with `FERRITE_INSTALL_DIR=/usr/local/bin`)

Run the same command again any time to update to the latest release.

### Verify installation

Open a new terminal and run:

```bash
ferrite --version
```

## Manual download

Download the binary for your OS directly from [Releases](https://github.com/1-7x2/ferrite/releases/latest) and verify it against `SHA256SUMS`:

| Platform | Asset |
| --- | --- |
| Windows (x64) | `ferrite-<version>-windows-x64.exe` |
| macOS (Apple Silicon) | `ferrite-<version>-macos-arm64` |
| macOS (Intel) | `ferrite-<version>-macos-x64` |
| Linux (x64) | `ferrite-<version>-linux-x64` |
| Browser WASM core | `ferrite-<version>-wasm.wasm` |
| Constrained decoding grammar | `ferrite-<version>.gbnf` |

On macOS or Linux, make the downloaded file executable (`chmod +x ferrite-*`) and move it onto your `PATH` as `ferrite`. On Windows, unsigned binaries may show a SmartScreen prompt the first time.

## Build from source

Requires Rust stable (`rustc` + `cargo`, edition 2021). Zero external crates are downloaded:

```bash
git clone https://github.com/1-7x2/ferrite.git
cd ferrite
cargo build --manifest-path compiler/Cargo.toml --release --bin ferrite
./compiler/target/release/ferrite --version
```

Optionally install the binary onto Cargo's `PATH`:

```bash
cargo install --path compiler
```

## Try in your browser (no install)

Open the hosted [Ferrite WASM Playground](https://1-7x2.github.io/ferrite/) — or clone the repo and double-click `playground/index.html` directly (works offline over `file://` with zero server).

## VS Code extension

Open `editors/vscode/` in VS Code (or build with `npm install && npm run build`) for `.fer` syntax highlighting, snippets, and live diagnostics, formatting, hover types, dot-completion, and Quick Fixes via `ferrite lsp`.

## Uninstall

- **Windows:** delete `%LOCALAPPDATA%\Ferrite` and remove `%LOCALAPPDATA%\Ferrite\bin` from your user `PATH`.
- **macOS / Linux:** `rm -f ~/.local/bin/ferrite` (or `cargo uninstall ferrite-compiler` if installed via Cargo).
