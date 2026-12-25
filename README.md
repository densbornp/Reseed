# Reseed

Back up the list of programs installed on your Linux system and reinstall them on the
same or another system. Native desktop app written in Rust with
[iced](https://github.com/iced-rs/iced).

## Status

Early development. Reseed can list your installed programs, but **backup and restore are
not built yet**.

- [x] 1. List programs: dnf packages, Flatpaks and AppImages
- [ ] 2. Export and import backups
- [ ] 3. Restore on Fedora
- [ ] 4. apt, pacman and zypper, and restoring across distributions
- [ ] 5. Packages and releases

## Build and run

You need Rust 1.92 or newer.

```bash
cargo run --release
```

The finished program is `target/release/reseed`.

## What it lists

| Source | Listed |
| --- | --- |
| System packages | What you or the installer asked for, without automatic dependencies. dnf only for now. |
| Flatpak | Apps from user and system installations, without runtimes |
| AppImage | Files in `~/AppImages`, `~/Applications`, `~/.local/bin`, `~/bin`, `~/Desktop`, `~/Downloads` and `/opt`, and AppImages started by your own menu entries |

**Apps** shows programs that have a menu entry. **All packages** adds command line tools,
libraries, fonts and everything else.

Reseed only reads. It needs no root rights and never starts the AppImages it finds.

## Shortcuts

| Key | Action |
| --- | --- |
| `Ctrl+F` | Search |
| `Esc` | Clear the search |
| `Ctrl+R`, `F5` | Scan again |

## Development

- `crates/reseed-core`: finds programs, no GUI code
- `crates/reseed-app`: the desktop app

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo run --release -p reseed-core --example scan   # counts and timings in the terminal
```

Save a screenshot of the window (more options in `crates/reseed-app/src/dev.rs`):

```bash
RESEED_SCREENSHOT=shot.png cargo run --release --features screenshot
```

## License

[MIT](LICENSE)
