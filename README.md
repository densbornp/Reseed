# Reseed

Back up the list of programs installed on your Linux system and reinstall them on the
same or another system. Native desktop app written in Rust with
[iced](https://github.com/iced-rs/iced).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/installed-dark.png">
  <img src="docs/screenshots/installed.png" alt="List of installed programs with their version, origin and package type">
</picture>

| Restore a backup from another computer | See every command before it runs |
| --- | --- |
| ![Programs of a backup, marked as installed, available or without a match](docs/screenshots/restore.png) | ![Dialog that lists the commands of an installation](docs/screenshots/review.png) |

The programs in the pictures are made up.

## Install

Download a package from the [releases](https://github.com/densbornp/Reseed/releases)
(x86_64):

| System | File | Install |
| --- | --- | --- |
| Debian 12, Ubuntu 22.04 or newer | `.deb` | `sudo apt install ./reseed_*_amd64.deb` |
| Fedora | `.rpm` | `sudo dnf install ./reseed-*.x86_64.rpm` |
| openSUSE | `.rpm` | `sudo zypper install --allow-unsigned-rpm ./reseed-*.x86_64.rpm` |
| Arch and all others | `.AppImage` | `chmod +x Reseed-*.AppImage`, then start it |
| | `.tar.gz` | Unpack it and start `reseed` |

The packages are not signed. `SHA256SUMS.txt` in the release has their checksums:
`sha256sum --check --ignore-missing SHA256SUMS.txt`.

## Distributions

| Family | Package manager | Tested with |
| --- | --- | --- |
| Fedora, RHEL and relatives | dnf 4 and 5 | Fedora 45, AlmaLinux 9 |
| Debian, Ubuntu and relatives | apt | Debian 13, Ubuntu 22.04 |
| Arch and relatives | pacman | Arch Linux |
| openSUSE | zypper | Tumbleweed |

Flatpaks and AppImages work on all others too.

## Build from source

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
| AppImage | Files in `~/AppImages`, `~/Applications`, `~/.local/bin`, `~/bin`, `~/Desktop`, `~/Downloads` and `/opt`, and AppImages started by your own menu entries. More folders: **Settings** |

**Apps** shows programs that have a menu entry. **All packages** adds command line tools,
libraries, fonts and everything else.

The button in a row opens the web page of the project: its source code on GitHub, GitLab or
another code host if known, otherwise its website. Point at it to see the address. Reseed takes
it from the package or the app's own description and asks nobody on the internet. Few AppImages
contain one. The addresses are also saved in the backup, so you can look up programs that can't
be installed automatically.

Reseed never runs as root and never starts the AppImages it finds.

## Shell setup

**Shell** sets up a fixed selection for the terminal:

| Part | From |
| --- | --- |
| zsh, and Git if it is missing | Your package manager |
| [Oh My Zsh](https://ohmyz.sh) with the plugins git, docker, docker-compose, [zsh-autosuggestions](https://github.com/zsh-users/zsh-autosuggestions) and [zsh-syntax-highlighting](https://github.com/zsh-users/zsh-syntax-highlighting) | GitHub, into `~/.oh-my-zsh` |
| The prompt [Starship](https://starship.rs), with a preset if you like | GitHub, into `~/.local/bin` |
| [Nerd Fonts](https://www.nerdfonts.com) of your choice | GitHub, into `~/.local/share/fonts/NerdFonts` |

![Page with the parts of the shell setup and the presets for the prompt](docs/screenshots/shell.png)

- Only what is missing is installed, and you see all steps first.
- Your own lines and plugins in `.zshrc` stay. Reseed keeps a copy of `.zshrc` and
  `starship.toml` before it changes them, named `….before-reseed-<date>`.
- zsh becomes your default shell unless you untick it. Log out and in afterwards.
- Nerd Fonts that are already installed are marked, no matter how they were installed.
- Choose the new font in the settings of your terminal.
- **Remove…** removes the parts you choose, also if they were not installed by Reseed. Files in
  your home folder go to the trash, and only the lines for these parts leave `.zshrc`. If zsh
  was your default shell, bash takes its place before zsh is removed. zsh stays if another
  account or package needs it, and Git always stays.
- Starship and the fonts are checked with the checksums that GitHub shows for them. They are not
  updated automatically.

## New versions

Reseed asks GitHub at startup whether there is a new version. It sends nothing about you or
your system. You can turn this off in **Settings**.

**Get version …** shows what has changed since your version and installs the new one after you
confirm:

| Installed as | Updated by |
| --- | --- |
| `.deb`, `.rpm` | Downloading the package and installing it with your package manager, which asks for your password |
| `.AppImage` | Replacing the file. It keeps its name. |
| `.tar.gz` or built from source | Not possible; Reseed opens the web page of the release |

Downloads are checked with the `SHA256SUMS.txt` of the release. The packages have no signature,
so this protects against damaged downloads, but not if somebody takes over the GitHub project.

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
| AppImage | From the backup, its update information or your link, into `~/AppImages` (or `~/Applications` if only that exists), or the folder in **Settings** |

- On another distribution, system packages with the same name are found by themselves. For all
  others, click the row to search for a replacement.
- Packages from the AUR are listed, but have to be installed by hand.
- Programs are installed in their current version, not the one from the backup.
- Restoring never removes programs and never replaces AppImages.
- Missing package repositories and Flatpak remotes other than Flathub are only named: adding
  one means trusting its owner, so that is up to you.
- Restored AppImages are added to your app menu, with the name and icon they contain. The entry
  disappears if you delete the AppImage. You can turn this off in **Settings**.
- If system packages conflict, only those with a problem are left out and all others are
  installed.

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

The pictures at the top show made-up programs. Take them again after changes to the interface:

```bash
scripts/screenshots.sh
```

How to make a release: [docs/RELEASING.md](docs/RELEASING.md)

## License

[MIT](LICENSE)
