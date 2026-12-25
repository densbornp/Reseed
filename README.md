# Reseed

Back up the list of programs installed on your Linux system and reinstall them on the
same or another system. Native desktop app written in Rust with
[iced](https://github.com/iced-rs/iced).

## Status

Early development. Reseed can back up your programs and restore them, also on another
distribution. There are no finished packages to download yet.

- [x] 1. List programs: dnf packages, Flatpaks and AppImages
- [x] 2. Export and import backups
- [x] 3. Restore on Fedora
- [x] 4. apt, pacman and zypper, and restoring across distributions
- [ ] 5. Packages and releases

## Distributions

| Family | Package manager | Tested with |
| --- | --- | --- |
| Fedora, RHEL and relatives | dnf 4 and 5 | Fedora 45, AlmaLinux 9 |
| Debian, Ubuntu and relatives | apt | Debian 13 |
| Arch and relatives | pacman | Arch Linux |
| openSUSE | zypper | Tumbleweed |

Flatpaks and AppImages work on all others too.

## Build and run

You need Rust 1.92 or newer.

```bash
cargo run --release
```

The finished program is `target/release/reseed`.

## What it lists

| Source | Listed |
| --- | --- |
| System packages | What you or the installer asked for, without automatic dependencies. |
| Flatpak | Apps from user and system installations, without runtimes |
| AppImage | Files in `~/AppImages`, `~/Applications`, `~/.local/bin`, `~/bin`, `~/Desktop`, `~/Downloads` and `/opt`, and AppImages started by your own menu entries |

**Apps** shows programs that have a menu entry. **All packages** adds command line tools,
libraries, fonts and everything else.

Reseed never runs as root and never starts the AppImages it finds.

## Backups

**Installed** → tick programs → **Back up**. All apps are ticked at first. The backup is

- a small `.json` file with the list, or
- a `.zip` archive with the same list as `backup.json`, if you include the AppImage files.

Many AppImages don't say where they came from. You can add a download link for those; Reseed
remembers it in `~/.config/reseed/config.json`.

## Restoring

**Restore** → open a backup → tick programs → **Install**. Reseed first shows the exact
commands and downloads, and only starts after you confirm.

| Source | How |
| --- | --- |
| System packages | One installation with your package manager through `pkexec`, which asks for your password |
| Flatpak | From the same remote, for you or the whole system as before. Flathub is set up if it is missing. |
| AppImage | From the backup, its update information or your link, into `~/AppImages` (or `~/Applications` if only that exists) |

- On another distribution, system packages with the same name are found by themselves. For all
  others, click the row to search for a replacement.
- Packages from the AUR are listed, but have to be installed by hand.
- Programs are installed in their current version, not the one from the backup.
- Restoring never removes programs and never replaces AppImages.
- Missing package repositories and Flatpak remotes other than Flathub are only named: adding
  one means trusting its owner, so that is up to you.
- AppImages get no menu entry.

## Shortcuts

| Key | Action |
| --- | --- |
| `Ctrl+F` | Search |
| `Esc` | Clear the search |
| `Ctrl+R`, `F5` | Scan again |
| `Ctrl+S` | Back up the ticked programs |
| `Ctrl+O` | Open a backup |

## Development

- `crates/reseed-core`: finds and installs programs, reads and writes backups, no GUI code.
  Each package manager has its own file in `src/manager`.
- `crates/reseed-app`: the desktop app

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo run --release -p reseed-core --example scan   # counts and timings in the terminal
cargo run --release -p reseed-core --example backup -- test.json   # back up and compare
cargo run --release -p reseed-core --example restore -- test.json  # show what would be installed
```

Save a screenshot of the window (more options in `crates/reseed-app/src/dev.rs`):

```bash
RESEED_SCREENSHOT=shot.png cargo run --release --features screenshot
```

## License

[MIT](LICENSE)
