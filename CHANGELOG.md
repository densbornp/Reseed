# Changelog

User-facing changes per version. The section of a version becomes the text of its GitHub
release, so write it for users.

## 1.2.0 - 2026-12-25

- **Remove the shell setup**: "Remove…" on the page "Shell" removes zsh, Oh My Zsh, its plugins,
  Starship and Nerd Fonts again. You choose which, and see all steps first. Files in your home
  folder go to the trash.
- **What's new**: when there is a new version of Reseed, the window shows its changes, including
  those of versions you skipped. Before, there was only a link to GitHub.

## 1.1.0 - 2026-12-25

- **Shell setup**: the new page "Shell" installs zsh, Oh My Zsh with a fixed selection of plugins
  and the Starship prompt. You can choose one of Starship's presets and install Nerd Fonts. Your
  own settings in `.zshrc` stay, and the old file is kept as a copy.
- The sources in the sidebar are now always visible.

## 1.0.0 - 2026-12-25

- **Updates**: Reseed can install new versions of itself. "Get version …" downloads the right
  package, checks it and installs it, then you can restart Reseed with one click. This works for
  the `.deb`, the `.rpm` and the AppImage.

## 0.3.0 - 2026-12-25

- **Project pages**: a button next to each program opens the source code or website of its
  project. The addresses come from the installed programs themselves, so nothing is looked up on
  the internet. They are saved in the backup too, which helps with programs that have to be
  installed by hand.

## 0.2.0 - 2026-12-25

- **App menu**: restored AppImages get a menu entry with their own name and icon. You can turn
  this off in the settings, for example if another program already does it.
- **Conflicts**: with apt, pacman and zypper, one package with a problem no longer stops all
  others. Reseed finds it and leaves out only that one, and still asks for the password once.
- **New versions**: Reseed tells you when there is a new version. For this it asks GitHub at
  startup; you can turn that off in the settings.
- The settings link to the project on GitHub.

## 0.1.0 - 2026-12-25

First version.

- **Back up** which programs are installed: system packages, Flatpaks and AppImages. The
  AppImage files themselves can be included.
- **Restore** what is missing, on the same or another system. Reseed shows the exact commands
  first, and what can't be installed and why.
- **Other distributions**: works with dnf, apt, pacman and zypper. Packages with the same name
  are found by themselves, for the others you can search for a replacement.
